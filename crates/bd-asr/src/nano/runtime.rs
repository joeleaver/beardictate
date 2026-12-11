//! ONNX Runtime for Nano. `ort` loads it at run time (its `load-dynamic`),
//! from the copy beside the executable that sherpa-onnx ships and has
//! already loaded, so there's no second runtime to ship, and no other
//! `onnxruntime` on the library path (Windows ML's, in System32) can be
//! picked up instead. `ort`'s API level (`api-24`, in Cargo.toml) has to be
//! one that runtime has: sherpa-onnx 1.13.8 ships onnxruntime 1.28.2, which
//! has 28. Check it when sherpa-onnx is updated.

use std::path::PathBuf;
use std::sync::OnceLock;

use crate::AsrError;

/// The library's file name.
const LIBRARY: &str = if cfg!(windows) {
    "onnxruntime.dll"
} else if cfg!(target_os = "macos") {
    "libonnxruntime.dylib"
} else {
    "libonnxruntime.so"
};

/// Loads ONNX Runtime once for the process; later calls say how that went.
pub(crate) fn init() -> Result<(), AsrError> {
    static DONE: OnceLock<Result<(), String>> = OnceLock::new();
    DONE.get_or_init(|| {
        let path = library()?;
        let env = ort::init_from(&path).map_err(|e| format!("loading {}: {e}", path.display()))?;
        env.with_name("beardictate-nano").commit();
        tracing::info!(library = %path.display(), "ONNX Runtime loaded for Nano");
        Ok(())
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
        .ok_or_else(|| format!("no {LIBRARY} beside {}", exe.display()))
}
