use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{COLOR_BTNFACE, DEFAULT_GUI_FONT, GetStockObject};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BS_DEFPUSHBUTTON, BS_PUSHBUTTON, CreateWindowExW, DefWindowProcW, DestroyWindow,
    DispatchMessageW, ES_AUTOHSCROLL, ES_NUMBER, GWLP_USERDATA, GetMessageW, GetSystemMetrics,
    GetWindowLongPtrW, GetWindowTextW, IDCANCEL, IDOK, IsDialogMessageW, MB_ICONINFORMATION,
    MB_ICONWARNING, MB_OK, MB_TOPMOST, MSG, MessageBoxW, PostQuitMessage, RegisterClassExW,
    SM_CXSCREEN, SM_CYSCREEN, SW_SHOW, SendMessageW, SetForegroundWindow, SetWindowLongPtrW,
    ShowWindow, TranslateMessage, WM_CLOSE, WM_COMMAND, WM_DESTROY, WM_SETFONT, WNDCLASSEXW,
    WS_BORDER, WS_CAPTION, WS_CHILD, WS_EX_CLIENTEDGE, WS_EX_DLGMODALFRAME, WS_EX_TOPMOST,
    WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
};

use crate::config::{MAX_REFRESH_SECS, MIN_REFRESH_SECS};

pub fn show_info_message(title: &str, body: &str, is_warning: bool) {
    let t = to_wide(title);
    let b = to_wide(body);
    let flags = MB_OK | MB_TOPMOST | if is_warning { MB_ICONWARNING } else { MB_ICONINFORMATION };
    unsafe {
        MessageBoxW(ptr::null_mut(), b.as_ptr(), t.as_ptr(), flags);
    }
}

const ID_EDIT: usize = 101;
const EM_SETSEL: u32 = 0x00B1;
const EM_SETLIMITTEXT: u32 = 0x00C5;

static DIALOG_OPEN: AtomicBool = AtomicBool::new(false);

struct DialogState {
    edit_hwnd: HWND,
    result: Option<u64>,
}

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

/// Opens a small native Win32 input dialog to choose a custom refresh interval (1..=60s).
/// Returns `None` if cancelled or if another dialog is already open.
pub fn prompt_custom_refresh_secs(current_secs: u64) -> Option<u64> {
    if DIALOG_OPEN
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return None;
    }

    let result = show_dialog_inner(current_secs);
    DIALOG_OPEN.store(false, Ordering::SeqCst);
    result
}

