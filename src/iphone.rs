use std::time::Duration;

use idevice::{
    IdeviceError, IdeviceService,
    provider::{IdeviceProvider, UsbmuxdProvider},
    services::lockdown::LockdownClient,
    usbmuxd::{Connection, UsbmuxdAddr, UsbmuxdConnection},
};
use plist::Value;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatteryInfo {
    pub device_name: String,
    pub percentage: u8,
    pub is_charging: bool,
    pub external_connected: bool,
    pub fully_charged: bool,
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
                    "Conectado por USB"
                };
                format!("{}: {}% — {}", info.device_name, info.percentage, status)
            }
            BatteryState::NeedsTrust => {
                "iPhone conectado — Desbloquea y toca «Confiar» en tu iPhone".to_string()
            }
            BatteryState::Disconnected => {
                "iPhone desconectado — Conecta tu iPhone por cable USB".to_string()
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
                    "USB"
                };
                format!("{}: {}% ({})", info.device_name, info.percentage, status)
            }
            BatteryState::NeedsTrust => "Esperando confianza en el iPhone...".to_string(),
            BatteryState::Disconnected => "Sin iPhone conectado por USB".to_string(),
            BatteryState::ServiceUnavailable => "Abre «Dispositivos Apple»".to_string(),
        }
    }
}

pub async fn poll_iphone_battery() -> BatteryState {
    match tokio::time::timeout(Duration::from_secs(5), poll_inner()).await {
        Ok(state) => state,
        Err(_) => BatteryState::Disconnected,
    }
}

async fn poll_inner() -> BatteryState {
    let mut mux = match UsbmuxdConnection::default().await {
        Ok(conn) => conn,
        Err(_) => return BatteryState::ServiceUnavailable,
    };

    let devices = match mux.get_devices().await {
        Ok(list) => list,
        Err(_) => return BatteryState::ServiceUnavailable,
    };

    let Some(device) = devices
        .into_iter()
        .find(|d| matches!(d.connection_type, Connection::Usb))
    else {
        return BatteryState::Disconnected;
    };

    let provider = UsbmuxdProvider {
        addr: UsbmuxdAddr::default(),
        tag: 1,
        udid: device.udid,
        device_id: device.device_id,
        label: "iphone-battery-tray".to_string(),
    };

    let pairing_file = match provider.get_pairing_file().await {
        Ok(pf) => pf,
        Err(_) => return BatteryState::NeedsTrust,
    };

    let mut lockdown = match LockdownClient::connect(&provider).await {
        Ok(client) => client,
        Err(_) => return BatteryState::Disconnected,
    };

    if let Err(err) = lockdown.start_session(&pairing_file).await {
        return match err {
            IdeviceError::InvalidHostID | IdeviceError::DeviceLocked => BatteryState::NeedsTrust,
            _ => BatteryState::NeedsTrust,
        };
    }

    let battery_val = match lockdown
        .get_value(None, Some("com.apple.mobile.battery"))
        .await
    {
        Ok(v) => v,
        Err(IdeviceError::DeviceLocked | IdeviceError::GetProhibited) => {
            return BatteryState::NeedsTrust;
        }
        Err(_) => return BatteryState::Disconnected,
    };

    let Some(dict) = battery_val.as_dictionary() else {
        return BatteryState::Disconnected;
    };

    let Some(raw_pct) = dict
        .get("BatteryCurrentCapacity")
        .and_then(Value::as_unsigned_integer)
    else {
        return BatteryState::Disconnected;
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

    BatteryState::Connected(BatteryInfo {
        device_name,
        percentage,
        is_charging,
        external_connected,
        fully_charged,
    })
}
