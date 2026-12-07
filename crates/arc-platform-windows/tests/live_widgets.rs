//! Live checks on this machine (`cargo test -p arc-platform-windows --test live_widgets -- --ignored --nocapture`).
#![cfg(windows)]

use std::time::Duration;

use arc_platform_windows::{media, metrics};

#[test]
#[ignore = "reads the live system"]
fn live_metrics() {
    let a = metrics::cpu_times().expect("cpu");
    let mut gpu = metrics::GpuCounters::open().expect("pdh");
    let _ = gpu.sample();
    std::thread::sleep(Duration::from_millis(1000));
    let b = metrics::cpu_times().expect("cpu");
    println!("cpu {:?}", metrics::cpu_percent(a, b));
    println!("mem {:?}", metrics::memory());
    println!("gpu {:?}", gpu.sample());
}

#[test]
#[ignore = "reads the live system"]
fn live_media() {
    let mut w = media::MediaWatcher::start(|| println!("changed")).expect("watcher");
    println!("{:?}", w.read());
}
