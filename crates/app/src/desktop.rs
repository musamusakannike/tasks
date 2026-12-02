//! Desktop integrations: native notifications, system tray icon, and global hotkey.

use std::sync::mpsc::Sender;

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub enum DesktopEvent {
    ShowWindow,
    OpenQuickAdd,
    ToggleFocus,
    Quit,
}

/// Send a native OS notification if enabled in settings.
pub fn send_notification(enabled: bool, title: &str, body: &str) {
    if !enabled {
        return;
    }
    let title = title.to_string();
    let body = body.to_string();
    std::thread::spawn(move || {
        let _ = notify_rust::Notification::new()
            .summary(&title)
            .body(&body)
            .show();
    });
}

/// Holds platform tray + global hotkey handles so they stay alive for the app's lifetime.
pub struct DesktopHandles {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    _tray: Option<tray_icon::TrayIcon>,
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    _hotkey_manager: Option<global_hotkey::GlobalHotKeyManager>,
}

impl DesktopHandles {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub fn init(tx: Sender<DesktopEvent>) -> Self {
        use global_hotkey::hotkey::{Code, HotKey, Modifiers};
        use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager};
        use tray_icon::menu::{Menu, MenuEvent, MenuItem};
        use tray_icon::{Icon, TrayIconBuilder};

        // 1. System tray icon
        let menu = Menu::new();
        let show_item = MenuItem::new("Open Codiac Tasks", true, None);
        let quick_item = MenuItem::new("Quick Capture", true, None);
        let focus_item = MenuItem::new("Toggle Focus Timer", true, None);
        let quit_item = MenuItem::new("Quit", true, None);
        let show_id = show_item.id().clone();
        let quick_id = quick_item.id().clone();
        let focus_id = focus_item.id().clone();
        let quit_id = quit_item.id().clone();

        let _ = menu.append(&show_item);
        let _ = menu.append(&quick_item);
        let _ = menu.append(&focus_item);
        let _ = menu.append(&quit_item);

        // Minimal 16x16 luminous RGBA dot for tray icon
        let mut rgba = vec![0u8; 16 * 16 * 4];
        for y in 0..16 {
            for x in 0..16 {
                let dx = x as f32 - 7.5;
                let dy = y as f32 - 7.5;
                let dist = (dx * dx + dy * dy).sqrt();
                let idx = (y * 16 + x) * 4;
                if dist <= 6.5 {
                    rgba[idx] = 124;
                    rgba[idx + 1] = 92;
                    rgba[idx + 2] = 255;
                    rgba[idx + 3] = 255;
                }
            }
        }
        let icon = Icon::from_rgba(rgba, 16, 16).ok();

        let tray = icon.and_then(|ic| {
            TrayIconBuilder::new()
                .with_menu(Box::new(menu))
                .with_tooltip("Codiac Tasks")
                .with_icon(ic)
                .build()
                .ok()
        });

        let tx_menu = tx.clone();
        MenuEvent::set_event_handler(Some(move |ev: MenuEvent| {
            if ev.id == show_id {
                let _ = tx_menu.send(DesktopEvent::ShowWindow);
            } else if ev.id == quick_id {
                let _ = tx_menu.send(DesktopEvent::OpenQuickAdd);
            } else if ev.id == focus_id {
                let _ = tx_menu.send(DesktopEvent::ToggleFocus);
            } else if ev.id == quit_id {
                let _ = tx_menu.send(DesktopEvent::Quit);
            }
        }));

        // 2. Global hotkey: Cmd+Shift+Space on macOS, Ctrl+Shift+Space on Windows
        let hotkey_manager = GlobalHotKeyManager::new().ok();
        if let Some(ref mgr) = hotkey_manager {
            #[cfg(target_os = "macos")]
            let mods = Modifiers::SUPER | Modifiers::SHIFT;
            #[cfg(target_os = "windows")]
            let mods = Modifiers::CONTROL | Modifiers::SHIFT;

            let hk = HotKey::new(Some(mods), Code::Space);
            let hk_id = hk.id();
            if mgr.register(hk).is_ok() {
                GlobalHotKeyEvent::set_event_handler(Some(move |ev: GlobalHotKeyEvent| {
                    if ev.id == hk_id {
                        let _ = tx.send(DesktopEvent::OpenQuickAdd);
                    }
                }));
            }
        }

        Self {
            _tray: tray,
            _hotkey_manager: hotkey_manager,
        }
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    pub fn init(_tx: Sender<DesktopEvent>) -> Self {
        Self {}
    }
}
