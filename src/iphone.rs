use std::net::IpAddr;
use std::time::Duration;

use idevice::{
    IdeviceError, IdeviceService,
    provider::{IdeviceProvider, TcpProvider, UsbmuxdProvider},
    services::lockdown::LockdownClient,
    usbmuxd::{Connection, UsbmuxdAddr, UsbmuxdConnection},
};
use plist::Value;

use crate::config::{load_last_udid, load_last_wifi_ip, save_last_udid, save_last_wifi_ip};
use crate::mdns::discover_ios_wifi_ips;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transport {
    Usb,
    Wifi,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatteryInfo {
    pub device_name: String,
    pub percentage: u8,
    pub is_charging: bool,
    pub external_connected: bool,
    pub fully_charged: bool,
    pub transport: Transport,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BatteryState {
    Connected(BatteryInfo),
    NeedsTrust,
    Disconnected,
    ServiceUnavailable,
}

impl BatteryState {
    pub fn tooltip(&self) -> String {
        match self {
            BatteryState::Connected(info) => {
                let status = if info.fully_charged && info.external_connected {
                    "Cargado (100%)"
                } else if info.is_charging {
                    "Cargando ⚡"
                } else if info.external_connected {
                    "Conectado (sin cargar)"
                } else {
                    "En batería"
                };
                let via = match info.transport {
                    Transport::Usb => "USB",
                    Transport::Wifi => "Wi-Fi",
                };
                format!(
                    "{}: {}% — {} ({})",
                    info.device_name, info.percentage, status, via
                )
            }
            BatteryState::NeedsTrust => {
                "iPhone conectado — Desbloquea y toca «Confiar» en tu iPhone".to_string()
            }
            BatteryState::Disconnected => {
                "iPhone desconectado — Conecta por cable USB o Wi-Fi".to_string()
            }
            BatteryState::ServiceUnavailable => {
                "Servicio de Dispositivos Apple no disponible (puerto 27015)".to_string()
            }
        }
    }

    pub fn menu_status(&self) -> String {
        match self {
            BatteryState::Connected(info) => {
                let status = if info.fully_charged && info.external_connected {
                    "Cargado"
                } else if info.is_charging {
                    "Cargando"
                } else {
                    "En batería"
                };
                let via = match info.transport {
                    Transport::Usb => "USB",
                    Transport::Wifi => "Wi-Fi",
                };
                format!(
                    "{}: {}% ({}, {})",
                    info.device_name, info.percentage, status, via
                )
            }
            BatteryState::NeedsTrust => "Esperando confianza en el iPhone...".to_string(),
            BatteryState::Disconnected => "Sin iPhone conectado".to_string(),
            BatteryState::ServiceUnavailable => "Abre «Dispositivos Apple»".to_string(),
        }
    }
}

pub async fn poll_iphone_battery(wifi_enabled: bool) -> BatteryState {
    match tokio::time::timeout(Duration::from_secs(7), poll_inner(wifi_enabled)).await {
        Ok(state) => state,
        Err(_) => BatteryState::Disconnected,
    }
}

/// Diagnostic helper to test Wi-Fi discovery and lockdown read even while USB is connected.
pub async fn test_wifi_only() -> String {
    let mut log = String::new();
    let mut mux = match UsbmuxdConnection::default().await {
        Ok(c) => c,
        Err(e) => return format!("usbmuxd error: {e}"),
    };
    let devices = match mux.get_devices().await {
        Ok(d) => d,
        Err(e) => return format!("get_devices error: {e}"),
    };
    log.push_str(&format!("usbmuxd devices: {devices:?}\n"));

    let net_ips: Vec<(String, IpAddr)> = devices
        .iter()
        .filter_map(|d| match d.connection_type {
            Connection::Network(ip) => Some((d.udid.clone(), ip)),
            _ => None,
        })
        .collect();
    for (udid, ip) in &net_ips {
        if let Ok(pf) = mux.get_pair_record(udid).await {
            if let Some(info) = try_wifi_ip(*ip, pf).await {
                log.push_str(&format!("SUCCESS via usbmuxd Network({ip}): {info:?}\n"));
                return log;
            }
        }
    }

    let mdns_ips = discover_ios_wifi_ips().await;
    log.push_str(&format!("mDNS discovered IPs: {mdns_ips:?}\n"));

    let Some(udid) = load_last_udid() else {
        log.push_str("No LastUdid cached.\n");
        return log;
    };
    let Ok(pf) = mux.get_pair_record(&udid).await else {
        log.push_str("Could not read pair record for LastUdid.\n");
        return log;
    };
    for ip in mdns_ips {
        match try_wifi_ip(ip, pf.clone()).await {
            Some(info) => {
                log.push_str(&format!("SUCCESS via mDNS TcpProvider({ip}): {info:?}\n"));
                return log;
            }
            None => {
                log.push_str(&format!("Tried {ip}:62078 -> failed/timeout\n"));
            }
        }
    }
    log.push_str("Wi-Fi connection not established yet.\n");
    log
}

/// Enables Wi-Fi lockdown connections (`EnableWifiConnections = true`) on a USB-connected iPhone.
pub async fn enable_wifi_sync_on_usb() -> Result<String, String> {
    let mut mux = UsbmuxdConnection::default()
        .await
        .map_err(|_| "El servicio de Dispositivos Apple no está activo.".to_string())?;

    let devices = mux
        .get_devices()
        .await
        .map_err(|_| "No se pudo consultar la lista de dispositivos.".to_string())?;

    let Some(device) = devices
        .into_iter()
        .find(|d| matches!(d.connection_type, Connection::Usb))
    else {
        return Err("Conecta tu iPhone por cable USB primero para activar el modo Wi-Fi.".to_string());
    };

    let udid = device.udid.clone();
    let provider = UsbmuxdProvider {
        addr: UsbmuxdAddr::default(),
        tag: 1,
        udid: udid.clone(),
        device_id: device.device_id,
        label: "iphone-battery-tray".to_string(),
    };

    let pairing_file = provider
        .get_pairing_file()
        .await
        .map_err(|_| "Desbloquea tu iPhone y toca «Confiar en esta computadora» primero.".to_string())?;

    let mut lockdown = LockdownClient::connect(&provider)
        .await
        .map_err(|e| format!("No se pudo conectar con el iPhone: {e}"))?;

    lockdown
        .start_session(&pairing_file)
        .await
        .map_err(|_| "Desbloquea tu iPhone para completar la sesión de confianza.".to_string())?;

    lockdown
        .set_value(
            "EnableWifiConnections",
            Value::Boolean(true),
            Some("com.apple.mobile.wireless_lockdown"),
        )
        .await
        .map_err(|e| format!("No se pudo activar Wi-Fi en el iPhone: {e}"))?;

    save_last_udid(&udid);

    let device_name = lockdown
        .get_value(Some("DeviceName"), None)
        .await
        .ok()
        .and_then(|v| v.as_string().map(|s| s.trim().to_string()))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "tu iPhone".to_string());

    Ok(format!(
        "¡Wi-Fi activado en {device_name}!\n\nYa puedes desconectar el cable siempre que tu iPhone y esta laptop estén en la misma red Wi-Fi.\n\nRecomendación: usa un tiempo de refresco de 30–60 segundos por Wi-Fi para ahorrar batería."
    ))
}

async fn read_battery_from_provider(
    provider: &dyn IdeviceProvider,
    transport: Transport,
) -> Result<BatteryInfo, BatteryState> {
    let pairing_file = provider
        .get_pairing_file()
        .await
        .map_err(|_| BatteryState::NeedsTrust)?;

    let mut lockdown = LockdownClient::connect(provider)
        .await
        .map_err(|_| BatteryState::Disconnected)?;

    if let Err(err) = lockdown.start_session(&pairing_file).await {
        return Err(match err {
            IdeviceError::InvalidHostID | IdeviceError::DeviceLocked => BatteryState::NeedsTrust,
            _ => BatteryState::NeedsTrust,
        });
    }

    let battery_val = lockdown
        .get_value(None, Some("com.apple.mobile.battery"))
        .await
        .map_err(|err| match err {
            IdeviceError::DeviceLocked | IdeviceError::GetProhibited => BatteryState::NeedsTrust,
            _ => BatteryState::Disconnected,
        })?;

    let Some(dict) = battery_val.as_dictionary() else {
        return Err(BatteryState::Disconnected);
    };

    let Some(raw_pct) = dict
        .get("BatteryCurrentCapacity")
        .and_then(Value::as_unsigned_integer)
    else {
        return Err(BatteryState::Disconnected);
    };

    let percentage = raw_pct.min(100) as u8;
    let is_charging = dict
        .get("BatteryIsCharging")
        .and_then(Value::as_boolean)
        .unwrap_or(false);
    let external_connected = dict
        .get("ExternalConnected")
        .and_then(Value::as_boolean)
        .unwrap_or(false);
    let fully_charged = dict
        .get("FullyCharged")
        .and_then(Value::as_boolean)
        .unwrap_or(false);

    let device_name = lockdown
        .get_value(Some("DeviceName"), None)
        .await
        .ok()
        .and_then(|v| v.as_string().map(|s| s.trim().to_string()))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "iPhone".to_string());

    Ok(BatteryInfo {
        device_name,
        percentage,
        is_charging,
        external_connected,
        fully_charged,
        transport,
    })
}

