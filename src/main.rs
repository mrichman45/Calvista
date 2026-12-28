#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod bus;
mod desktop;
mod i18n;
mod instance;
mod notify;
mod print;
mod quickadd;
mod raise;
mod tray;
mod ics;
mod model;
mod recur;
mod secrets;
mod settings;
mod store;
mod sync;
mod themes;
mod ui;

fn main() -> iced::Result {
    if instance::hand_off() {
        return Ok(());
    }
    instance::listen();
    iced::daemon(app::App::title, app::App::update, app::App::view)
        .subscription(app::App::subscription)
        .theme(app::App::theme)
        .antialiasing(true)
        // Symbols (★ ⚠ ✓ ← …) that some systems' fonts lack; text falls back
        // to this font for any character the main font doesn't have.
        .font(include_bytes!("../assets/CalvistaSymbols.ttf").as_slice())
        .run_with(app::App::new)
}
