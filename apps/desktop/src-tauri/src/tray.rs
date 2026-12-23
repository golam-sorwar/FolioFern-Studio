//! Controls beside the clock that work while the window is hidden. A system without such a place does without.
use ff_broker::{Broker, Work};
use std::{sync::Arc, time::Duration};
use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::TrayIconBuilder,
    AppHandle, Manager, Wry,
};

/// Kept while the controls are shown.
pub struct Tray {
    state: MenuItem<Wry>,
    pause: MenuItem<Wry>,
    stop: MenuItem<Wry>,
}

pub fn show(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

/// The library that draws the symbol ends the program when its own library isn't there, so that is looked at first.
#[cfg(target_os = "linux")]
fn possible() -> bool {
    [c"libayatana-appindicator3.so.1", c"libappindicator3.so.1"]
        .iter()
        // SAFETY: the name ends with a zero byte. The library stays loaded, as the symbol needs it anyway.
        .any(|n| !unsafe { libc::dlopen(n.as_ptr(), libc::RTLD_LAZY) }.is_null())
}
#[cfg(not(target_os = "linux"))]
fn possible() -> bool {
    true
}

fn words(w: Work) -> String {
    match (w.files, w.paused) {
        (0, _) => "Nothing is running".into(),
        (1, false) => "1 file to go".into(),
        (n, false) => format!("{n} files to go"),
        (1, true) => "Paused, 1 file to go".into(),
        (n, true) => format!("Paused, {n} files to go"),
    }
}

fn build(app: &AppHandle) -> tauri::Result<Tray> {
    let item = |id: &str, text: &str, on: bool| MenuItem::with_id(app, id, text, on, None::<&str>);
    let t = Tray {
        state: item("state", &words(Work::default()), false)?,
        pause: item("pause", "Pause all work", false)?,
        stop: item("stop", "Stop all work", false)?,
    };
    let (open, quit) = (
        item("show", "Show QuireHut", true)?,
        item("quit", "Quit QuireHut", true)?,
    );
    let line = || PredefinedMenuItem::separator(app);
    let menu = Menu::with_items(app, &[&t.state, &open, &line()?, &t.pause, &t.stop, &line()?, &quit])?;
    let mut tray = TrayIconBuilder::with_id("main").menu(&menu).tooltip("QuireHut");
    if let Some(i) = app.default_window_icon() {
        tray = tray.icon(i.clone());
    }
    tray.on_menu_event(|app, e| {
        let b = app.state::<Arc<Broker>>().inner().clone();
        match e.id.as_ref() {
            "show" => show(app),
            // Asked again at the moment of the choice, because the words may be a second old.
            "pause" => {
                b.pause_all(!b.work().paused);
                update(app);
            }
            "stop" => {
                b.stop_all();
                update(app);
            }
            // As the button of the window: the page asks first when something would be lost, and is shown for that.
            "quit" => {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.close();
                }
            }
            _ => {}
        }
    })
    .build(app)?;
    Ok(t)
}

fn update(app: &AppHandle) {
    let (Some(t), Some(b)) = (app.try_state::<Tray>(), app.try_state::<Arc<Broker>>()) else {
        return;
    };
    let w = b.work();
    let _ = t.state.set_text(words(w));
    let _ = t
        .pause
        .set_text(if w.paused { "Resume all work" } else { "Pause all work" });
    let _ = t.pause.set_enabled(w.files > 0);
    let _ = t.stop.set_enabled(w.files > 0);
}

/// Shows the controls and keeps their words true. Without them the window never hides.
pub fn start(app: &AppHandle) {
    if !possible() {
        return;
    }
    let Ok(t) = build(app) else { return };
    app.manage(t);
    let app = app.clone();
    std::thread::spawn(move || {
        let mut last = Work::default();
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let now = app.state::<Arc<Broker>>().work();
            if now != last {
                last = now;
                update(&app);
            }
        }
    });
}
/// Whether the window can be hidden and found again.
pub fn here(app: &AppHandle) -> bool {
    app.try_state::<Tray>().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_symbol_says_what_is_left() {
        let w = |files, paused| words(Work { files, paused });
        assert_eq!(w(0, false), "Nothing is running");
        assert_eq!(w(1, false), "1 file to go");
        assert_eq!(w(12, true), "Paused, 12 files to go");
    }
}
