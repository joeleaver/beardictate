//! Windows: capture endpoints through `IMMNotificationClient`, and sleep
//! through `PowerRegisterSuspendResumeNotification`. Neither needs admin
//! rights or a window.

use std::collections::HashMap;
use std::ffi::c_void;

use crossbeam_channel::{Receiver, Sender, unbounded};
use serde_json::json;
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::{
    DEVICE_STATE, DEVICE_STATE_ACTIVE, DEVICE_STATE_DISABLED, DEVICE_STATE_NOTPRESENT, DEVICE_STATE_UNPLUGGED,
    DEVICE_STATEMASK_ALL, EDataFlow, ERole, IMMDevice, IMMDeviceEnumerator, IMMNotificationClient,
    IMMNotificationClient_Impl, MMDeviceEnumerator, eCapture, eConsole,
};
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, STGM_READ};
use windows::core::{BSTR, PCWSTR, Result, implement};
use windows_sys::Win32::System::Power::{DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, PowerRegisterSuspendResumeNotification};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DEVICE_NOTIFY_CALLBACK, PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND, PBT_APMSUSPEND,
};

/// What Windows reported, by endpoint id (which stays in the process).
enum Change {
    Added(String),
    Removed(String),
    State(String, DEVICE_STATE),
    Default(Option<String>),
}

pub fn start() {
    if let Err(code) = watch_power() {
        tracing::info!(code, "suspend and resume aren't reported");
    }
    let spawned = std::thread::Builder::new().name("bd-telemetry-devices".into()).spawn(|| {
        if let Err(e) = watch_devices() {
            tracing::info!("microphones coming and going aren't reported: {e}");
        }
    });
    if let Err(e) = spawned {
        tracing::info!("microphones coming and going aren't reported: {e}");
    }
}

// ---- microphones -----------------------------------------------------------

#[implement(IMMNotificationClient)]
struct Client(Sender<Change>);

impl Client_Impl {
    /// Windows forbids calling back into the device API from its callbacks,
    /// so the watching thread looks the device up.
    fn tell(&self, id: &PCWSTR, change: impl FnOnce(String) -> Change) {
        if let Some(id) = text(*id) {
            let _ = self.0.send(change(id));
        }
    }
}

#[allow(non_snake_case)]
impl IMMNotificationClient_Impl for Client_Impl {
    fn OnDeviceStateChanged(&self, id: &PCWSTR, state: DEVICE_STATE) -> Result<()> {
        self.tell(id, |id| Change::State(id, state));
        Ok(())
    }
    fn OnDeviceAdded(&self, id: &PCWSTR) -> Result<()> {
        self.tell(id, Change::Added);
        Ok(())
    }
    fn OnDeviceRemoved(&self, id: &PCWSTR) -> Result<()> {
        self.tell(id, Change::Removed);
        Ok(())
    }
    fn OnDefaultDeviceChanged(&self, flow: EDataFlow, role: ERole, id: &PCWSTR) -> Result<()> {
        // The role the app's default input follows (cpal's).
        if flow == eCapture && role == eConsole {
            let _ = self.0.send(Change::Default(text(*id)));
        }
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _id: &PCWSTR, _key: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}

fn text(s: PCWSTR) -> Option<String> {
    // SAFETY: Windows passes null or a string it keeps for the callback.
    (!s.is_null()).then(|| unsafe { s.to_string() }.ok()).flatten()
}

/// The capture endpoints by id, with their names. Kept, as a removed one
/// can't be looked up any more.
struct Endpoints {
    devices: IMMDeviceEnumerator,
    names: HashMap<String, Option<String>>,
}

impl Endpoints {
    fn refresh(&mut self) -> Result<()> {
        // SAFETY: plain calls on a live enumerator, on a thread in COM's
        // multithreaded apartment.
        unsafe {
            let all = self.devices.EnumAudioEndpoints(eCapture, DEVICE_STATE(DEVICE_STATEMASK_ALL))?;
            for i in 0..all.GetCount()? {
                let device = all.Item(i)?;
                if let Some(id) = endpoint_id(&device) {
                    self.names.insert(id, name(&device).ok());
                }
            }
        }
        Ok(())
    }

    /// Reports a change to a capture endpoint; other devices aren't in
    /// `names`.
    fn report(&self, event: &str, id: &str) {
        if let Some(name) = self.names.get(id) {
            super::device(event, name.as_deref());
        }
    }

    fn handle(&mut self, change: &Change) {
        if let Err(e) = self.refresh() {
            tracing::debug!("listing microphones: {e}");
        }
        match change {
            Change::Added(id) => self.report("added", id),
            Change::Removed(id) => {
                self.report("removed", id);
                self.names.remove(id);
            }
            Change::State(id, state) => self.report(state_name(*state), id),
            Change::Default(Some(id)) => self.report("default", id),
            Change::Default(None) => super::device("no_default", None),
        }
    }
}

fn state_name(state: DEVICE_STATE) -> &'static str {
    match state {
        DEVICE_STATE_ACTIVE => "active",
        DEVICE_STATE_DISABLED => "disabled",
        DEVICE_STATE_NOTPRESENT => "not_present",
        DEVICE_STATE_UNPLUGGED => "unplugged",
        _ => "unknown",
    }
}