fn show_dialog_inner(current_secs: u64) -> Option<u64> {
    unsafe {
        let hinstance = GetModuleHandleW(ptr::null());
        let class_name = to_wide("iPhoneBatteryTrayRefreshDialog");

        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(dialog_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: ptr::null_mut(),
            hCursor: ptr::null_mut(),
            hbrBackground: (COLOR_BTNFACE + 1) as _,
            lpszMenuName: ptr::null(),
            lpszClassName: class_name.as_ptr(),
            hIconSm: ptr::null_mut(),
        };
        RegisterClassExW(&wc);

        let win_w = 310;
        let win_h = 155;
        let screen_w = GetSystemMetrics(SM_CXSCREEN);
        let screen_h = GetSystemMetrics(SM_CYSCREEN);
        let pos_x = (screen_w - win_w) / 2;
        let pos_y = (screen_h - win_h) / 2;

        let title = to_wide("Tiempo de refresco");
        let hwnd = CreateWindowExW(
            WS_EX_DLGMODALFRAME | WS_EX_TOPMOST,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_CAPTION | WS_SYSMENU | WS_VISIBLE,
            pos_x,
            pos_y,
            win_w,
            win_h,
            ptr::null_mut(),
            ptr::null_mut(),
            hinstance,
            ptr::null(),
        );
        if hwnd.is_null() {
            return None;
        }

        let font = GetStockObject(DEFAULT_GUI_FONT);

        // Label
        let static_cls = to_wide("STATIC");
        let label_txt = to_wide("Intervalo en segundos (1 a 60):");
        let label_hwnd = CreateWindowExW(
            0,
            static_cls.as_ptr(),
            label_txt.as_ptr(),
            WS_CHILD | WS_VISIBLE,
            16,
            16,
            265,
            20,
            hwnd,
            ptr::null_mut(),
            hinstance,
            ptr::null(),
        );
        SendMessageW(label_hwnd, WM_SETFONT, font as WPARAM, 1);

        // Numeric edit box
        let edit_cls = to_wide("EDIT");
        let initial_txt = to_wide(&current_secs.to_string());
        let edit_hwnd = CreateWindowExW(
            WS_EX_CLIENTEDGE,
            edit_cls.as_ptr(),
            initial_txt.as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_BORDER | WS_TABSTOP | ES_NUMBER as u32 | ES_AUTOHSCROLL as u32,
            16,
            40,
            262,
            24,
            hwnd,
            ID_EDIT as _,
            hinstance,
            ptr::null(),
        );
        SendMessageW(edit_hwnd, WM_SETFONT, font as WPARAM, 1);
        SendMessageW(edit_hwnd, EM_SETLIMITTEXT, 2, 0);
        SendMessageW(edit_hwnd, EM_SETSEL, 0, -1);

        // Buttons
        let btn_cls = to_wide("BUTTON");
        let ok_txt = to_wide("Guardar");
        let ok_hwnd = CreateWindowExW(
            0,
            btn_cls.as_ptr(),
            ok_txt.as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
            96,
            78,
            88,
            28,
            hwnd,
            IDOK as _,
            hinstance,
            ptr::null(),
        );
        SendMessageW(ok_hwnd, WM_SETFONT, font as WPARAM, 1);

        let cancel_txt = to_wide("Cancelar");
        let cancel_hwnd = CreateWindowExW(
            0,
            btn_cls.as_ptr(),
            cancel_txt.as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_PUSHBUTTON as u32,
            190,
            78,
            88,
            28,
            hwnd,
            IDCANCEL as _,
            hinstance,
            ptr::null(),
        );
        SendMessageW(cancel_hwnd, WM_SETFONT, font as WPARAM, 1);

        let mut state = Box::new(DialogState {
            edit_hwnd,
            result: None,
        });
        let state_ptr = (&mut *state) as *mut DialogState;
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);

        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus(edit_hwnd);

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
            if IsDialogMessageW(hwnd, &msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        state.result
    }
}

unsafe extern "system" fn dialog_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_COMMAND => {
            let cmd_id = (wparam & 0xFFFF) as i32;
            if cmd_id == IDOK {
                let state_ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut DialogState };
                if !state_ptr.is_null() {
                    let state = unsafe { &mut *state_ptr };
                    let mut buf = [0u16; 16];
                    let len = unsafe {
                        GetWindowTextW(state.edit_hwnd, buf.as_mut_ptr(), buf.len() as i32)
                    };
                    let text = String::from_utf16_lossy(&buf[..len.max(0) as usize]);
                    match text.trim().parse::<u64>() {
                        Ok(secs) if (MIN_REFRESH_SECS..=MAX_REFRESH_SECS).contains(&secs) => {
                            state.result = Some(secs);
                            unsafe { DestroyWindow(hwnd) };
                        }
                        _ => {
                            let warn_txt = to_wide("Ingresa un número entre 1 y 60 segundos.");
                            let warn_title = to_wide("Valor no válido");
                            unsafe {
                                MessageBoxW(
                                    hwnd,
                                    warn_txt.as_ptr(),
                                    warn_title.as_ptr(),
                                    MB_OK | MB_ICONWARNING,
                                );
                            }
                        }
                    }
                }
                return 0;
            } else if cmd_id == IDCANCEL {
                unsafe { DestroyWindow(hwnd) };
                return 0;
            }
        }
        WM_CLOSE => {
            unsafe { DestroyWindow(hwnd) };
            return 0;
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            return 0;
        }
        _ => {}
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}
