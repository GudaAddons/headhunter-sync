// Prevents an extra console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    #[cfg(target_os = "linux")]
    wayland::use_system_library();
    headhunter_sync_lib::run()
}

/// The AppImage carries the Wayland client library of the system it was built on (Ubuntu
/// 22.04). Newer graphics drivers, as on Arch, need a newer one, and the window stays blank
/// (issue #2). On Wayland the app starts itself again once, in place, with the system's own
/// library preloaded.
#[cfg_attr(not(target_os = "linux"), allow(dead_code, unused_imports))]
mod wayland {
    use std::ffi::{OsStr, OsString};
    use std::path::Path;

    const MARKER: &str = "HEADHUNTER_SYSTEM_WAYLAND";

    const SYSTEM_LIBRARIES: [&str; 3] = [
        "/usr/lib/libwayland-client.so.0",
        "/usr/lib64/libwayland-client.so.0",
        "/usr/lib/x86_64-linux-gnu/libwayland-client.so.0",
    ];

    /// Starts the app again with the system's Wayland library preloaded, when it runs from
    /// the AppImage on Wayland and has not done so yet. Returns only when nothing was done or
    /// the new start failed, and the app then goes on as before.
    #[cfg(target_os = "linux")]
    pub fn use_system_library() {
        use std::os::unix::process::CommandExt;

        let env = |name: &str| std::env::var_os(name);
        if env("APPIMAGE").is_none() || env("WAYLAND_DISPLAY").is_none() || env(MARKER).is_some() {
            return;
        }
        let Some(library) = SYSTEM_LIBRARIES.into_iter().find(|path| Path::new(path).exists()) else {
            return;
        };
        let Ok(executable) = std::env::current_exe() else {
            return;
        };
        let _ = std::process::Command::new(executable)
            .args(std::env::args_os().skip(1))
            .env("LD_PRELOAD", preload(library, env("LD_PRELOAD").as_deref()))
            .env(MARKER, "1")
            .exec();
    }

    /// The library first, then anything the user already preloads.
    pub fn preload(library: &str, existing: Option<&OsStr>) -> OsString {
        let mut value = OsString::from(library);
        if let Some(existing) = existing.filter(|existing| !existing.is_empty()) {
            value.push(":");
            value.push(existing);
        }
        value
    }

    #[cfg(test)]
    mod tests {
        use super::preload;
        use std::ffi::OsStr;

        #[test]
        fn preloads_the_system_library_alone() {
            assert_eq!(preload("/usr/lib/libwayland-client.so.0", None), "/usr/lib/libwayland-client.so.0");
            assert_eq!(
                preload("/usr/lib/libwayland-client.so.0", Some(OsStr::new(""))),
                "/usr/lib/libwayland-client.so.0"
            );
        }

        #[test]
        fn keeps_what_the_user_already_preloads() {
            assert_eq!(
                preload("/usr/lib/libwayland-client.so.0", Some(OsStr::new("/opt/hook.so"))),
                "/usr/lib/libwayland-client.so.0:/opt/hook.so"
            );
        }
    }
}
