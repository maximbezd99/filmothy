use std::{path::PathBuf, ptr::null_mut};
use tao::{
    platform::windows::{IconExtWindows, WindowBuilderExtWindows},
    window::{Icon, WindowBuilder},
};
use windows_sys::{
    Win32::UI::WindowsAndMessaging::{FindWindowW, IsIconic, MB_ICONERROR, MB_OK, MessageBoxW, SW_RESTORE, SetForegroundWindow, ShowWindow},
    w,
};

/// A page made fullscreen fills only the web view: the window has to follow.
pub const SCRIPT: &str = "document.addEventListener('fullscreenchange', \
    () => window.ipc.postMessage(document.fullscreenElement ? 'fullscreen' : 'windowed'));";

/// The number `winresource` gives the icon it puts in the program.
const ICON: u16 = 1;

/// Windows starts an app again each time it's opened. The one with the server is brought forward instead:
/// a second window would lose its board when the first is closed.
pub fn shown_already(url: &str) -> bool {
    let class = wide(&class(url));
    unsafe {
        let window = FindWindowW(class.as_ptr(), null_mut());
        if window.is_null() {
            return false;
        }
        if IsIconic(window) != 0 {
            ShowWindow(window, SW_RESTORE);
        }
        SetForegroundWindow(window);
    }
    true
}

pub fn styled(window: WindowBuilder, url: &str) -> WindowBuilder {
    let icon = Icon::from_resource(ICON, None).ok();
    window.with_window_classname(class(url)).with_window_icon(icon.clone()).with_taskbar_icon(icon)
}

/// Said, or WebView2 keeps it beside the program, where it may not write.
pub fn web_data() -> Option<PathBuf> {
    dirs::data_local_dir().map(|d| d.join("filmothy").join("webview"))
}

pub fn no_web_view(why: &wry::Error) -> ! {
    let text = wide(&format!(
        "Filmothy shows its window with Microsoft Edge WebView2, which didn't start:\n\n{why}\n\n\
         If it isn't installed, get it from https://go.microsoft.com/fwlink/p/?LinkId=2124703"
    ));
    unsafe { MessageBoxW(null_mut(), text.as_ptr(), w!("Filmothy"), MB_OK | MB_ICONERROR) };
    std::process::exit(1)
}

pub fn at_start() -> impl Fn() {
    || ()
}

fn class(url: &str) -> String {
    format!("Filmothy {url}")
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
