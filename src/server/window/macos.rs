use muda::{AboutMetadata, Menu, PredefinedMenuItem as Item, Submenu};
use std::path::PathBuf;
use tao::{platform::macos::WindowBuilderExtMacOS, window::WindowBuilder};

pub const SCRIPT: &str = "";

/// macOS itself brings an open app's window forward.
pub fn shown_already(_url: &str) -> bool {
    false
}

pub fn styled(window: WindowBuilder, _url: &str) -> WindowBuilder {
    window.with_title_hidden(true)
}

/// macOS has a place of its own for it.
pub fn web_data() -> Option<PathBuf> {
    None
}

pub fn no_web_view(why: &wry::Error) -> ! {
    panic!("couldn't show the board in the window: {why}")
}

pub fn at_start() -> impl Fn() {
    let menu = menu();
    move || menu.init_for_nsapp()
}

/// Without an Edit menu, copy, paste and undo don't work in a web view.
fn menu() -> Menu {
    let about = AboutMetadata { name: Some("Filmothy".into()), version: Some(env!("CARGO_PKG_VERSION").into()), ..Default::default() };
    let app = Submenu::with_items("Filmothy", true, &[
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
