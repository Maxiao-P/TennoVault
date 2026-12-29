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
const NOREPEAT: u32 = 0x4000;
const WM_HOTKEY: u32 = 0x0312;

pub fn start_hotkeys(app: tauri::AppHandle) {
    let _ = std::thread::Builder::new()
        .name("tv87-hotkeys".into())
        .spawn(move || message_loop(app));
}

fn message_loop(app: tauri::AppHandle) {
    let mini = unsafe { RegisterHotKey(null_mut(), 1, ALT | NOREPEAT, 0x4D) != 0 };
    if !mini {
        return;
    }
    let mut msg = Msg::default();
    while unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) } > 0 {
        if msg.message != WM_HOTKEY || msg.w_param != 1 {
            continue;
        }
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.unminimize();
            let _ = window.show();
            let _ = window.set_focus();
            let _ = window.set_always_on_top(true);
            let _ = window.eval(
                "window.dispatchEvent(new CustomEvent('tv87-hotkey', { detail: { action: 'wfm-mini' } }));",
            );
        }
    }
    unsafe {
        UnregisterHotKey(null_mut(), 1);
    }
}
