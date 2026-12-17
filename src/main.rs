#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod autostart;
mod config;
mod dialog;
mod icon;
mod iphone;

use std::sync::mpsc;
use std::time::Duration;

use tray_icon::TrayIconBuilder;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, KillTimer, MSG, PostQuitMessage, SetTimer, TranslateMessage,
};

use crate::config::{
    REFRESH_PRESETS, SCALE_OPTIONS, load_refresh_secs, load_scale_pct, save_refresh_secs,
    save_scale_pct,
};
use crate::dialog::prompt_custom_refresh_secs;
use crate::icon::render_state_icon;
use crate::iphone::{BatteryState, poll_iphone_battery};

const UI_TIMER_MS: u32 = 200;

enum WorkerCmd {
    RefreshNow,
    SetInterval(u64),
}

fn format_custom_refresh_label(active_secs: u64) -> String {
    if REFRESH_PRESETS.contains(&active_secs) {
        "Personalizado (1–60 s)...".to_string()
    } else {
        format!("Personalizado ({active_secs} s)...")
    }
}

fn sync_refresh_menu(
    preset_items: &[(u64, CheckMenuItem)],
    custom_item: &CheckMenuItem,
    active_secs: u64,
) {
    let is_preset = REFRESH_PRESETS.contains(&active_secs);
    for (secs, item) in preset_items {
        item.set_checked(*secs == active_secs);
    }
    custom_item.set_checked(!is_preset);
    custom_item.set_text(format_custom_refresh_label(active_secs));
}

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
    let mut refresh_secs = load_refresh_secs();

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

    // Submenu: Tiempo de refresco (presets + personalizado 1..60s)
    let refresh_submenu = Submenu::new("Tiempo de refresco", true);
    let refresh_preset_items: Vec<(u64, CheckMenuItem)> = REFRESH_PRESETS
        .into_iter()
        .map(|secs| {
            let label = format!("{secs} segundos");
            let item = CheckMenuItem::new(label, true, secs == refresh_secs, None);
            refresh_submenu
                .append(&item)
                .expect("submenu append refresh preset");
            (secs, item)
        })
        .collect();
    refresh_submenu
        .append(&PredefinedMenuItem::separator())
        .expect("submenu append refresh sep");
    let custom_refresh_item = CheckMenuItem::new(
        format_custom_refresh_label(refresh_secs),
        true,
        !REFRESH_PRESETS.contains(&refresh_secs),
        None,
    );
    refresh_submenu
        .append(&custom_refresh_item)
        .expect("submenu append custom refresh");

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
    menu.append(&refresh_submenu)
        .expect("menu append refresh submenu");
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
    let (dialog_tx, dialog_rx) = mpsc::channel::<u64>();
    let (worker_tx, mut worker_rx) = tokio::sync::mpsc::unbounded_channel::<WorkerCmd>();

    // Background polling thread for iPhone USB battery status
    let initial_interval = refresh_secs;
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("failed to start async runtime");

        rt.block_on(async move {
            let mut interval_secs = initial_interval;
            loop {
                let state = poll_iphone_battery().await;
                if state_tx.send(state).is_err() {
                    break;
                }

                let sleep = tokio::time::sleep(Duration::from_secs(interval_secs));
                tokio::pin!(sleep);

                loop {
                    tokio::select! {
                        _ = &mut sleep => break,
                        cmd = worker_rx.recv() => {
                            match cmd {
                                Some(WorkerCmd::RefreshNow) => break,
                                Some(WorkerCmd::SetInterval(new_secs)) => {
                                    interval_secs = new_secs;
                                    break;
                                }
                                None => return,
                            }
                        }
                    }
                }
            }
        });
    });

    let refresh_id = refresh_item.id().clone();
    let custom_refresh_id = custom_refresh_item.id().clone();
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

            // Apply custom refresh interval chosen in the native dialog
            while let Ok(new_secs) = dialog_rx.try_recv() {
                refresh_secs = new_secs;
                save_refresh_secs(new_secs);
                sync_refresh_menu(&refresh_preset_items, &custom_refresh_item, new_secs);
                let _ = worker_tx.send(WorkerCmd::SetInterval(new_secs));
            }

            // Handle context menu actions
            while let Ok(event) = menu_events.try_recv() {
                if event.id == refresh_id {
                    let _ = worker_tx.send(WorkerCmd::RefreshNow);
                } else if event.id == autostart_id {
                    let desired = autostart_item.is_checked();
                    if autostart::set_enabled(desired).is_err() {
                        autostart_item.set_checked(!desired);
                    }
                } else if event.id == quit_id {
                    PostQuitMessage(0);
                } else if event.id == custom_refresh_id {
                    // Restore checkmark until user confirms a valid value
                    sync_refresh_menu(&refresh_preset_items, &custom_refresh_item, refresh_secs);
                    let tx = dialog_tx.clone();
                    let current = refresh_secs;
                    std::thread::spawn(move || {
                        if let Some(secs) = prompt_custom_refresh_secs(current) {
                            let _ = tx.send(secs);
                        }
                    });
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
                } else if let Some((chosen_secs, _)) = refresh_preset_items
                    .iter()
                    .find(|(_, item)| *item.id() == event.id)
                {
                    let new_secs = *chosen_secs;
                    refresh_secs = new_secs;
                    save_refresh_secs(new_secs);
                    sync_refresh_menu(&refresh_preset_items, &custom_refresh_item, new_secs);
                    let _ = worker_tx.send(WorkerCmd::SetInterval(new_secs));
                }
            }
        }

        if timer_id != 0 {
            KillTimer(std::ptr::null_mut(), timer_id);
        }
    }

    drop(tray);
}
