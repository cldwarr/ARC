//! Live checks against the Windows shell on this machine. Ignored by default;
//! run with `cargo test -p arc-platform-windows --test live_shell -- --ignored`.
#![cfg(windows)]

use std::time::Duration;

use arc_platform_windows::taskbar;
use arc_platform_windows::tray_overflow;
use arc_platform_windows::worker::ShellWorker;

#[test]
#[ignore = "opens the Windows hidden-icons flyout"]
fn opens_hidden_icons() {
    let worker = ShellWorker::spawn().expect("worker");
    let opened = worker
        .call(Duration::from_secs(5), tray_overflow::open_hidden_icons)
        .expect("worker answered")
        .expect("UI Automation works");
    assert!(opened, "the taskbar has a hidden-icons button");
}

#[test]
#[ignore = "starts and terminates Character Map"]
fn ends_a_task_and_refuses_explorer() {
    let mut child = std::process::Command::new(r"C:\Windows\System32\charmap.exe")
        .spawn()
        .expect("charmap starts");
    std::thread::sleep(Duration::from_millis(800));
    taskbar::end_task(child.id()).expect("terminated");
    let status = child.wait().expect("exit status");
    assert_eq!(status.code(), Some(1));

    let explorer = std::process::Command::new("powershell")
        .args([
            "-NoProfile",
            "-Command",
            "(Get-Process explorer | Select-Object -First 1).Id",
        ])
        .output()
        .expect("powershell");
    let pid: u32 = String::from_utf8_lossy(&explorer.stdout)
        .trim()
        .parse()
        .expect("pid");
    assert!(
        taskbar::end_task(pid).is_err(),
        "Explorer is never terminated"
    );
}
