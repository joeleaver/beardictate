//! ONNX Runtime for Nano. `ort` loads it at run time (its `load-dynamic`),
//! from the copy beside the executable that sherpa-onnx ships and has
//! already loaded, so there's no second runtime to ship, and no other
//! `onnxruntime` on the library path (Windows ML's, in System32) can be
//! picked up instead. `ort`'s API level (`api-24`, in Cargo.toml) has to be
//! one that runtime has: sherpa-onnx 1.13.8 ships onnxruntime 1.28.2, which
//! has 28. Check it when sherpa-onnx is updated.

use std::path::PathBuf;
use std::sync::OnceLock;

use ort::environment::Environment;

use crate::AsrError;

/// The library's file name.
const LIBRARY: &str = if cfg!(windows) {
    "onnxruntime.dll"
} else if cfg!(target_os = "macos") {
    "libonnxruntime.dylib"
} else {
    "libonnxruntime.so"
};

/// ONNX Runtime's environment for Nano's sessions, made once for the
/// process; later calls share it, or say why it couldn't be made. It's
/// kept here for good: `ort` allows one environment per process and holds
/// only a weak reference to it.
///
/// `ort` from 2.0.0-rc.15 on: earlier ones deadlocked here, instead of
/// returning the error, when the library couldn't be loaded.
pub(crate) fn environment() -> Result<Environment, AsrError> {
    static ENV: OnceLock<Result<Environment, String>> = OnceLock::new();
    ENV.get_or_init(|| {
        let path = library()?;
        let env = ort::init_from(&path)
            .map_err(|e| format!("loading {}: {e}", path.display()))?
            .with_name("beardictate-nano")
            .build()
            .map_err(|e| format!("starting ONNX Runtime from {}: {e}", path.display()))?;
        // Only the file's name: the line is sent with telemetry, and the
        // path holds the user's home folder.
        tracing::info!(library = %path.file_name().unwrap_or_default().to_string_lossy(), "ONNX Runtime loaded for Nano");
        Ok(env)
    })
    .clone()
    .map_err(AsrError::Onnx)
}

/// `ORT_DYLIB_PATH` when it's set (`ort`'s own variable), else the library
/// beside the executable or in a folder above it: a test binary runs from
/// deep in cargo's build folders, its libraries a few folders up.
fn library() -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os("ORT_DYLIB_PATH") {
        return Ok(PathBuf::from(path));
    }
    let exe = std::env::current_exe().map_err(|e| format!("finding the executable: {e}"))?;
    exe.ancestors()
        .skip(1)
        .take(5)
        .map(|dir| dir.join(LIBRARY))
        .find(|p| p.is_file())
        .ok_or_else(|| format!("no {LIBRARY} beside {} or above it (ORT_DYLIB_PATH names one)", exe.display()))
}
