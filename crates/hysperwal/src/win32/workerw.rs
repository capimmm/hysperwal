use serde::{Deserialize, Serialize};
use std::ffi::c_void;
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::core::BOOL;
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, InvalidateRect, MONITORINFOEXW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, FindWindowW, GetSystemMetrics, SM_CXVIRTUALSCREEN,
    SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SMTO_NORMAL, SPI_SETDESKWALLPAPER,
    SPIF_SENDCHANGE, SendMessageTimeoutW, SystemParametersInfoW,
};
use windows::core::w;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MonitorInfo {
    pub index: usize,
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub is_primary: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct VirtualScreenRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

pub fn get_virtual_screen() -> VirtualScreenRect {
    unsafe {
        let x = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let y = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let width = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1);
        let height = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1);
        VirtualScreenRect {
            x,
            y,
            width,
            height,
        }
    }
}

pub fn enumerate_monitors() -> Vec<MonitorInfo> {
    let mut monitors: Vec<MonitorInfo> = Vec::new();
    unsafe extern "system" fn enum_proc(
        hmon: HMONITOR,
        _hdc: HDC,
        _rect: *mut RECT,
        data: LPARAM,
    ) -> BOOL {
        let list = &mut *(data.0 as *mut Vec<MonitorInfo>);
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(hmon, &mut info.monitorInfo as *mut _).as_bool() {
            let r = info.monitorInfo.rcMonitor;
            let raw_name = &info.szDevice;
            let end = raw_name
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(raw_name.len());
            let dev_name = String::from_utf16_lossy(&raw_name[..end]);
            let is_primary = (info.monitorInfo.dwFlags & 1) != 0;
            let idx = list.len();
            let friendly = if is_primary {
                format!("Monitor {} (Principal) - {}x{}", idx + 1, r.right - r.left, r.bottom - r.top)
            } else {
                format!("Monitor {} ({}) - {}x{}", idx + 1, dev_name.trim_start_matches("\\\\.\\"), r.right - r.left, r.bottom - r.top)
            };
            list.push(MonitorInfo {
                index: idx,
                name: friendly,
                x: r.left,
                y: r.top,
                width: (r.right - r.left).max(1),
                height: (r.bottom - r.top).max(1),
                is_primary,
            });
        }
        BOOL(1)
    }

    unsafe {
        let ptr = &mut monitors as *mut Vec<MonitorInfo> as isize;
        let _ = EnumDisplayMonitors(None, None, Some(enum_proc), LPARAM(ptr));
    }

    if monitors.is_empty() {
        let v = get_virtual_screen();
        monitors.push(MonitorInfo {
            index: 0,
            name: format!("Monitor 1 - {}x{}", v.width, v.height),
            x: v.x,
            y: v.y,
            width: v.width,
            height: v.height,
            is_primary: true,
        });
    }

    monitors
}

/// Resolves target screen bounds in absolute virtual screen coordinates,
/// plus the offset relative to the WorkerW parent window.
pub fn resolve_target_rect(monitor_index: Option<usize>) -> (RECT, RECT) {
    let vs = get_virtual_screen();
    let abs_rect = match monitor_index {
        Some(idx) => {
            let mons = enumerate_monitors();
            if let Some(m) = mons.get(idx).or_else(|| mons.first()) {
                RECT {
                    left: m.x,
                    top: m.y,
                    right: m.x + m.width,
                    bottom: m.y + m.height,
                }
            } else {
                RECT {
                    left: vs.x,
                    top: vs.y,
                    right: vs.x + vs.width,
                    bottom: vs.y + vs.height,
                }
            }
        }
        None => RECT {
            left: vs.x,
            top: vs.y,
            right: vs.x + vs.width,
            bottom: vs.y + vs.height,
        },
    };

    let rel_rect = RECT {
        left: abs_rect.left - vs.x,
        top: abs_rect.top - vs.y,
        right: abs_rect.right - vs.x,
        bottom: abs_rect.bottom - vs.y,
    };

    (abs_rect, rel_rect)
}

/// Finds or spawns the Windows 10/11 WorkerW window positioned directly behind
/// desktop icons (`SHELLDLL_DefView`), so child wallpaper windows appear behind icons.
pub fn find_workerw_host() -> Option<HWND> {
    unsafe {
        let progman = FindWindowW(w!("Progman"), None).ok()?;
        if progman.0.is_null() {
            return None;
        }

        // Magic undocumented message that tells Progman to spawn the WorkerW desktop layer
        let mut result: usize = 0;
        let _ = SendMessageTimeoutW(
            progman,
            0x052C,
            WPARAM(0xD),
            LPARAM(0x1),
            SMTO_NORMAL,
            1000,
            Some(&mut result),
        );

        let mut workerw: HWND = HWND(std::ptr::null_mut());

        unsafe extern "system" fn find_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
            let out = &mut *(lparam.0 as *mut HWND);
            if let Ok(def_view) = FindWindowExW(Some(hwnd), None, w!("SHELLDLL_DefView"), None) {
                if !def_view.0.is_null() {
                    if let Ok(w) = FindWindowExW(None, Some(hwnd), w!("WorkerW"), None) {
                        if !w.0.is_null() {
                            *out = w;
                            return BOOL(0);
                        }
                    }
                }
            }
            BOOL(1)
        }

        let _ = EnumWindows(Some(find_proc), LPARAM(&mut workerw as *mut HWND as isize));

        if workerw.0.is_null() {
            // Fallback for Windows builds where WorkerW is a child of Progman
            if let Ok(child_w) = FindWindowExW(Some(progman), None, w!("WorkerW"), None) {
                if !child_w.0.is_null() {
                    workerw = child_w;
                }
            }
        }

        if workerw.0.is_null() {
            let mut res2: usize = 0;
            let _ = SendMessageTimeoutW(
                progman,
                0x052C,
                WPARAM(0),
                LPARAM(0),
                SMTO_NORMAL,
                1000,
                Some(&mut res2),
            );
            let _ = EnumWindows(Some(find_proc), LPARAM(&mut workerw as *mut HWND as isize));
        }

        if workerw.0.is_null() {
            Some(progman)
        } else {
            Some(workerw)
        }
    }
}

/// Forces Windows Explorer to repaint the user's original desktop wallpaper cleanly on exit.
pub fn restore_desktop_wallpaper() {
    unsafe {
        if let Some(workerw) = find_workerw_host() {
            let _ = InvalidateRect(Some(workerw), None, true);
        }
        let _ = SystemParametersInfoW(
            SPI_SETDESKWALLPAPER,
            0,
            None::<*mut c_void>,
            SPIF_SENDCHANGE,
        );
    }
}
