use crate::config::{PauseOnWindowMode, PerformanceSettings};
use crate::win32::get_window_class_name;
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::StationsAndDesktops::{
    DESKTOP_ACCESS_FLAGS, DESKTOP_CONTROL_FLAGS, OpenInputDesktop,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GWL_EXSTYLE, GetForegroundWindow, GetWindowLongW,
    GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed,
    WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
};
use windows::core::BOOL;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PauseReason {
    None,
    Manual,
    WindowCovering,
    FullscreenApp,
    WindowFocused,
    OnBattery,
    BatterySaver,
    WorkstationLocked,
}

impl PauseReason {
    pub fn as_pt_label(&self) -> &'static str {
        match self {
            PauseReason::None => "Renderizando",
            PauseReason::Manual => "Pausado manualmente",
            PauseReason::WindowCovering => "Pausado (Janela na frente)",
            PauseReason::FullscreenApp => "Pausado (App em tela cheia)",
            PauseReason::WindowFocused => "Pausado (Janela em foco)",
            PauseReason::OnBattery => "Pausado (Na bateria)",
            PauseReason::BatterySaver => "Pausado (Economia de bateria)",
            PauseReason::WorkstationLocked => "Pausado (Tela bloqueada)",
        }
    }

    pub fn is_paused(&self) -> bool {
        !matches!(self, PauseReason::None)
    }
}

fn is_shell_or_desktop_class(class_name: &str) -> bool {
    matches!(
        class_name,
        "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "NotifyIconOverflowWindow"
            | "TaskListThumbnailWnd"
            | "ForegroundStaging"
            | "MultitaskingViewFrame"
            | "DV2ControlHost"
    )
}

fn is_window_cloaked(hwnd: HWND) -> bool {
    let mut cloaked: u32 = 0;
    let res = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut _,
            std::mem::size_of::<u32>() as u32,
        )
    };
    res.is_ok() && cloaked != 0
}

fn get_actual_window_rect(hwnd: HWND) -> Option<RECT> {
    let mut rect = RECT::default();
    let dwm_ok = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut rect as *mut RECT as *mut _,
            std::mem::size_of::<RECT>() as u32,
        )
        .is_ok()
    };
    if dwm_ok && rect.right > rect.left && rect.bottom > rect.top {
        return Some(rect);
    }
    unsafe {
        if GetWindowRect(hwnd, &mut rect).is_ok() && rect.right > rect.left && rect.bottom > rect.top
        {
            return Some(rect);
        }
    }
    None
}

fn rect_intersection_area(a: RECT, b: RECT) -> i64 {
    let left = a.left.max(b.left);
    let top = a.top.max(b.top);
    let right = a.right.min(b.right);
    let bottom = a.bottom.min(b.bottom);
    if right <= left || bottom <= top {
        0
    } else {
        (right - left) as i64 * (bottom - top) as i64
    }
}

pub fn is_workstation_locked() -> bool {
    unsafe {
        match OpenInputDesktop(
            DESKTOP_CONTROL_FLAGS(0),
            false,
            DESKTOP_ACCESS_FLAGS(0x0001),
        ) {
            Ok(h) => {
                let _ = CloseHandle(windows::Win32::Foundation::HANDLE(h.0));
                false
            }
            Err(_) => true,
        }
    }
}

struct OcclusionScanState {
    target_rect: RECT,
    target_area: i64,
    own_pid: u32,
    ignore_own_ui: bool,
    max_single_cover_ratio: f32,
    has_maximized_covering: bool,
    has_fullscreen_covering: bool,
}

