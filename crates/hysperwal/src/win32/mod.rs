pub mod auto_perf;
pub mod host;
pub mod media;
pub mod occlusion;
pub mod process_stats;
pub mod tray;
pub mod workerw;

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND};
use windows::Win32::Foundation::WAIT_OBJECT_0;
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, EVENT_MODIFY_STATE, OpenEventW, SetEvent, WaitForSingleObject,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, FindWindowW, SW_RESTORE, SetForegroundWindow, ShowWindow,
    ASFW_ANY,
};
use windows::core::{PCWSTR, w};

pub fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

pub struct SingleInstanceGuard {
    handle: HANDLE,
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.handle.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.handle);
            }
        }
    }
}

/// Acquires a named Windows mutex for single-instance enforcement.
/// If another instance is already running, focuses its main window and returns None.
pub fn acquire_single_instance() -> Option<SingleInstanceGuard> {
    unsafe {
        let handle = CreateMutexW(None, true, w!("Local\\Hysperwal_SingleInstance_v1")).ok()?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(handle);
            // Pede a instancia ja aberta para se mostrar pelo mesmo caminho da bandeja.
            // (Restaurar a janela por fora deixava o estado interno dela inconsistente:
            // minimizar/maximizar paravam de funcionar quando aberto pelo atalho.)
            if !signal_existing_instance() {
                focus_existing_instance();
            }
            return None;
        }
        Some(SingleInstanceGuard { handle })
    }
}

pub fn focus_existing_instance() {
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        if let Ok(hwnd) = FindWindowW(None, w!("Hysperwal")) {
            if !hwnd.0.is_null() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
                let _ = SetForegroundWindow(hwnd);
            }
        }
    }
}

pub fn get_window_class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    let len = unsafe {
        windows::Win32::UI::WindowsAndMessaging::GetClassNameW(hwnd, &mut buf)
    };
    if len > 0 {
        String::from_utf16_lossy(&buf[..len as usize])
    } else {
        String::new()
    }
}

pub fn open_folder_and_select(path: &std::path::Path) {
    let wide = to_wide(&format!("/select,\"{}\"", path.display()));
    unsafe {
        let _ = windows::Win32::UI::Shell::ShellExecuteW(
            None,
            w!("open"),
            w!("explorer.exe"),
            PCWSTR(wide.as_ptr()),
            None,
            windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
        );
    }
}

/// Define uma imagem como papel de parede estatico do Windows (SPI_SETDESKWALLPAPER).
pub fn set_windows_wallpaper(path: &str) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        SPI_SETDESKWALLPAPER, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SystemParametersInfoW,
    };
    let mut w = to_wide(path);
    unsafe {
        SystemParametersInfoW(
            SPI_SETDESKWALLPAPER,
            0,
            Some(w.as_mut_ptr() as *mut _),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )
        .is_ok()
    }
}

/// Abre um arquivo, pasta ou endereco com o programa padrao do Windows.
pub fn shell_open(target: &str) {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let t = to_wide(target);
    unsafe {
        ShellExecuteW(None, w!("open"), windows::core::PCWSTR(t.as_ptr()), None, None, SW_SHOWNORMAL);
    }
}

/// Links que o app aceita abrir (a interface nao escolhe comandos arbitrarios).
pub fn is_allowed_link(url: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.len() <= 20 && s.bytes().all(|b| b.is_ascii_digit());
    if let Some(rest) = url.strip_prefix("https://www.hysperwal.com/") {
        return !rest.bytes().any(|b| b <= 0x20 || b == b'"');
    }
    if let Some(id) = url.strip_prefix("steam://url/CommunityFilePage/") {
        return digits(id);
    }
    if let Some(id) = url.strip_prefix("https://steamcommunity.com/sharedfiles/filedetails/?id=") {
        return digits(id);
    }
    false
}

const SHOW_EVENT_NAME: PCWSTR = w!("Local\\Hysperwal_Show_v1");

/// Cria o evento nomeado que outras execucoes usam para pedir "mostre a janela".
pub fn create_show_event() -> Option<isize> {
    unsafe {
        let h = CreateEventW(None, false, false, SHOW_EVENT_NAME).ok()?;
        Some(h.0 as isize)
    }
}

/// Espera ate `ms` milissegundos pelo pedido de mostrar a janela.
pub fn wait_show_event(h: isize, ms: u32) -> bool {
    unsafe { WaitForSingleObject(HANDLE(h as *mut core::ffi::c_void), ms) == WAIT_OBJECT_0 }
}

/// Sinaliza a instancia ja aberta. Retorna false se nao conseguiu.
pub fn signal_existing_instance() -> bool {
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        match OpenEventW(EVENT_MODIFY_STATE, false, SHOW_EVENT_NAME) {
            Ok(h) => {
                let ok = SetEvent(h).is_ok();
                let _ = CloseHandle(h);
                ok
            }
            Err(_) => false,
        }
    }
}
