//! Linux: the kernel, which its audio and USB drivers are built with, so its
//! version is theirs.

use serde_json::Value;

pub fn os_build() -> Option<String> {
    sysinfo::System::kernel_version()
}

/// None apart from the kernel's own.
pub fn drivers() -> Value {
    Value::Null
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_kernel_is_read() {
        assert!(super::os_build().unwrap().contains('.'));
    }
}
