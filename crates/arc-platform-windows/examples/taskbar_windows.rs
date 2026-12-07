//! Spike S3: lists the windows ARC considers taskbar windows, with their
//! identity, so the filter can be compared with the real Windows taskbar.
//!
//! `cargo run -p arc-platform-windows --example taskbar_windows`

#[cfg(windows)]
fn main() {
    use arc_platform_windows::taskbar;
    use arc_platform_windows::worker::ComApartment;

    let _com = ComApartment::enter();
    for aumid in [
        "Microsoft.Windows.Explorer",
        "Chrome",
        "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App",
        "windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel",
    ] {
        println!(
            "AppsFolder {aumid} -> {:?}",
            taskbar::apps_folder_target(aumid)
        );
    }
    let all = taskbar::enumerate();
    let shown: Vec<_> = all
        .iter()
        .copied()
        .filter(|h| taskbar::is_taskbar_window(*h))
        .collect();
    println!(
        "top-level windows: {}, taskbar windows: {}",
        all.len(),
        shown.len()
    );
    for h in shown {
        let Some(info) = taskbar::describe(h) else {
            continue;
        };
        let description = info
            .exe_path
            .as_deref()
            .and_then(taskbar::file_description)
            .unwrap_or_default();
        println!(
            "{:>10x} | {:<28} | {:<24} | aumid={:?}{} | exe={:?} ({description}) | min={}",
            taskbar::window_id(h),
            info.title.chars().take(28).collect::<String>(),
            info.class_name.chars().take(24).collect::<String>(),
            info.aumid,
            if info.packaged { " [package]" } else { "" },
            info.exe_path,
            info.minimized,
        );
    }
}

#[cfg(not(windows))]
fn main() {}
