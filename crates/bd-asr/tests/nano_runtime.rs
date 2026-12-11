//! Nano with an ONNX Runtime that won't load: loading fails with an error
//! that says why, and doesn't hang. In its own test binary, because ONNX
//! Runtime is loaded (or not) once per process.

use std::sync::mpsc;
use std::time::Duration;

use bd_asr::{NanoAsr, NanoConfig};

#[test]
fn a_runtime_that_wont_load_is_an_error_not_a_hang() {
    let dir = std::env::temp_dir().join(format!("bd-nano-runtime-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("vocab.txt"), "0\t<unk>\n").unwrap();
    let broken = dir.join("libonnxruntime-broken.so");
    std::fs::write(&broken, b"not a library").unwrap();
    // SAFETY: this binary's only test, set before any thread reads it.
    unsafe { std::env::set_var("ORT_DYLIB_PATH", &broken) };

    let (tx, rx) = mpsc::channel();
    let model = dir.clone();
    std::thread::spawn(move || {
        let _ = tx.send(NanoAsr::new(&model, &model, &NanoConfig::default()).map(|_| ()));
    });
    let result = rx.recv_timeout(Duration::from_secs(60)).expect("loading Nano hung");
    let _ = std::fs::remove_dir_all(&dir);
    let error = result.expect_err("a broken runtime loaded").to_string();
    assert!(error.contains("libonnxruntime-broken.so"), "{error}");
}
