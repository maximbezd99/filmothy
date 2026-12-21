//! The macOS app (`cargo app`): the same server, shown in a window of its own instead of a
//! browser tab. Built only with the `app` feature, on macOS.

use muda::{AboutMetadata, Menu, PredefinedMenuItem as Item, Submenu};
use tao::{
    dpi::{LogicalPosition, LogicalSize},
    event::{Event, StartCause, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    platform::macos::WindowBuilderExtMacOS,
    window::WindowBuilder,
};
use wry::{NewWindowResponse, WebViewBuilder};

/// What the page opens in a new tab (links, signing in to OpenRouter) goes to the browser
/// instead: a web view in an app opens no tabs of its own.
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

/// The window has no title bar, only its three buttons over the page: the page makes room
/// for them (`.mac-app` in style.css), and its empty top edge moves the window as a title
/// bar would (a double-click zooms it): the strip the buttons sit in, 52px tall.
const NO_TITLE_BAR: &str = r#"(() => {
  document.documentElement.classList.add('mac-app');
  const TOP = 52, EMPTY = 'html, body, #home, .home-head, #viewport, #zones, #world';
  addEventListener('pointerdown', (e) => {
    if (e.button !== 0 || e.clientY > TOP || !e.target.matches?.(EMPTY)) return;
    e.preventDefault(); e.stopPropagation();
    window.ipc.postMessage(e.detail === 2 ? 'zoom' : 'drag');
  }, true);
  addEventListener('dblclick', (e) => { if (e.clientY <= TOP && e.target.matches?.(EMPTY)) e.stopPropagation(); }, true);
})();"#;
/// Where the buttons sit: in line with the board's floating bars (style.css `.topbar`).
const BUTTONS: LogicalPosition<f64> = LogicalPosition::new(20.0, 41.0);

/// What the page asks of the window.
enum Ask {
    Drag,
    Zoom,
}

/// Shows the board at `url` until the window is closed, then ends the app (and so the
/// server, if it runs in here). `runtime` runs the server meanwhile.
pub fn show(url: String, runtime: tokio::runtime::Runtime) -> ! {
    let event_loop = EventLoopBuilder::<Ask>::with_user_event().build();
    let asks = event_loop.create_proxy();
    let window = WindowBuilder::new()
        .with_title("Moodboard")
        .with_title_hidden(true)
        .with_titlebar_transparent(true)
        .with_fullsize_content_view(true)
        .with_traffic_light_inset(BUTTONS)
        .with_inner_size(LogicalSize::new(1440.0, 900.0))
        .with_min_inner_size(LogicalSize::new(480.0, 360.0))
        .build(&event_loop)
        .expect("couldn't open a window");
    let home = url.clone();
    let webview = WebViewBuilder::new()
        .with_url(url)
        .with_initialization_script(LINKS_TO_BROWSER)
        .with_initialization_script(NO_TITLE_BAR)
        .with_ipc_handler(move |r| {
            let _ = match r.body().as_str() {
                "drag" => asks.send_event(Ask::Drag),
                "zoom" => asks.send_event(Ask::Zoom),
                url => Ok(open_in_browser(url)),
            };
        })
        // The board's own pages stay in the window; anything else goes to the browser.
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
        // (right-click → Inspect Element)
        .with_devtools(true)
        .build(&window)
        .expect("couldn't show the board in the window");
    let menu = menu();

    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        let _keep = (&window, &webview, &runtime);
        match event {
            Event::NewEvents(StartCause::Init) => menu.init_for_nsapp(),
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => *flow = ControlFlow::Exit,
            Event::UserEvent(Ask::Drag) => drop(window.drag_window()),
            Event::UserEvent(Ask::Zoom) => window.set_maximized(!window.is_maximized()),
            _ => {}
        }
    })
}

fn open_in_browser(url: &str) {
    if url.starts_with("http://") || url.starts_with("https://") {
        let _ = std::process::Command::new("open").arg(url).spawn();
    }
}

/// The usual Mac menus. Without an Edit menu, copy, paste and undo don't work in a web view.
fn menu() -> Menu {
    let about = AboutMetadata { name: Some("Moodboard".into()), version: Some(env!("CARGO_PKG_VERSION").into()), ..Default::default() };
    let app = Submenu::with_items("Moodboard", true, &[
        &Item::about(None, Some(about)),
        &Item::separator(),
        &Item::services(None),
        &Item::separator(),
        &Item::hide(None),
        &Item::hide_others(None),
        &Item::show_all(None),
        &Item::separator(),
        &Item::quit(None),
    ]);
    let edit = Submenu::with_items("Edit", true, &[
        &Item::undo(None),
        &Item::redo(None),
        &Item::separator(),
        &Item::cut(None),
        &Item::copy(None),
        &Item::paste(None),
        &Item::select_all(None),
    ]);
    let view = Submenu::with_items("View", true, &[&Item::fullscreen(None)]);
    let window = Submenu::with_items("Window", true, &[&Item::minimize(None), &Item::maximize(None), &Item::separator(), &Item::close_window(None)]);
    let menu = Menu::new();
    let window = window.expect("menu");
    for m in [&app.expect("menu"), &edit.expect("menu"), &view.expect("menu"), &window] {
        menu.append(m).expect("menu");
    }
    window.set_as_windows_menu_for_nsapp();
    menu
}
