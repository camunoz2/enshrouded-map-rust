//! The main window: an ordinary desktop window that remembers its size and
//! position, and lets WebView2 free memory while you're in the game.

use serde::{Deserialize, Serialize};
use tauri::{App, AppHandle, LogicalSize, Manager, PhysicalPosition, PhysicalSize, WebviewWindow, WindowEvent};

use crate::AppState;

const WINDOW: &str = "main";
/// Same key the old overlay's full-map mode used, so the saved size carries over.
const GEOMETRY_KEY: &str = "geometry.interactive";
const MAXIMIZED_KEY: &str = "window.maximized";

#[derive(Serialize, Deserialize)]
struct Geometry {
    x: i32,
    y: i32,
    w: u32,
    h: u32,
}

pub fn setup(app: &App) -> tauri::Result<()> {
    let win = main_window(app.handle())?;
    restore(app.handle(), &win)?;
    win.show()?;

    let handle = app.handle().clone();
    let w = win.clone();
    win.on_window_event(move |event| match event {
        // Closing the window ends the app (no tray), so save where it was first.
        WindowEvent::CloseRequested { .. } => save(&handle, &w),
        // In the background (game focused, other virtual desktop, minimized):
        // ask WebView2 to release caches. Back in front: normal again.
        WindowEvent::Focused(focused) => set_low_memory(&w, !focused),
        _ => {}
    });
    Ok(())
}

/// A second launch focuses the window that's already open.
pub fn focus_existing(app: &AppHandle) {
    if let Ok(win) = main_window(app) {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
    }
}

fn main_window(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    app.get_webview_window(WINDOW).ok_or(tauri::Error::WindowNotFound)
}

fn save(app: &AppHandle, win: &WebviewWindow) {
    let state = app.state::<AppState>();
    let Ok(db) = state.db.lock() else { return };
    let maximized = win.is_maximized().unwrap_or(false);
    let _ = db.set_setting(MAXIMIZED_KEY, if maximized { "1" } else { "0" });
    // A maximized or minimized window's rect isn't the one to come back to.
    if maximized || win.is_minimized().unwrap_or(false) {
        return;
    }
    let (Ok(pos), Ok(size)) = (win.outer_position(), win.outer_size()) else { return };
    let g = Geometry { x: pos.x, y: pos.y, w: size.width, h: size.height };
    if let Ok(json) = serde_json::to_string(&g) {
        let _ = db.set_setting(GEOMETRY_KEY, &json);
    }
}

fn restore(app: &AppHandle, win: &WebviewWindow) -> tauri::Result<()> {
    let (saved, maximized) = {
        let state = app.state::<AppState>();
        let db = state.db.lock().unwrap();
        let g: Option<Geometry> =
            db.get_setting(GEOMETRY_KEY).ok().flatten().and_then(|s| serde_json::from_str(&s).ok());
        let m = db.get_setting(MAXIMIZED_KEY).ok().flatten().as_deref() == Some("1");
        (g, m)
    };
    match saved.filter(|g| on_some_monitor(win, g)) {
        Some(g) => {
            win.set_size(PhysicalSize::new(g.w, g.h))?;
            win.set_position(PhysicalPosition::new(g.x, g.y))?;
        }
        None => {
            win.set_size(LogicalSize::new(1200.0, 800.0))?;
            win.center()?;
        }
    }
    if maximized {
        win.maximize()?;
    }
    Ok(())
}

/// Saved positions can point at a monitor that's no longer connected.
fn on_some_monitor(win: &WebviewWindow, g: &Geometry) -> bool {
    let Ok(monitors) = win.available_monitors() else { return true };
    let (cx, cy) = (g.x + g.w as i32 / 2, g.y + g.h as i32 / 2);
    monitors.iter().any(|m| {
        let (p, s) = (m.position(), m.size());
        cx >= p.x && cy >= p.y && cx < p.x + s.width as i32 && cy < p.y + s.height as i32
    })
}

#[cfg(windows)]
fn set_low_memory(win: &WebviewWindow, low: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
    };
    use windows_core::Interface;

    let _ = win.with_webview(move |wv| unsafe {
        // Needs WebView2 runtime 1.0.2210+; older runtimes just skip this.
        let Ok(core) = wv.controller().CoreWebView2() else { return };
        let Ok(core) = core.cast::<ICoreWebView2_19>() else { return };
        let level = if low {
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
        } else {
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
        };
        let _ = core.SetMemoryUsageTargetLevel(level);
    });
}

#[cfg(not(windows))]
fn set_low_memory(_win: &WebviewWindow, _low: bool) {}
