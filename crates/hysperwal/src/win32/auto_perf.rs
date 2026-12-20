//! Desempenho automatico: detecta o hardware (CPU, RAM, GPU, taxa de atualizacao do monitor,
//! bateria) e escolhe sozinho as melhores configuracoes para o wallpaper.

use crate::config::{PauseOnWindowMode, PerformanceSettings};
use serde::Serialize;
use std::sync::OnceLock;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1};
use windows::Win32::Graphics::Gdi::{DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    Low,
    Medium,
    High,
}

#[derive(Debug, Clone, Serialize)]
pub struct HardwareProfile {
    pub cpu_threads: usize,
    pub ram_gb: u64,
    pub refresh_hz: u32,
    pub gpu_name: String,
    pub gpu_vram_gb: f32,
    pub gpu_integrated: bool,
    pub has_battery: bool,
    pub on_battery: bool,
    pub tier: Tier,
    pub tier_label: String,
}

#[derive(Debug, Clone)]
struct GpuInfo {
    name: String,
    vram_gb: f32,
    integrated: bool,
}

/// DXGI so e consultado uma vez (e relativamente lento).
fn detect_gpu() -> &'static GpuInfo {
    static GPU: OnceLock<GpuInfo> = OnceLock::new();
    GPU.get_or_init(|| unsafe {
        let mut best: Option<GpuInfo> = None;
        if let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() {
            let mut i = 0u32;
            while let Ok(adapter) = factory.EnumAdapters1(i) {
                i += 1;
                let Ok(desc) = adapter.GetDesc1() else { continue };
                if desc.Flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
                    continue;
                }
                let end = desc.Description.iter().position(|&c| c == 0).unwrap_or(desc.Description.len());
                let name = String::from_utf16_lossy(&desc.Description[..end]);
                let vram_gb = desc.DedicatedVideoMemory as f32 / (1024.0 * 1024.0 * 1024.0);
                let candidate = GpuInfo {
                    name,
                    vram_gb,
                    // GPUs integradas reportam pouca memoria dedicada (128MB a 512MB).
                    integrated: vram_gb < 1.5,
                };
                if best.as_ref().map(|b| candidate.vram_gb > b.vram_gb).unwrap_or(true) {
                    best = Some(candidate);
                }
            }
        }
        best.unwrap_or(GpuInfo {
            name: "GPU desconhecida".into(),
            vram_gb: 0.0,
            integrated: true,
        })
    })
}

pub fn power_status() -> (bool, bool) {
    unsafe {
        let mut sps = SYSTEM_POWER_STATUS::default();
        if GetSystemPowerStatus(&mut sps).is_ok() {
            let has_bat = (sps.BatteryFlag & 128) == 0 && sps.BatteryFlag != 255;
            let on_bat = sps.ACLineStatus == 0;
            (has_bat, on_bat)
        } else {
            (false, false)
        }
    }
}

pub fn detect_hardware_profile() -> HardwareProfile {
    let cpu_threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);

    let ram_gb = unsafe {
        let mut ms = MEMORYSTATUSEX::default();
        ms.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut ms).is_ok() {
            ((ms.ullTotalPhys as f64) / (1024.0 * 1024.0 * 1024.0)).round().max(1.0) as u64
        } else {
            8
        }
    };

    let refresh_hz = unsafe {
        let mut dm = DEVMODEW::default();
        dm.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
        if EnumDisplaySettingsW(None, ENUM_CURRENT_SETTINGS, &mut dm).as_bool() && dm.dmDisplayFrequency > 1 {
            dm.dmDisplayFrequency
        } else {
            60
        }
    };

    let (has_battery, on_battery) = power_status();
    let gpu = detect_gpu();

    let tier = if cpu_threads <= 2 || ram_gb <= 4 || (gpu.integrated && (cpu_threads <= 4 || ram_gb <= 8)) {
        Tier::Low
    } else if !gpu.integrated && cpu_threads >= 6 && ram_gb >= 12 {
        Tier::High
    } else {
        Tier::Medium
    };

    let tier_name = match tier {
        Tier::Low => "Basico",
        Tier::Medium => "Equilibrado",
        Tier::High => "Alto Desempenho",
    };
    let tier_label = format!(
        "{} • {} threads • {} GB RAM • {} • {}Hz{}",
        tier_name,
        cpu_threads,
        ram_gb,
        gpu.name,
        refresh_hz,
        if on_battery { " • Na bateria" } else { "" }
    );

    HardwareProfile {
        cpu_threads,
        ram_gb,
        refresh_hz,
        gpu_name: gpu.name.clone(),
        gpu_vram_gb: (gpu.vram_gb * 10.0).round() / 10.0,
        gpu_integrated: gpu.integrated,
        has_battery,
        on_battery,
        tier,
        tier_label,
    }
}

/// Calcula as configuracoes ideais para o hardware atual.
/// Em bateria nao pausa de vez: baixa o FPS (so pausa de verdade se o Windows estiver em
/// "Economia de bateria").
pub fn compute_optimal_performance(current: &PerformanceSettings) -> (PerformanceSettings, HardwareProfile) {
    let hw = detect_hardware_profile();
    let mut opt = current.clone();
    opt.auto_performance = true;
    opt.pause_on_window = PauseOnWindowMode::WindowCovering;
    opt.pause_on_lock = true;
    opt.pause_on_battery = false;
    opt.pause_on_battery_saver = true;
    opt.keep_playing_when_ui_focused = true;

    let mut fps: u32 = match hw.tier {
        Tier::High => 60,
        Tier::Medium => {
            if hw.gpu_integrated {
                30
            } else {
                60
            }
        }
        Tier::Low => 30,
    };
    if hw.on_battery {
        fps = if hw.tier == Tier::Low { 24 } else { 30 };
    }
    // Nunca pedir mais quadros do que o monitor consegue mostrar.
    if hw.refresh_hz > 1 {
        fps = fps.min(hw.refresh_hz);
    }
    opt.max_fps = fps;

    opt.cover_threshold_percent = match hw.tier {
        Tier::Low => 60,
        Tier::Medium => 70,
        Tier::High => 75,
    };
    opt.low_memory_mode = hw.tier == Tier::Low || hw.ram_gb <= 8;

    (opt, hw)
}
