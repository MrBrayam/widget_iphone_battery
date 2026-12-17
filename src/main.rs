#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod autostart;
mod config;
mod icon;
mod iphone;

use std::sync::mpsc;
use std::time::Duration;

use tray_icon::TrayIconBuilder;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, KillTimer, MSG, PostQuitMessage, SetTimer, TranslateMessage,
};

use crate::config::{SCALE_OPTIONS, load_scale_pct, save_scale_pct};
use crate::icon::render_state_icon;
use crate::iphone::{BatteryState, poll_iphone_battery};

const POLL_INTERVAL: Duration = Duration::from_secs(5);
const UI_TIMER_MS: u32 = 200;

fn main() {
    // Optional CLI diagnostic mode: `iphone-battery-tray --once`
    if std::env::args().any(|a| a == "--once") {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("failed to build tokio runtime");
        let state = rt.block_on(poll_iphone_battery());
        println!("{state:?}");
        println!("{}", state.tooltip());
        return;
    }

    let initial_state = BatteryState::Disconnected;
    let mut scale_pct = load_scale_pct();

    // Context menu for the tray icon
    let menu = Menu::new();
    let status_item = MenuItem::new(initial_state.menu_status(), false, None);
    let refresh_item = MenuItem::new("Actualizar ahora", true, None);

    // Submenu: Tamaño del ícono (100%, 90%, 80%, 70%, 60%)
    let size_submenu = Submenu::new("Tamaño del ícono", true);
    let scale_items: Vec<(u8, CheckMenuItem)> = SCALE_OPTIONS
        .into_iter()
        .map(|pct| {
            let label = if pct == 100 {
                "100% (Máximo)".to_string()
            } else {
                format!("{pct}%")
            };
            let item = CheckMenuItem::new(label, true, pct == scale_pct, None);
            size_submenu.append(&item).expect("submenu append scale");
            (pct, item)
        })
        .collect();

    let autostart_item = CheckMenuItem::new(
        "Iniciar con Windows",
        true,
        autostart::is_enabled(),
        None,
    );
    let quit_item = MenuItem::new("Salir", true, None);

    menu.append(&status_item).expect("menu append status");
    menu.append(&PredefinedMenuItem::separator())
        .expect("menu append sep 1");
    menu.append(&refresh_item).expect("menu append refresh");
    menu.append(&size_submenu).expect("menu append size");
    menu.append(&autostart_item).expect("menu append autostart");
    menu.append(&PredefinedMenuItem::separator())
        .expect("menu append sep 2");
    menu.append(&quit_item).expect("menu append quit");

    let tray = TrayIconBuilder::new()
        .with_icon(render_state_icon(&initial_state, scale_pct))
        .with_tooltip(initial_state.tooltip())
        .with_menu(Box::new(menu))
        .build()
        .expect("No se pudo crear el ícono en la bandeja del sistema");

    let (state_tx, state_rx) = mpsc::channel::<BatteryState>();
    let (refresh_tx, mut refresh_rx) = tokio::sync::mpsc::unbounded_channel::<()>();

    // Background polling thread for iPhone USB battery status
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("failed to start async runtime");

        rt.block_on(async move {
            loop {
                let state = poll_iphone_battery().await;
                if state_tx.send(state).is_err() {
                    break;
                }

                tokio::select! {
                    _ = tokio::time::sleep(POLL_INTERVAL) => {}
                    msg = refresh_rx.recv() => {
                        if msg.is_none() {
                            break;
                        }
                    }
                }
            }
        });
    });

    let refresh_id = refresh_item.id().clone();
    let autostart_id = autostart_item.id().clone();
    let quit_id = quit_item.id().clone();
    let menu_events = MenuEvent::receiver();

    let mut last_state = initial_state;

    // Native Win32 message loop (0% idle CPU, handles tray & menu events cleanly)
    unsafe {
        let timer_id = SetTimer(std::ptr::null_mut(), 0, UI_TIMER_MS, None);
        let mut msg: MSG = std::mem::zeroed();

        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);

            // Process any new battery reading from the worker thread
            let mut latest: Option<BatteryState> = None;
            while let Ok(st) = state_rx.try_recv() {
                latest = Some(st);
            }
            if let Some(new_state) = latest {
                if new_state != last_state {
                    let _ = tray.set_icon(Some(render_state_icon(&new_state, scale_pct)));
                    let _ = tray.set_tooltip(Some(new_state.tooltip()));
                    status_item.set_text(new_state.menu_status());
                    last_state = new_state;
                }
            }

            // Handle context menu actions
            while let Ok(event) = menu_events.try_recv() {
                if event.id == refresh_id {
                    let _ = refresh_tx.send(());
                } else if event.id == autostart_id {
                    let desired = autostart_item.is_checked();
                    if autostart::set_enabled(desired).is_err() {
                        autostart_item.set_checked(!desired);
                    }
                } else if event.id == quit_id {
                    PostQuitMessage(0);
                } else if let Some((chosen_pct, _)) = scale_items
                    .iter()
                    .find(|(_, item)| *item.id() == event.id)
                {
                    let new_scale = *chosen_pct;
                    scale_pct = new_scale;
                    for (pct, item) in &scale_items {
                        item.set_checked(*pct == new_scale);
                    }
                    save_scale_pct(new_scale);
                    let _ = tray.set_icon(Some(render_state_icon(&last_state, scale_pct)));
                }
            }
        }

        if timer_id != 0 {
            KillTimer(std::ptr::null_mut(), timer_id);
        }
    }

    drop(tray);
}
