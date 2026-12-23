//! The app (`cargo app`): the same server, in a window of its own.

#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod system;
#[cfg(target_os = "windows")]
#[path = "windows.rs"]
mod system;

use std::rc::Rc;
use tao::{
    dpi::LogicalSize,
    event::{Event, StartCause, WindowEvent},
    event_loop::{ControlFlow, EventLoop},
    window::{Fullscreen, WindowBuilder},
};
use wry::{NewWindowResponse, WebContext, WebViewBuilder};

/// A web view opens no tabs of its own: what the page opens in one goes to the browser.
const LINKS_TO_BROWSER: &str = r#"(() => {
  const out = (u) => { try { u = new URL(u, location.href).href; } catch { return; } if (/^https?:/.test(u)) window.ipc.postMessage(u); };
  window.open = (u) => {
    if (u && u !== 'about:blank') out(u);
    // (a stand-in for the tab, for pages that open it first and say where to go later)
    const tab = { closed: false, opener: null, close() { tab.closed = true; }, focus() {}, location: {} };
    Object.defineProperty(tab.location, 'href', { set: out });
    return tab;
  };
  addEventListener('click', (e) => {
    const a = e.target.closest?.('a[target="_blank"]');
    if (a?.href) { e.preventDefault(); out(a.href); }
  }, true);
})();"#;

/// `runtime` may be running the server: it's kept until the window closes.
pub fn show(url: String, runtime: tokio::runtime::Runtime) -> ! {
    if system::shown_already(&url) {
        std::process::exit(0);
    }
    let event_loop = EventLoop::new();
    let window = WindowBuilder::new()
        .with_title("Filmothy")
        .with_inner_size(LogicalSize::new(1440.0, 900.0))
        .with_min_inner_size(LogicalSize::new(480.0, 360.0));
    let window = Rc::new(system::styled(window, &url).build(&event_loop).expect("couldn't open a window"));
    let mut context = WebContext::new(system::web_data());
    let home = url.split("/#").next().unwrap_or(&url).to_string();
    let framed = window.clone();
    let webview = WebViewBuilder::new_with_web_context(&mut context)
        .with_url(url)
        .with_initialization_script(LINKS_TO_BROWSER)
        .with_initialization_script(system::SCRIPT)
        .with_ipc_handler(move |r| match r.body().as_str() {
            "fullscreen" => framed.set_fullscreen(Some(Fullscreen::Borderless(None))),
            "windowed" => framed.set_fullscreen(None),
            link => open_in_browser(link),
        })
        .with_navigation_handler(move |to| {
            let here = to == home || to.starts_with(&format!("{home}/")) || to.starts_with("about:") || to.starts_with("blob:");
            if !here {
                open_in_browser(&to);
            }
            here
        })
        .with_new_window_req_handler(|to, _| {
            open_in_browser(&to);
            NewWindowResponse::Deny
        })
        .with_autoplay(true)
        .with_accept_first_mouse(true)
        .with_devtools(true)
        .build(&*window)
        .unwrap_or_else(|e| system::no_web_view(&e));
    let started = system::at_start();

    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        let _keep = (&window, &webview, &context, &runtime);
        match event {
            Event::NewEvents(StartCause::Init) => started(),
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => *flow = ControlFlow::Exit,
            _ => {}
        }
    })
}

fn open_in_browser(url: &str) {
    if url.starts_with("http://") || url.starts_with("https://") {
        crate::run::open_browser(url);
    }
}