fn endpoint_id(device: &IMMDevice) -> Option<String> {
    // SAFETY: GetId's string is ours to read and free.
    unsafe {
        let id = device.GetId().ok()?;
        let text = id.to_string().ok();
        CoTaskMemFree(Some(id.0.cast::<c_void>().cast_const()));
        text
    }
}

/// The name cpal (so the app) knows it by.
fn name(device: &IMMDevice) -> Result<String> {
    // SAFETY: plain calls on a live device.
    let value = unsafe { device.OpenPropertyStore(STGM_READ)?.GetValue(&PKEY_Device_FriendlyName)? };
    Ok(BSTR::try_from(&value)?.to_string())
}

/// Reports changes for as long as the app runs.
fn watch_devices() -> Result<()> {
    let (tx, changes): (_, Receiver<Change>) = unbounded();
    // SAFETY: this thread's own COM setup, never undone: it runs until the
    // app ends, with `client` registered and alive.
    let devices: IMMDeviceEnumerator = unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?
    };
    let client: IMMNotificationClient = Client(tx).into();
    let mut endpoints = Endpoints { devices, names: HashMap::new() };
    // Each change lists them again, so Windows' audio service may start later.
    if let Err(e) = endpoints.refresh() {
        tracing::debug!("listing microphones: {e}");
    }
    // SAFETY: as above.
    unsafe { endpoints.devices.RegisterEndpointNotificationCallback(&client)? };
    for change in &changes {
        endpoints.handle(&change);
    }
    Ok(())
}

// ---- sleep -----------------------------------------------------------------

unsafe extern "system" fn on_power(_context: *const c_void, event: u32, _setting: *const c_void) -> u32 {
    if let Some(event) = power_event(event) {
        super::power(|| json!({"event": event}));
    }
    0
}

fn power_event(event: u32) -> Option<&'static str> {
    match event {
        PBT_APMSUSPEND => Some("suspend"),
        PBT_APMRESUMEAUTOMATIC => Some("resume"),
        // Follows `resume` when a person woke it.
        PBT_APMRESUMESUSPEND => Some("resume_by_user"),
        _ => None,
    }
}

/// `Err` with Windows' error code.
fn watch_power() -> std::result::Result<(), u32> {
    // Registered for as long as the app runs: never freed.
    let to = Box::leak(Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS { Callback: Some(on_power), Context: std::ptr::null_mut() }));
    let mut registration = std::ptr::null_mut();
    // SAFETY: `to` is 'static and its callback matches the type; it's called
    // on a system thread and shares nothing.
    let code = unsafe { PowerRegisterSuspendResumeNotification(DEVICE_NOTIFY_CALLBACK, std::ptr::from_mut(to).cast(), &raw mut registration) };
    if code == 0 { Ok(()) } else { Err(code) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suspend_and_resume_can_be_watched() {
        assert_eq!(watch_power(), Ok(()));
        assert_eq!(power_event(PBT_APMSUSPEND), Some("suspend"));
        assert_eq!(power_event(0xffff), None);
    }

    /// Registering for changes works with no microphone too, and a change to
    /// a device that isn't a capture endpoint is nothing. (Listing endpoints
    /// may fail: a server's audio service isn't running.)
    #[test]
    fn microphones_can_be_watched() {
        // SAFETY: as in `watch_devices`.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
            let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).unwrap();
            let mut endpoints = Endpoints { devices, names: HashMap::new() };
            endpoints.handle(&Change::Added("not-an-endpoint".into()));
            assert!(!endpoints.names.contains_key("not-an-endpoint"));
            let client: IMMNotificationClient = Client(unbounded().0).into();
            endpoints.devices.RegisterEndpointNotificationCallback(&client).unwrap();
            endpoints.devices.UnregisterEndpointNotificationCallback(&client).unwrap();
        }
    }

    #[test]
    fn the_callback_passes_changes_on() {
        let (tx, rx) = unbounded();
        let client: IMMNotificationClient = Client(tx).into();
        let id = windows::core::HSTRING::from("an-id");
        // SAFETY: a live client and string.
        unsafe {
            client.OnDeviceStateChanged(&id, DEVICE_STATE_UNPLUGGED).unwrap();
            client.OnDefaultDeviceChanged(eCapture, eConsole, PCWSTR::null()).unwrap();
        }
        assert!(matches!(rx.try_recv(), Ok(Change::State(id, DEVICE_STATE_UNPLUGGED)) if id == "an-id"));
        assert!(matches!(rx.try_recv(), Ok(Change::Default(None))));
    }
}
