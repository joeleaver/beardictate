//! Windows: the full build from the registry, and the drivers of the audio
//! and USB devices present, from SetupAPI. Neither needs admin rights.

use std::collections::BTreeMap;
use std::ffi::c_void;

use serde_json::{Value, json};
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    DIGCF_PRESENT, GUID_DEVCLASS_MEDIA, GUID_DEVCLASS_USB, HDEVINFO, SP_DEVINFO_DATA, SetupDiDestroyDeviceInfoList,
    SetupDiEnumDeviceInfo, SetupDiGetClassDevsW, SetupDiGetDevicePropertyW,
};
use windows_sys::Win32::Devices::Properties::{
    DEVPKEY_Device_DriverDate, DEVPKEY_Device_DriverProvider, DEVPKEY_Device_DriverVersion, DEVPKEY_Device_Service,
    DEVPROP_TYPE_FILETIME, DEVPROP_TYPE_STRING,
};
use windows_sys::Win32::Foundation::{DEVPROPKEY, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW};
use windows_sys::core::GUID;

/// `26100.2033 (24H2)`.
pub fn os_build() -> Option<String> {
    let build = registry_text("CurrentBuildNumber")?;
    let revision = registry_number("UBR").map(|n| format!(".{n}")).unwrap_or_default();
    let release = registry_text("DisplayVersion").map(|r| format!(" ({r})")).unwrap_or_default();
    Some(format!("{build}{revision}{release}"))
}

/// Each driver serving an audio or USB device now present, once, with how
/// many devices it serves. Nothing of the devices themselves: their names
/// and ids can hold serial numbers.
pub fn drivers() -> Value {
    let mut found: BTreeMap<(&str, Driver), u32> = BTreeMap::new();
    for (class, guid) in [("audio", GUID_DEVCLASS_MEDIA), ("usb", GUID_DEVCLASS_USB)] {
        for driver in class_drivers(&guid) {
            *found.entry((class, driver)).or_default() += 1;
        }
    }
    let list = |((class, d), devices): ((&str, Driver), u32)| {
        json!({"class": class, "service": d.service, "provider": d.provider, "version": d.version, "date": d.date, "devices": devices})
    };
    found.into_iter().map(list).collect()
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Driver {
    service: Option<String>,
    provider: Option<String>,
    version: Option<String>,
    date: Option<String>,
}

fn class_drivers(class: &GUID) -> Vec<Driver> {
    let mut drivers = Vec::new();
    // SAFETY: the set is checked, used only here, and destroyed once; `info`
    // has its size set, as the API asks.
    unsafe {
        let set = SetupDiGetClassDevsW(class, std::ptr::null(), std::ptr::null_mut(), DIGCF_PRESENT);
        if set == INVALID_HANDLE_VALUE as HDEVINFO {
            return drivers;
        }
        let mut info = SP_DEVINFO_DATA { cbSize: size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
        let mut i = 0;
        while SetupDiEnumDeviceInfo(set, i, &raw mut info) != 0 {
            drivers.push(Driver {
                service: text(set, &info, &DEVPKEY_Device_Service),
                provider: text(set, &info, &DEVPKEY_Device_DriverProvider),
                version: text(set, &info, &DEVPKEY_Device_DriverVersion),
                date: date(set, &info, &DEVPKEY_Device_DriverDate),
            });
            i += 1;
        }
        SetupDiDestroyDeviceInfoList(set);
    }
    drivers
}

/// A device's property, when it has it as `kind` and it fits in 1 KiB.
fn property(set: HDEVINFO, info: &SP_DEVINFO_DATA, key: &DEVPROPKEY, kind: u32) -> Option<Vec<u8>> {
    let mut buffer = vec![0u8; 1024];
    let (mut is, mut size) = (0, 0);
    // SAFETY: the buffer and its length match; `set` and `info` are live.
    let ok = unsafe {
        SetupDiGetDevicePropertyW(set, info, key, &raw mut is, buffer.as_mut_ptr(), buffer.len() as u32, &raw mut size, 0)
    };
    buffer.truncate(size as usize);
    (ok != 0 && is == kind).then_some(buffer)
}

fn text(set: HDEVINFO, info: &SP_DEVINFO_DATA, key: &DEVPROPKEY) -> Option<String> {
    Some(utf16(&property(set, info, key, DEVPROP_TYPE_STRING)?))
}

fn date(set: HDEVINFO, info: &SP_DEVINFO_DATA, key: &DEVPROPKEY) -> Option<String> {
    let bytes = property(set, info, key, DEVPROP_TYPE_FILETIME)?;
    Some(super::day(u64::from_le_bytes(bytes.try_into().ok()?)))
}

fn utf16(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes.as_chunks().0.iter().map(|b| u16::from_le_bytes(*b)).take_while(|u| *u != 0).collect();
    String::from_utf16_lossy(&units)
}

fn registry(value: &str, kind: u32, buffer: &mut [u8]) -> Option<usize> {
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (key, value) = (wide(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion"), wide(value));
    let mut size = buffer.len() as u32;
    // SAFETY: nul-terminated strings, and a buffer with its own length.
    let status = unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, key.as_ptr(), value.as_ptr(), kind, std::ptr::null_mut(), buffer.as_mut_ptr().cast::<c_void>(), &raw mut size)
    };
    (status == 0).then_some(size as usize)
}

fn registry_text(value: &str) -> Option<String> {
    let mut buffer = [0u8; 256];
    let size = registry(value, RRF_RT_REG_SZ, &mut buffer)?;
    Some(utf16(&buffer[..size]))
}

fn registry_number(value: &str) -> Option<u32> {
    let mut buffer = [0u8; 4];
    registry(value, RRF_RT_REG_DWORD, &mut buffer)?;
    Some(u32::from_le_bytes(buffer))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_build_is_read() {
        let build = os_build().unwrap();
        assert!(build.split('.').next().unwrap().parse::<u32>().unwrap() >= 10240, "{build}");
        assert!(build.contains('.'), "{build}");
    }

    #[test]
    fn drivers_say_only_their_version() {
        let drivers = drivers();
        for d in drivers.as_array().unwrap() {
            let keys: Vec<_> = d.as_object().unwrap().keys().map(String::as_str).collect();
            assert_eq!(keys, ["class", "date", "devices", "provider", "service", "version"]);
        }
    }

    #[test]
    fn text_ends_at_its_nul() {
        assert_eq!(utf16(&[b'a', 0, b'b', 0, 0, 0, b'c', 0]), "ab");
    }
}
