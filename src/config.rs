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

pub const SCALE_OPTIONS: [u8; 5] = [100, 90, 80, 70, 60];
pub const DEFAULT_SCALE_PCT: u8 = 100;

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

pub fn load_scale_pct() -> u8 {
    let subkey = to_wide(APP_SUBKEY);
    let name = to_wide(SCALE_VALUE_NAME);
    let mut hkey: HKEY = ptr::null_mut();

    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey)
            != ERROR_SUCCESS
        {
            return DEFAULT_SCALE_PCT;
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
            let pct = value.clamp(60, 100) as u8;
            if SCALE_OPTIONS.contains(&pct) {
                return pct;
            }
        }
    }

    DEFAULT_SCALE_PCT
}

pub fn save_scale_pct(scale_pct: u8) {
    let subkey = to_wide(APP_SUBKEY);
    let name = to_wide(SCALE_VALUE_NAME);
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

        let value: u32 = scale_pct as u32;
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