pub fn evaluate_pause_reason(
    manual_paused: bool,
    perf: &PerformanceSettings,
    target_rect: RECT,
) -> PauseReason {
    if manual_paused {
        return PauseReason::Manual;
    }

    if perf.pause_on_lock && is_workstation_locked() {
        return PauseReason::WorkstationLocked;
    }

    if perf.pause_on_battery || perf.pause_on_battery_saver {
        let mut sps = SYSTEM_POWER_STATUS::default();
        if unsafe { GetSystemPowerStatus(&mut sps).is_ok() } {
            // ACLineStatus == 0 means running on battery (255 = unknown/desktop PC)
            if perf.pause_on_battery && sps.ACLineStatus == 0 {
                return PauseReason::OnBattery;
            }
            // SystemStatusFlag == 1 means Windows Battery Saver is ON
            if perf.pause_on_battery_saver && sps.SystemStatusFlag == 1 {
                return PauseReason::BatterySaver;
            }
        }
    }

    if perf.pause_on_window == PauseOnWindowMode::Never {
        return PauseReason::None;
    }

    let own_pid = std::process::id();

    if perf.pause_on_window == PauseOnWindowMode::AnyFocusedWindow {
        let fg = unsafe { GetForegroundWindow() };
        if !fg.0.is_null() {
            let mut fg_pid: u32 = 0;
            unsafe {
                GetWindowThreadProcessId(fg, Some(&mut fg_pid));
            }
            let cls = get_window_class_name(fg);
            if !is_shell_or_desktop_class(&cls)
                && (fg_pid != own_pid || !perf.keep_playing_when_ui_focused)
            {
                if unsafe { IsWindowVisible(fg).as_bool() && !IsIconic(fg).as_bool() }
                    && !is_window_cloaked(fg)
                {
                    if let Some(r) = get_actual_window_rect(fg) {
                        if rect_intersection_area(r, target_rect) > 0 {
                            return PauseReason::WindowFocused;
                        }
                    }
                }
            }
        }
        return PauseReason::None;
    }

    let target_area = ((target_rect.right - target_rect.left).max(1) as i64)
        * ((target_rect.bottom - target_rect.top).max(1) as i64);

    let mut state = OcclusionScanState {
        target_rect,
        target_area,
        own_pid,
        ignore_own_ui: perf.keep_playing_when_ui_focused,
        max_single_cover_ratio: 0.0,
        has_maximized_covering: false,
        has_fullscreen_covering: false,
    };

    unsafe extern "system" fn scan_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let st = &mut *(lparam.0 as *mut OcclusionScanState);

        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return BOOL(1);
        }

        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == st.own_pid && st.ignore_own_ui {
            return BOOL(1);
        }

        let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        // Skip click-through transparent overlays and tiny tool windows
        if (ex_style & WS_EX_TRANSPARENT.0 != 0 && ex_style & WS_EX_LAYERED.0 != 0)
            || (ex_style & WS_EX_TOOLWINDOW.0 != 0)
        {
            return BOOL(1);
        }

        let cls = get_window_class_name(hwnd);
        if is_shell_or_desktop_class(&cls) {
            return BOOL(1);
        }

        if is_window_cloaked(hwnd) {
            return BOOL(1);
        }

        if let Some(r) = get_actual_window_rect(hwnd) {
            let inter = rect_intersection_area(r, st.target_rect);
            if inter <= 0 {
                return BOOL(1);
            }
            let ratio = inter as f32 / st.target_area as f32;
            if ratio > st.max_single_cover_ratio {
                st.max_single_cover_ratio = ratio;
            }
            if ratio >= 0.97 {
                st.has_fullscreen_covering = true;
                return BOOL(0);
            }
            if IsZoomed(hwnd).as_bool() && ratio >= 0.45 {
                st.has_maximized_covering = true;
            }
        }

        BOOL(1)
    }

    unsafe {
        let _ = EnumWindows(
            Some(scan_proc),
            LPARAM(&mut state as *mut OcclusionScanState as isize),
        );
    }

    match perf.pause_on_window {
        PauseOnWindowMode::Fullscreen => {
            if state.has_fullscreen_covering {
                PauseReason::FullscreenApp
            } else {
                PauseReason::None
            }
        }
        PauseOnWindowMode::WindowCovering => {
            let threshold = (perf.cover_threshold_percent.clamp(30, 100) as f32) / 100.0;
            if state.has_fullscreen_covering {
                PauseReason::FullscreenApp
            } else if state.has_maximized_covering || state.max_single_cover_ratio >= threshold {
                PauseReason::WindowCovering
            } else {
                PauseReason::None
            }
        }
        PauseOnWindowMode::Never | PauseOnWindowMode::AnyFocusedWindow => PauseReason::None,
    }
}
