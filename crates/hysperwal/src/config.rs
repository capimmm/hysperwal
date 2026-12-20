use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_SZ, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW,
    RegCloseKey,
};
use windows::core::{PCWSTR, w};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MediaKind {
    Shader,
    Image,
    AnimatedImage,
    Video,
    Html,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WallpaperItem {
    pub id: String,
    pub title: String,
    pub kind: MediaKind,
    /// For built-in shaders: "waves_bw" | "liquid_emerald" | "aurora_dark".
    /// For local files: absolute path string.
    pub source: String,
    pub builtin: bool,
    pub added_at: u64,
    pub file_size_bytes: u64,
    /// "local" | "wallhaven" | "steam" | "community"
    #[serde(default)]
    pub origin: String,
    /// Disponivel para a comunidade quando o app esta aberto/online.
    #[serde(default)]
    pub shared: bool,
    #[serde(default)]
    pub favorite: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FitMode {
    /// Adapta: preenche se a proporcao e parecida com a da tela, senao mostra inteira sobre fundo desfocado.
    Auto,
    Cover,
    Contain,
    Fill,
    Center,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PauseOnWindowMode {
    Never,
    Fullscreen,
    WindowCovering,
    AnyFocusedWindow,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct VisualSettings {
    pub fit_mode: FitMode,
    pub brightness: f32,
    pub contrast: f32,
    pub saturate: f32,
    pub blur_px: f32,
    pub playback_speed: f32,
    pub volume: u8,
    /// Silencia todo o audio do wallpaper (video, HTML, WebAudio).
    pub muted: bool,
    pub monitor_index: Option<usize>,
}

impl Default for VisualSettings {
    fn default() -> Self {
        Self {
            fit_mode: FitMode::Auto,
            brightness: 100.0,
            contrast: 100.0,
            saturate: 100.0,
            blur_px: 0.0,
            playback_speed: 1.0,
            volume: 40,
            muted: false,
            monitor_index: Some(0),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PerformanceSettings {
    pub auto_performance: bool,
    pub pause_on_window: PauseOnWindowMode,
    pub cover_threshold_percent: u8,
    pub keep_playing_when_ui_focused: bool,
    pub pause_on_battery: bool,
    pub pause_on_battery_saver: bool,
    pub pause_on_lock: bool,
    pub mute_when_window_covers: bool,
    pub max_fps: u32,
    pub low_memory_mode: bool,
    pub ui_wave_speed: f32,
}

impl Default for PerformanceSettings {
    fn default() -> Self {
        Self {
            auto_performance: true,
            pause_on_window: PauseOnWindowMode::WindowCovering,
            cover_threshold_percent: 75,
            keep_playing_when_ui_focused: true,
            pause_on_battery: true,
            pause_on_battery_saver: true,
            pause_on_lock: true,
            mute_when_window_covers: true,
            max_fps: 60,
            low_memory_mode: false,
            ui_wave_speed: 1.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SourceCfg {
    pub id: String,
    pub name: String,
    /// Pode conter {query} e {page}.
    pub url: String,
    pub header_name: String,
    /// Valor do cabecalho cifrado com DPAPI ("dpapi:<hex>").
    pub header_value: String,
}

/// Widget desenhado por cima do wallpaper (area de trabalho).
/// kinds: clock, analog, date, text, calendar, countdown, progress, music, image
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Widget {
    pub id: String,
    pub kind: String,
    /// Texto (text), titulo (countdown), URL https ou caminho do arquivo (image).
    pub text: String,
    /// Posicao em % da tela (centro do widget).
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub color: String,
    pub opacity: f32,
    pub seconds: bool,
    pub h24: bool,
    pub font: String,
    pub bold: bool,
    pub italic: bool,
    /// "left" | "center" | "right"
    pub align: String,
    /// Cartao de vidro por tras do widget.
    pub glass: bool,
    /// Entrada: "slide" (vem de fora da tela) | "pop" | "fade" | "none"
    pub anim: String,
    /// Countdown: data/hora alvo (YYYY-MM-DDTHH:MM).
    pub target: String,
}

impl Default for Widget {
    fn default() -> Self {
        Self {
            id: String::new(), kind: "clock".into(), text: String::new(), x: 50.0, y: 50.0, size: 72.0,
            color: "#ffffff".into(), opacity: 0.95, seconds: false, h24: true, font: "Segoe UI Variable Display".into(),
            bold: false, italic: false, align: "center".into(), glass: false, anim: "slide".into(), target: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SystemSettings {
    pub start_with_windows: bool,
    pub minimize_to_tray_on_close: bool,
    pub start_minimized: bool,
    pub share_community_live: bool,
    pub community_nickname: String,
    /// Fontes de wallpapers por API adicionadas pelo usuario (testadas antes de salvar).
    pub sources: Vec<SourceCfg>,
    /// Pares adicionados manualmente ("ip:porta"), para internet/VPN.
    pub community_peers: Vec<String>,
    /// Janela transparente com cantos arredondados suaves (vale para Windows 10; reinicie o app).
    pub round_window: bool,
}

impl Default for SystemSettings {
    fn default() -> Self {
        let user = std::env::var("USERNAME").unwrap_or_else(|_| "Usuario".into());
        Self {
            start_with_windows: false,
            minimize_to_tray_on_close: true,
            start_minimized: false,
            share_community_live: false,
            community_nickname: user,
            sources: Vec::new(),
            community_peers: Vec::new(),
            round_window: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub active_wallpaper_id: Option<String>,
    pub paused_manually: bool,
    pub items: Vec<WallpaperItem>,
    pub visual: VisualSettings,
    pub performance: PerformanceSettings,
    pub system: SystemSettings,
    pub widgets_enabled: bool,
    pub widgets: Vec<Widget>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            active_wallpaper_id: Some("builtin_waves_bw".to_string()),
            paused_manually: false,
            items: builtin_wallpapers(),
            visual: VisualSettings::default(),
            performance: PerformanceSettings::default(),
            system: SystemSettings::default(),
            widgets_enabled: false,
            widgets: Vec::new(),
        }
    }
}

pub fn builtin_wallpapers() -> Vec<WallpaperItem> {
    vec![
        WallpaperItem {
            id: "builtin_waves_bw".to_string(),
            title: "Ondas Monocromáticas".to_string(),
            kind: MediaKind::Shader,
            source: "waves_bw".to_string(),
            builtin: true,
            added_at: 1,
            file_size_bytes: 0,
            origin: "builtin".into(),
            shared: false,
            favorite: false,
        },
        WallpaperItem {
            id: "builtin_liquid_emerald".to_string(),
            title: "Vidro Líquido Esmeralda".to_string(),
            kind: MediaKind::Shader,
            source: "liquid_emerald".to_string(),
            builtin: true,
            added_at: 2,
            file_size_bytes: 0,
            origin: "builtin".into(),
            shared: false,
            favorite: false,
        },
        WallpaperItem {
            id: "builtin_aurora_dark".to_string(),
            title: "Fluxo Carbono".to_string(),
            kind: MediaKind::Shader,
            source: "aurora_dark".to_string(),
            builtin: true,
            added_at: 3,
            file_size_bytes: 0,
            origin: "builtin".into(),
            shared: false,
            favorite: false,
        },
    ]
}

pub fn config_dir() -> PathBuf {
    static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
        let new_dir = base.join("Hysperwal");
        // Migracao da versao antiga (CapimmWallpaper): copia so o config.json.
        let old_cfg = base.join("CapimmWallpaper").join("config.json");
        if !new_dir.join("config.json").exists() && old_cfg.exists() {
            let _ = fs::create_dir_all(&new_dir);
            let _ = fs::copy(&old_cfg, new_dir.join("config.json"));
        }
        new_dir
    })
    .clone()
}

/// Pasta onde midias baixadas (online / comunidade) ficam guardadas.
pub fn library_dir() -> PathBuf {
    let d = config_dir().join("library");
    let _ = fs::create_dir_all(&d);
    d
}

pub fn webview_data_dir(name: &str) -> PathBuf {
    let d = config_dir().join(name);
    let _ = fs::create_dir_all(&d);
    d
}

pub fn config_file_path() -> PathBuf {
    config_dir().join("config.json")
}

pub fn load_config() -> AppConfig {
    let path = config_file_path();
    if let Ok(raw) = fs::read_to_string(&path) {
        if let Ok(mut cfg) = serde_json::from_str::<AppConfig>(&raw) {
            // Ensure built-ins are always present
            for b in builtin_wallpapers() {
                if !cfg.items.iter().any(|x| x.id == b.id) {
                    cfg.items.push(b);
                }
            }
            return cfg;
        }
    }
    let cfg = AppConfig::default();
    save_config(&cfg);
    cfg
}

pub fn save_config(cfg: &AppConfig) {
    let dir = config_dir();
    let _ = fs::create_dir_all(&dir);
    if let Ok(json) = serde_json::to_string_pretty(cfg) {
        let tmp = config_file_path().with_extension("json.tmp");
        if fs::write(&tmp, json).is_ok() {
            let _ = fs::rename(&tmp, config_file_path());
        }
    }
}

pub fn detect_media_kind(path: &Path) -> Option<MediaKind> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())?;

    match ext.as_str() {
        "gif" => Some(MediaKind::AnimatedImage),
        "webp" => {
            // Check if WebP has animation chunks
            if let Ok(bytes) = fs::read(path) {
                if bytes.windows(4).any(|w| w == b"ANIM") {
                    return Some(MediaKind::AnimatedImage);
                }
            }
            Some(MediaKind::Image)
        }
        "png" | "jpg" | "jpeg" | "bmp" | "tga" | "tiff" | "tif" | "ico" | "qoi" | "pnm" | "ppm" | "pgm" | "pbm" | "hdr" | "dds" => Some(MediaKind::Image),
        "mp4" | "webm" | "mkv" | "mov" | "m4v" | "avi" | "wmv" | "ogv" => Some(MediaKind::Video),
        "html" | "htm" => Some(MediaKind::Html),
        _ => None,
    }
}

pub fn set_windows_autostart(enabled: bool) {
    let exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(_) => return,
    };
    let value = format!("\"{}\" --minimized", exe.display());
    let wide_val = crate::win32::to_wide(&value);

    unsafe {
        let mut hkey = windows::Win32::System::Registry::HKEY::default();
        let subkey = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey,
            Some(0),
            KEY_WRITE | KEY_READ,
            &mut hkey,
        )
        .is_ok()
        {
            if enabled {
                let bytes = std::slice::from_raw_parts(
                    wide_val.as_ptr() as *const u8,
                    wide_val.len() * 2,
                );
                let _ = RegSetValueExW(
                    hkey,
                    w!("Hysperwal"),
                    Some(0),
                    REG_SZ,
                    Some(bytes),
                );
            } else {
                let _ = RegDeleteValueW(hkey, w!("Hysperwal"));
            }
            let _ = RegCloseKey(hkey);
        }
    }
}

pub fn is_windows_autostart_enabled() -> bool {
    unsafe {
        let mut hkey = windows::Win32::System::Registry::HKEY::default();
        let subkey = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey, Some(0), KEY_READ, &mut hkey).is_ok() {
            let ok = windows::Win32::System::Registry::RegQueryValueExW(
                hkey,
                w!("Hysperwal"),
                None,
                None,
                None,
                None,
            )
            .is_ok();
            let _ = RegCloseKey(hkey);
            return ok;
        }
        false
    }
}

pub fn create_item_from_path(path: &Path) -> Option<WallpaperItem> {
    let kind = detect_media_kind(path)?;
    let title = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Wallpaper")
        .to_string();
    let meta = fs::metadata(path).ok();
    let size = meta.map(|m| m.len()).unwrap_or(0);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let id = format!(
        "user_{}_{:x}",
        now,
        path.to_string_lossy()
            .bytes()
            .fold(0u64, |acc, b| acc.wrapping_mul(131).wrapping_add(b as u64))
    );

    Some(WallpaperItem {
        id,
        title,
        kind,
        source: path.to_string_lossy().to_string(),
        builtin: false,
        added_at: now,
        file_size_bytes: size,
        origin: "local".into(),
        shared: false,
        favorite: false,
    })
}

pub fn clean_uninstall_self() {
    set_windows_autostart(false);
    let dir = config_dir();
    let _ = fs::remove_dir_all(dir);
    // Delete Uninstall registry key if present
    unsafe {
        let _ = windows::Win32::System::Registry::RegDeleteKeyW(
            HKEY_CURRENT_USER,
            PCWSTR(crate::win32::to_wide("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Hysperwal").as_ptr()),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_supported_media_formats() {
        assert_eq!(detect_media_kind(Path::new("wall.png")), Some(MediaKind::Image));
        assert_eq!(detect_media_kind(Path::new("wall.JPG")), Some(MediaKind::Image));
        assert_eq!(detect_media_kind(Path::new("loop.gif")), Some(MediaKind::AnimatedImage));
        assert_eq!(detect_media_kind(Path::new("clip.mp4")), Some(MediaKind::Video));
        assert_eq!(detect_media_kind(Path::new("clip.webm")), Some(MediaKind::Video));
        assert_eq!(detect_media_kind(Path::new("clip.mkv")), Some(MediaKind::Video));
        assert_eq!(detect_media_kind(Path::new("scene.html")), Some(MediaKind::Html));
        assert_eq!(detect_media_kind(Path::new("notes.txt")), None);
    }

    #[test]
    fn config_roundtrip_preserves_settings() {
        let cfg = AppConfig::default();
        let json = serde_json::to_string(&cfg).unwrap();
        let parsed: AppConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.performance.pause_on_window, PauseOnWindowMode::WindowCovering);
        assert_eq!(parsed.performance.cover_threshold_percent, 75);
        assert_eq!(parsed.items.len(), 3);
    }
}

// ------------------------------------------------------------------ DPAPI

/// Cifra um segredo com a conta do Windows do usuario (DPAPI). So esta conta, neste PC, decifra.
pub fn protect_secret(plain: &str) -> String {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CryptProtectData};
    if plain.is_empty() {
        return String::new();
    }
    unsafe {
        let input = CRYPT_INTEGER_BLOB { cbData: plain.len() as u32, pbData: plain.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB::default();
        if CryptProtectData(&input, windows::core::w!("Hysperwal"), None, None, None, 0, &mut out).is_err() {
            return String::new();
        }
        let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize);
        let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        let _ = LocalFree(Some(HLOCAL(out.pbData as *mut _)));
        format!("dpapi:{hex}")
    }
}

pub fn unprotect_secret(stored: &str) -> String {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CryptUnprotectData};
    let Some(hex) = stored.strip_prefix("dpapi:") else { return String::new() };
    let bytes: Vec<u8> = (0..hex.len() / 2)
        .filter_map(|i| u8::from_str_radix(hex.get(i * 2..i * 2 + 2)?, 16).ok())
        .collect();
    if bytes.is_empty() {
        return String::new();
    }
    unsafe {
        let input = CRYPT_INTEGER_BLOB { cbData: bytes.len() as u32, pbData: bytes.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB::default();
        if CryptUnprotectData(&input, None, None, None, None, 0, &mut out).is_err() {
            return String::new();
        }
        let plain = String::from_utf8_lossy(std::slice::from_raw_parts(out.pbData, out.cbData as usize)).to_string();
        let _ = LocalFree(Some(HLOCAL(out.pbData as *mut _)));
        plain
    }
}
