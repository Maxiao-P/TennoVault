use super::*;
use std::ptr::null_mut;
type Hwnd = *mut std::ffi::c_void;

#[repr(C)]
#[derive(Default)]
struct Msg {
    hwnd: Hwnd,
    message: u32,
    w_param: usize,
    l_param: isize,
    time: u32,
    point: [i32; 2],
    private: u32,
}

#[link(name = "user32")]
extern "system" {
    fn RegisterHotKey(hwnd: Hwnd, id: i32, modifiers: u32, key: u32) -> i32;
    fn GetMessageW(msg: *mut Msg, hwnd: Hwnd, min: u32, max: u32) -> i32;
    fn UnregisterHotKey(hwnd: Hwnd, id: i32) -> i32;
}
const ALT: u32 = 1;
const SHIFT: u32 = 4;
const NOREPEAT: u32 = 0x4000;
const WM_HOTKEY: u32 = 0x0312;

pub fn start_hotkeys(app: tauri::AppHandle) {
    let _ = std::thread::Builder::new()
        .name("tv87-hotkeys".into())
        .spawn(move || message_loop(app));
}

fn message_loop(app: tauri::AppHandle) {
    // NULL binds each key to this thread's queue. Keep dispatch serial so
    // Alt+M cannot raise the window during a pending Alt+Shift+Q capture.
    let mini = unsafe { RegisterHotKey(null_mut(), 1, ALT | NOREPEAT, 0x4D) != 0 };
    let capture = unsafe { RegisterHotKey(null_mut(), 2, ALT | SHIFT | NOREPEAT, 0x51) != 0 };
    if !mini && !capture {
        return;
    }
    let mut msg = Msg::default();
    while unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) } > 0 {
        if msg.message != WM_HOTKEY {
            continue;
        }
        let action = match msg.w_param {
            1 if mini => "wfm-mini",
            2 if capture => {
                let result = capture_screen();
                let state = app.state::<PendingOcrState>();
                *state.0.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), result));
                "wfm-ocr-capture"
            }
            _ => continue,
        };
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.unminimize();
            let _ = window.show();
            let _ = window.set_focus();
            if msg.w_param == 1 {
                let _ = window.set_always_on_top(true);
            }
            let script = format!(
                    "window.dispatchEvent(new CustomEvent('tv87-hotkey', {{ detail: {{ action: '{action}' }} }}));"
                );
            let _ = window.eval(script);
        }
    }
    unsafe {
        if mini {
            UnregisterHotKey(null_mut(), 1);
        }
        if capture {
            UnregisterHotKey(null_mut(), 2);
        }
    }
}
