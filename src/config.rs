use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::ptr;

use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_DWORD, REG_OPTION_NON_VOLATILE,
    RegCloseKey, RegCreateKeyExW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};

const APP_SUBKEY: &str = "Software\\iPhoneBatteryTray";
const SCALE_VALUE_NAME: &str = "IconScalePct";
const REFRESH_VALUE_NAME: &str = "RefreshSeconds";

pub const SCALE_OPTIONS: [u8; 5] = [100, 90, 80, 70, 60];
pub const DEFAULT_SCALE_PCT: u8 = 100;

pub const REFRESH_PRESETS: [u64; 6] = [2, 5, 10, 15, 30, 60];
pub const MIN_REFRESH_SECS: u64 = 1;
pub const MAX_REFRESH_SECS: u64 = 60;
pub const DEFAULT_REFRESH_SECS: u64 = 5;

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn read_dword(value_name: &str) -> Option<u32> {
    let subkey = to_wide(APP_SUBKEY);
    let name = to_wide(value_name);
    let mut hkey: HKEY = ptr::null_mut();

    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey)
            != ERROR_SUCCESS
        {
            return None;
        }

        let mut value: u32 = 0;
        let mut value_type: u32 = 0;
        let mut data_len: u32 = std::mem::size_of::<u32>() as u32;
        let res = RegQueryValueExW(
            hkey,
            name.as_ptr(),
            ptr::null_mut(),
            &mut value_type,
            (&mut value as *mut u32).cast::<u8>(),
            &mut data_len,
        );
        RegCloseKey(hkey);

        if res == ERROR_SUCCESS && value_type == REG_DWORD {
            Some(value)
        } else {
            None
        }
    }
}

fn write_dword(value_name: &str, value: u32) {
    let subkey = to_wide(APP_SUBKEY);
    let name = to_wide(value_name);
    let mut hkey: HKEY = ptr::null_mut();

    unsafe {
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            ptr::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            ptr::null(),
            &mut hkey,
            ptr::null_mut(),
        ) != ERROR_SUCCESS
        {
            return;
        }

        let _ = RegSetValueExW(
            hkey,
            name.as_ptr(),
            0,
            REG_DWORD,
            (&value as *const u32).cast::<u8>(),
            std::mem::size_of::<u32>() as u32,
        );
        RegCloseKey(hkey);
    }
}

pub fn load_scale_pct() -> u8 {
    if let Some(val) = read_dword(SCALE_VALUE_NAME) {
        let pct = val.clamp(60, 100) as u8;
        if SCALE_OPTIONS.contains(&pct) {
            return pct;
        }
    }
    DEFAULT_SCALE_PCT
}

pub fn save_scale_pct(scale_pct: u8) {
    write_dword(SCALE_VALUE_NAME, scale_pct as u32);
}

pub fn load_refresh_secs() -> u64 {
    if let Some(val) = read_dword(REFRESH_VALUE_NAME) {
        let secs = val as u64;
        if (MIN_REFRESH_SECS..=MAX_REFRESH_SECS).contains(&secs) {
            return secs;
        }
    }
    DEFAULT_REFRESH_SECS
}

pub fn save_refresh_secs(secs: u64) {
    let clamped = secs.clamp(MIN_REFRESH_SECS, MAX_REFRESH_SECS) as u32;
    write_dword(REFRESH_VALUE_NAME, clamped);
}