async fn try_wifi_ip(ip: IpAddr, pairing_file: idevice::pairing_file::PairingFile) -> Option<BatteryInfo> {
    let provider = TcpProvider {
        addr: ip,
        scope_id: None,
        pairing_file,
        label: "iphone-battery-tray".to_string(),
    };
    match tokio::time::timeout(
        Duration::from_millis(2200),
        read_battery_from_provider(&provider, Transport::Wifi),
    )
    .await
    {
        Ok(Ok(info)) => {
            save_last_wifi_ip(&ip.to_string());
            Some(info)
        }
        _ => None,
    }
}

async fn poll_inner(wifi_enabled: bool) -> BatteryState {
    let mut mux = match UsbmuxdConnection::default().await {
        Ok(conn) => conn,
        Err(_) => return BatteryState::ServiceUnavailable,
    };

    let devices = match mux.get_devices().await {
        Ok(list) => list,
        Err(_) => return BatteryState::ServiceUnavailable,
    };

    // 1. Always prefer USB cable if connected
    if let Some(usb_dev) = devices
        .iter()
        .find(|d| matches!(d.connection_type, Connection::Usb))
    {
        save_last_udid(&usb_dev.udid);
        let provider = UsbmuxdProvider {
            addr: UsbmuxdAddr::default(),
            tag: 1,
            udid: usb_dev.udid.clone(),
            device_id: usb_dev.device_id,
            label: "iphone-battery-tray".to_string(),
        };
        return match read_battery_from_provider(&provider, Transport::Usb).await {
            Ok(info) => BatteryState::Connected(info),
            Err(state) => state,
        };
    }

    if !wifi_enabled {
        return BatteryState::Disconnected;
    }

    // 2. Check if usbmuxd already reports any Network (Wi-Fi) device (prefer IPv4 first)
    let mut net_devices: Vec<(&str, IpAddr)> = devices
        .iter()
        .filter_map(|d| match d.connection_type {
            Connection::Network(ip) => Some((d.udid.as_str(), ip)),
            _ => None,
        })
        .collect();
    net_devices.sort_by_key(|(_, ip)| if ip.is_ipv4() { 0 } else { 1 });

    for (udid, ip) in net_devices {
        if let Ok(pf) = mux.get_pair_record(udid).await {
            if let Some(info) = try_wifi_ip(ip, pf).await {
                save_last_udid(udid);
                return BatteryState::Connected(info);
            }
        }
    }

    // 3. Fallback without classic Bonjour: use cached LastUdid + cached IP or pure-Rust mDNS
    let Some(last_udid) = load_last_udid() else {
        return BatteryState::Disconnected;
    };
    let Ok(pairing_file) = mux.get_pair_record(&last_udid).await else {
        return BatteryState::Disconnected;
    };

    // 3a. Try cached Wi-Fi IP first (fast path, ~50ms)
    let cached_ip = load_last_wifi_ip().and_then(|s| s.parse::<IpAddr>().ok());
    if let Some(ip) = cached_ip {
        if let Some(info) = try_wifi_ip(ip, pairing_file.clone()).await {
            return BatteryState::Connected(info);
        }
    }

    // 3b. Query local network via mDNS for `_apple-mobdev2._tcp.local`
    let discovered_ips = discover_ios_wifi_ips().await;
    for ip in discovered_ips {
        if Some(ip) == cached_ip {
            continue;
        }
        if let Some(info) = try_wifi_ip(ip, pairing_file.clone()).await {
            return BatteryState::Connected(info);
        }
    }

    BatteryState::Disconnected
}
