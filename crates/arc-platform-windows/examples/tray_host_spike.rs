//! Spike S7 (ARC Tray, variant B): can ARC host the notification area itself,
//! as RetroBar/ManagedShell do, while Explorer keeps running?
//!
//! For a limited time it:
//! 1. creates its own top-most `Shell_TrayWnd`, so `Shell_NotifyIcon` (which
//!    finds the first `Shell_TrayWnd`) reaches it;
//! 2. broadcasts `TaskbarCreated`, so running apps register their icons again;
//! 3. forwards **every** `WM_COPYDATA` unchanged to Explorer's own
//!    `Shell_TrayWnd` and returns Explorer's answer (tray icons, AppBar
//!    messages), so the Windows tray and appbars keep working;
//! 4. records the tray icons it saw (process, id, flags; never tooltips) and
//!    copies their images;
//! 5. then destroys its window and broadcasts `TaskbarCreated` again.
//!
//! Explorer is never stopped or changed.
//!
//! `cargo run -p arc-platform-windows --example tray_host_spike -- <seconds> <out-dir>`

// A Win32 window procedure and raw tray messages, like the platform crate.
#![allow(unsafe_code)]

#[cfg(windows)]
fn main() {
    spike::run();
}

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
mod spike {
    use std::collections::BTreeMap;
    use std::path::PathBuf;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
        DeleteDC, DeleteObject, SelectObject,
    };
    use windows::Win32::System::DataExchange::COPYDATASTRUCT;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CopyIcon, CreateWindowExW, DI_NORMAL, DefWindowProcW, DestroyIcon, DestroyWindow,
        DispatchMessageW, DrawIconEx, FindWindowW, GetMessageW, GetWindowThreadProcessId, HICON,
        HWND_BROADCAST, HWND_TOPMOST, KillTimer, MSG, PostQuitMessage, RegisterClassExW,
        RegisterWindowMessageW, SMTO_ABORTIFHUNG, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        SendMessageTimeoutW, SendNotifyMessageW, SetTimer, SetWindowPos, TranslateMessage,
        WM_COPYDATA, WM_TIMER, WNDCLASSEXW, WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_EX_TOOLWINDOW,
        WS_EX_TOPMOST, WS_POPUP,
    };
    use windows::core::{GUID, w};

    const SHELLTRAY_SIGNATURE: u32 = 0x3475_3423;
    const NIM_ADD: u32 = 0;
    const NIM_MODIFY: u32 = 1;
    const NIM_DELETE: u32 = 2;
    const NIM_SETVERSION: u32 = 4;
    const NIF_ICON: u32 = 0x2;
    const NIF_STATE: u32 = 0x8;
    const NIF_GUID: u32 = 0x20;
    const NIS_HIDDEN: u32 = 0x1;
    const TIMER_END: usize = 1;
    const TIMER_TOP: usize = 2;
    const ICON_PX: i32 = 32;

    /// `NOTIFYICONDATAW` as it travels in `WM_COPYDATA`: handles are 32-bit
    /// so 32- and 64-bit processes share one layout.
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Nid32 {
        cb_size: u32,
        hwnd: u32,
        uid: u32,
        flags: u32,
        callback: u32,
        hicon: u32,
        tip: [u16; 128],
        state: u32,
        state_mask: u32,
        info: [u16; 256],
        version: u32,
        info_title: [u16; 64],
        info_flags: u32,
        guid: GUID,
        balloon_icon: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct TrayData {
        signature: u32,
        message: u32,
        nid: Nid32,
    }

    #[derive(Debug, Default)]
    struct Icon {
        process: String,
        uid: u32,
        has_guid: bool,
        hidden: bool,
        version: u32,
        image: Option<isize>,
        adds: u32,
        modifies: u32,
    }

    #[derive(Default)]
    struct State {
        explorer: isize,
        icons: BTreeMap<(u32, u32, u128), Icon>,
        forwarded: u32,
        forward_failures: u32,
        appbar_messages: u32,
        other_copydata: u32,
        deletes: u32,
    }

    static STATE: Mutex<Option<State>> = Mutex::new(None);

    fn process_name(hwnd: u32) -> String {
        let mut pid = 0u32;
        // SAFETY: plain query; a stale handle yields pid 0.
        unsafe { GetWindowThreadProcessId(HWND(hwnd as i32 as isize as *mut _), Some(&mut pid)) };
        arc_platform_windows::taskbar::process_path(pid)
            .and_then(|p| {
                std::path::Path::new(&p)
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
            })
            .unwrap_or_else(|| format!("pid {pid}"))
    }

    fn record(data: &TrayData) {
        let nid = data.nid;
        let guid = if nid.flags & NIF_GUID != 0 {
            nid.guid.to_u128()
        } else {
            0
        };
        let key = (nid.hwnd, if guid != 0 { 0 } else { nid.uid }, guid);
        let mut lock = STATE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(state) = lock.as_mut() else { return };
        match data.message {
            NIM_DELETE => {
                state.deletes += 1;
                if let Some(icon) = state.icons.remove(&key) {
                    if let Some(h) = icon.image {
                        // SAFETY: our own copy from CopyIcon.
                        let _ = unsafe { DestroyIcon(HICON(h as *mut _)) };
                    }
                }
            }
            NIM_ADD | NIM_MODIFY | NIM_SETVERSION => {
                let icon = state.icons.entry(key).or_insert_with(|| Icon {
                    process: process_name(nid.hwnd),
                    uid: nid.uid,
                    has_guid: guid != 0,
                    ..Icon::default()
                });
                match data.message {
                    NIM_ADD => icon.adds += 1,
                    NIM_MODIFY => icon.modifies += 1,
                    _ => icon.version = nid.version,
                }
                if data.message != NIM_SETVERSION {
                    if nid.flags & NIF_STATE != 0 && nid.state_mask & NIS_HIDDEN != 0 {
                        icon.hidden = nid.state & NIS_HIDDEN != 0;
                    }
                    if nid.flags & NIF_ICON != 0 && nid.hicon != 0 {
                        // SAFETY: icon handles are global; the copy is ours.
                        if let Ok(copy) =
                            unsafe { CopyIcon(HICON(nid.hicon as i32 as isize as *mut _)) }
                        {
                            if let Some(old) = icon.image.replace(copy.0 as isize) {
                                // SAFETY: our previous copy.
                                let _ = unsafe { DestroyIcon(HICON(old as *mut _)) };
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn forward(wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        let explorer = STATE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .map_or(0, |s| s.explorer);
        let mut result = 0usize;
        // SAFETY: the COPYDATASTRUCT stays valid for the duration of this
        // message; SendMessageTimeout marshals it to Explorer.
        let ok = unsafe {
            SendMessageTimeoutW(
                HWND(explorer as *mut _),
                WM_COPYDATA,
                wparam,
                lparam,
                SMTO_ABORTIFHUNG,
                2000,
                Some(&mut result),
            )
        };
        let mut lock = STATE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(state) = lock.as_mut() {
            if ok.0 == 0 {
                state.forward_failures += 1;
            } else {
                state.forwarded += 1;
            }
        }
        LRESULT(result as isize)
    }

    extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match msg {
            WM_COPYDATA => {
                // SAFETY: Windows passes a valid COPYDATASTRUCT for WM_COPYDATA.
                let cds = unsafe { &*(lparam.0 as *const COPYDATASTRUCT) };
                match cds.dwData {
                    1 if cds.cbData as usize >= 8 && !cds.lpData.is_null() => {
                        // Copy at most our layout; shorter (older) layouts stay zero-padded.
                        // SAFETY: reads cbData bytes from the message buffer.
                        let mut data: TrayData = unsafe { std::mem::zeroed() };
                        let n = (cds.cbData as usize).min(std::mem::size_of::<TrayData>());
                        unsafe {
                            std::ptr::copy_nonoverlapping(
                                cds.lpData as *const u8,
                                (&raw mut data).cast::<u8>(),
                                n,
                            );
                        }
                        if data.signature == SHELLTRAY_SIGNATURE {
                            record(&data);
                        }
                    }
                    0 => {
                        if let Some(s) = STATE
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .as_mut()
                        {
                            s.appbar_messages += 1;
                        }
                    }
                    _ => {
                        if let Some(s) = STATE
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .as_mut()
                        {
                            s.other_copydata += 1;
                        }
                    }
                }
                forward(wparam, lparam)
            }
            WM_TIMER if wparam.0 == TIMER_TOP => {
                // Stay first among top-most windows, so FindWindow finds us.
                // SAFETY: our own window.
                let _ = unsafe {
                    SetWindowPos(
                        hwnd,
                        Some(HWND_TOPMOST),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    )
                };
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == TIMER_END => {
                // SAFETY: our own window and timers.
                unsafe {
                    let _ = KillTimer(Some(hwnd), TIMER_END);
                    let _ = KillTimer(Some(hwnd), TIMER_TOP);
                    PostQuitMessage(0);
                }
                LRESULT(0)
            }
            // SAFETY: default handling.
            _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
        }
    }

    fn bgra_to_rgba(pixels: &mut [u8]) {
        let has_alpha = pixels.chunks_exact(4).any(|p| p[3] != 0);
        for p in pixels.chunks_exact_mut(4) {
            p.swap(0, 2);
            if !has_alpha {
                if p[..3].iter().any(|c| *c != 0) {
                    p[3] = 255;
                }
                continue;
            }
            let a = u16::from(p[3]);
            if a != 0 && a != 255 {
                for c in &mut p[..3] {
                    *c = ((u16::from(*c) * 255 + a / 2) / a).min(255) as u8;
                }
            }
        }
    }

    /// The icon drawn at ICON_PX on transparent pixels, as RGBA.
    fn render(icon: isize) -> Option<Vec<u8>> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: ICON_PX,
                biHeight: -ICON_PX,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: a memory DC and DIB section owned here and freed below.
        unsafe {
            let dc = CreateCompatibleDC(None);
            let mut bits = std::ptr::null_mut();
            let bmp = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
            let old = SelectObject(dc, bmp.into());
            let drawn = DrawIconEx(
                dc,
                0,
                0,
                HICON(icon as *mut _),
                ICON_PX,
                ICON_PX,
                0,
                None,
                DI_NORMAL,
            );
            let len = (ICON_PX * ICON_PX * 4) as usize;
            let mut pixels = std::slice::from_raw_parts(bits as *const u8, len).to_vec();
            SelectObject(dc, old);
            let _ = DeleteObject(bmp.into());
            let _ = DeleteDC(dc);
            drawn.ok()?;
            bgra_to_rgba(&mut pixels);
            Some(pixels)
        }
    }

    fn sheet(images: &[Vec<u8>], path: &PathBuf) {
        const GAP: usize = 10;
        let px = ICON_PX as usize;
        let cols = images.len().clamp(1, 10);
        let rows = images.len().div_ceil(cols).max(1);
        let (w, h) = (cols * (px + GAP) + GAP, rows * (px + GAP) + GAP);
        let mut out = vec![0u8; w * h * 4];
        for p in out.chunks_exact_mut(4) {
            p.copy_from_slice(&[38, 44, 60, 255]);
        }
        for (i, img) in images.iter().enumerate() {
            let (cx, cy) = (GAP + (i % cols) * (px + GAP), GAP + (i / cols) * (px + GAP));
            for y in 0..px {
                for x in 0..px {
                    let s = &img[(y * px + x) * 4..(y * px + x) * 4 + 4];
                    let d = &mut out[((cy + y) * w + cx + x) * 4..((cy + y) * w + cx + x) * 4 + 4];
                    let a = u32::from(s[3]);
                    for c in 0..3 {
                        d[c] = ((u32::from(s[c]) * a + u32::from(d[c]) * (255 - a)) / 255) as u8;
                    }
                }
            }
        }
        let file = std::fs::File::create(path).expect("sheet file");
        let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w as u32, h as u32);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header()
            .and_then(|mut wr| wr.write_image_data(&out))
            .expect("png");
    }

    pub fn run() {
        let mut args = std::env::args().skip(1);
        let seconds: u64 = args
            .next()
            .and_then(|s| s.parse().ok())
            .unwrap_or(20)
            .clamp(5, 120);
        let out_dir = PathBuf::from(args.next().unwrap_or_else(|| ".".into()));

        // SAFETY: plain lookups and window creation on this thread; the window
        // is destroyed before returning.
        unsafe {
            let explorer =
                FindWindowW(w!("Shell_TrayWnd"), None).expect("Explorer's Shell_TrayWnd");
            *STATE
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(State {
                explorer: explorer.0 as isize,
                ..State::default()
            });
            let instance = GetModuleHandleW(None).expect("module");
            let class = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(wndproc),
                hInstance: instance.into(),
                lpszClassName: w!("Shell_TrayWnd"),
                ..Default::default()
            };
            assert!(RegisterClassExW(&class) != 0, "class");
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                w!("Shell_TrayWnd"),
                w!(""),
                WS_POPUP | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance.into()),
                None,
            )
            .expect("window");
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
            let found = FindWindowW(w!("Shell_TrayWnd"), None)
                .map(|h| h == hwnd)
                .unwrap_or(false);
            println!("spike window is the first Shell_TrayWnd: {found}");

            let taskbar_created = RegisterWindowMessageW(w!("TaskbarCreated"));
            let started = Instant::now();
            let _ = SendNotifyMessageW(HWND_BROADCAST, taskbar_created, WPARAM(0), LPARAM(0));
            SetTimer(Some(hwnd), TIMER_TOP, 1000, None);
            SetTimer(Some(hwnd), TIMER_END, (seconds * 1000) as u32, None);

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            let _ = DestroyWindow(hwnd);
            // Apps register their icons with Explorer again (they are already
            // there through forwarding; this is the safety net).
            let _ = SendNotifyMessageW(HWND_BROADCAST, taskbar_created, WPARAM(0), LPARAM(0));
            std::thread::sleep(Duration::from_millis(300));

            let state = STATE
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take()
                .unwrap_or_default();
            println!("ran {:?}", started.elapsed());
            println!(
                "forwarded={} forward_failures={} appbar_messages={} other_copydata={} deletes={}",
                state.forwarded,
                state.forward_failures,
                state.appbar_messages,
                state.other_copydata,
                state.deletes
            );
            let mut images = Vec::new();
            let mut visible = 0;
            for icon in state.icons.values() {
                if !icon.hidden {
                    visible += 1;
                }
                let image = icon.image.and_then(render);
                println!(
                    "icon process={} uid={} guid={} hidden={} version={} adds={} modifies={} image={}",
                    icon.process,
                    icon.uid,
                    icon.has_guid,
                    icon.hidden,
                    icon.version,
                    icon.adds,
                    icon.modifies,
                    image.is_some()
                );
                if let Some(img) = image {
                    images.push(img);
                }
                if let Some(h) = icon.image {
                    let _ = DestroyIcon(HICON(h as *mut _));
                }
            }
            println!(
                "icons={} visible={} with_image={}",
                state.icons.len(),
                visible,
                images.len()
            );
            let path = out_dir.join("tray-spike-icons.png");
            sheet(&images, &path);
            println!("sheet: {}", path.display());
        }
    }
}
