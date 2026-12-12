//! Bibliotecas: Wallhaven (imagens, API oficial) e importacao local dos wallpapers do
//! Wallpaper Engine que o usuario ja baixou pela Steam Workshop.

use crate::config::{AppConfig, MediaKind, WallpaperItem, library_dir, save_config};
use crate::engine::stream_server::StreamState;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Mensagens que as threads de trabalho mandam para a thread principal.
pub enum Emit {
    /// JavaScript a executar na interface.
    Js(String),
    /// A biblioteca mudou: reenviar o estado completo.
    State,
}

pub type Emitter = Arc<dyn Fn(Emit) + Send + Sync>;

#[derive(Clone)]
pub struct Ctx {
    pub config: Arc<Mutex<AppConfig>>,
    pub stream: StreamState,
    pub emit: Emitter,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OnlineEntry {
    pub id: String,
    pub title: String,
    pub thumb: String,
    /// "image" | "video"
    pub kind: String,
    pub download_url: String,
    pub page_url: String,
    #[serde(default)]
    pub preview_url: String,
    pub info: String,
}

const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) Hysperwal/1.2";
const MAX_DOWNLOAD_BYTES: u64 = 2 * 1024 * 1024 * 1024;

fn agent() -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .build();
    let cfg = ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(Duration::from_secs(20 * 60)))
        .timeout_connect(Some(Duration::from_secs(12)))
        .user_agent(UA)
        .build();
    ureq::Agent::new_with_config(cfg)
}

fn http_text(url: &str, headers: &[(&str, &str)]) -> Result<String, String> {
    let ag = agent();
    let mut req = ag.get(url);
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    let mut resp = req.call().map_err(|e| format!("Falha de rede: {e}"))?;
    resp.body_mut()
        .with_config()
        .limit(8 * 1024 * 1024)
        .lossy_utf8(true)
        .read_to_string()
        .map_err(|e| format!("Resposta invalida: {e}"))
}

fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

fn safe_name(s: &str) -> String {
    let n: String = s
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    n.chars().take(60).collect()
}

// ---------------------------------------------------------------- busca
//
// Camada por provedor: hoje so o Wallhaven (API oficial v1, GET /search). Pexels e Unsplash
// foram removidos de proposito: os termos das duas APIs proibem apps de wallpaper.

#[derive(Debug, Clone, Default)]
pub struct SearchParams {
    pub query: String,
    pub page: u32,
    /// "popular" | "recent" | "relevance"
    pub sort: String,
    /// "" | "hd" | "fhd" | "qhd" | "4k" | "8k"
    pub res: String,
    /// "" | "16x9" | "16x10" | "21x9" | "32x9"
    pub ratio: String,
    /// "" | anime | gaming | nature | cars | abstract | minimalist | space | architecture
    pub category: String,
}

type CacheMap = std::collections::HashMap<String, (Instant, Vec<OnlineEntry>)>;
static CACHE: std::sync::OnceLock<Mutex<CacheMap>> = std::sync::OnceLock::new();
static NEXT_SLOT: std::sync::OnceLock<Mutex<Instant>> = std::sync::OnceLock::new();
const CACHE_TTL: Duration = Duration::from_secs(10 * 60);

/// Limite do Wallhaven: 45 req/min. Espaca as chamadas em ~1,4 s.
fn rate_limit_wait() {
    let slot = NEXT_SLOT.get_or_init(|| Mutex::new(Instant::now()));
    let wait = {
        let mut next = slot.lock().unwrap();
        let now = Instant::now();
        let at = if *next > now { *next } else { now };
        *next = at + Duration::from_millis(1400);
        at.saturating_duration_since(now)
    };
    if !wait.is_zero() {
        std::thread::sleep(wait);
    }
}

pub fn search(provider: &str, p: &SearchParams, api_key: &str) -> Result<Vec<OnlineEntry>, String> {
    match provider {
        "wallhaven" => search_wallhaven(p, api_key),
        _ => Err("Fonte desconhecida".into()),
    }
}

fn search_wallhaven(p: &SearchParams, api_key: &str) -> Result<Vec<OnlineEntry>, String> {
    let page = p.page.max(1);
    let atleast = match p.res.as_str() {
        "hd" => "1280x720",
        "qhd" => "2560x1440",
        "4k" => "3840x2160",
        "8k" => "7680x4320",
        _ => "1920x1080",
    };
    let ratio = match p.ratio.as_str() {
        r @ ("16x9" | "16x10" | "21x9" | "32x9") => format!("&ratios={r}"),
        _ => String::new(),
    };
    let (cat_flags, keyword) = match p.category.as_str() {
        "anime" => ("010", ""),
        "gaming" => ("111", "game"),
        "nature" => ("111", "nature"),
        "cars" => ("111", "car"),
        "abstract" => ("111", "abstract"),
        "minimalist" => ("111", "minimalist"),
        "space" => ("111", "space"),
        "architecture" => ("111", "architecture"),
        _ => ("111", ""),
    };
    let q = format!("{} {}", p.query.trim(), keyword).trim().to_string();
    let sorting = match p.sort.as_str() {
        "recent" => "date_added",
        "relevance" if !q.is_empty() => "relevance",
        _ => "toplist&topRange=1M",
    };
    // purity=100: somente SFW, sempre.
    let url = format!(
        "https://wallhaven.cc/api/v1/search?q={}&categories={}&purity=100&sorting={}&atleast={}{}&page={}",
        url_encode(&q),
        cat_flags,
        sorting,
        atleast,
        ratio,
        page
    );
    let ckey = url.clone();
    let cache = CACHE.get_or_init(|| Mutex::new(CacheMap::new()));
    if let Some((t, v)) = cache.lock().unwrap().get(&ckey) {
        if t.elapsed() < CACHE_TTL {
            return Ok(v.clone());
        }
    }
    rate_limit_wait();
    let mut headers: Vec<(&str, &str)> = Vec::new();
    if !api_key.is_empty() {
        headers.push(("X-API-Key", api_key));
    }
    let body = http_text(&url, &headers).map_err(|e| {
        if e.contains("429") {
            "Limite do Wallhaven atingido (45 buscas/min). Aguarde um pouco.".to_string()
        } else if e.contains("401") {
            "Chave do Wallhaven invalida.".to_string()
        } else {
            format!("Wallhaven indisponivel agora. ({e})")
        }
    })?;
    let v: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for d in v["data"].as_array().cloned().unwrap_or_default() {
        let id = d["id"].as_str().unwrap_or_default().to_string();
        let path = d["path"].as_str().unwrap_or_default().to_string();
        if id.is_empty() || path.is_empty() {
            continue;
        }
        let mb = d["file_size"].as_u64().unwrap_or(0) as f64 / (1024.0 * 1024.0);
        out.push(OnlineEntry {
            title: format!("Wallhaven {}", id),
            thumb: d["thumbs"]["large"].as_str().unwrap_or_default().to_string(),
            kind: "image".into(),
            download_url: path.clone(),
            preview_url: path,
            page_url: d["url"].as_str().unwrap_or_default().to_string(),
            info: format!("{} • {:.1} MB", d["resolution"].as_str().unwrap_or("?"), mb),
            id,
        });
    }
    {
        let mut c = cache.lock().unwrap();
        if c.len() > 60 {
            c.retain(|_, (t, _)| t.elapsed() < CACHE_TTL);
        }
        c.insert(ckey, (Instant::now(), out.clone()));
    }
    Ok(out)
}

// ------------------------------------------------------------- download

fn emit_js(ctx: &Ctx, js: String) {
    (ctx.emit)(Emit::Js(js));
}

pub fn add_item(ctx: &Ctx, id: &str, title: &str, kind: MediaKind, path: &Path, origin: &str) {
    let size = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let source = path.to_string_lossy().to_string();
    {
        let mut c = ctx.config.lock().unwrap();
        if c.items.iter().any(|i| i.source == source) {
            return;
        }
        c.items.push(WallpaperItem {
            id: id.to_string(),
            title: title.to_string(),
            kind,
            source: source.clone(),
            builtin: false,
            added_at: now,
            file_size_bytes: size,
            origin: origin.to_string(),
            shared: false,
            favorite: false,
        });
        save_config(&c);
    }
    if let Ok(mut m) = ctx.stream.files.lock() {
        m.insert(id.to_string(), PathBuf::from(source));
    }
}

fn download_to(ctx: &Ctx, entry_id: &str, url: &str, dest: &Path) -> Result<(), String> {
    let ag = agent();
    let mut resp = ag.get(url).call().map_err(|e| format!("Falha de rede: {e}"))?;
    let total = resp.body().content_length().unwrap_or(0);
    if total > MAX_DOWNLOAD_BYTES {
        return Err("Arquivo grande demais.".into());
    }
    let tmp = dest.with_extension("part");
    let mut file = fs::File::create(&tmp).map_err(|e| e.to_string())?;
    let mut reader = resp.body_mut().with_config().limit(MAX_DOWNLOAD_BYTES).reader();
    let mut buf = vec![0u8; 128 * 1024];
    let mut done: u64 = 0;
    let mut last = Instant::now();
    loop {
        let n = reader.read(&mut buf).map_err(|e| format!("Download interrompido: {e}"))?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        done += n as u64;
        if last.elapsed() >= Duration::from_millis(250) {
            last = Instant::now();
            let pct = if total > 0 { (done * 100 / total) as u32 } else { 0 };
            emit_js(
                ctx,
                format!(
                    "window.__HYSPERWAL_DL_PROGRESS&&window.__HYSPERWAL_DL_PROGRESS({},{});",
                    serde_json::to_string(entry_id).unwrap_or_default(),
                    pct
                ),
            );
        }
    }
    drop(file);
    if done == 0 {
        let _ = fs::remove_file(&tmp);
        return Err("Arquivo vazio.".into());
    }
    fs::rename(&tmp, dest).map_err(|e| e.to_string())
}

fn ext_from_url(url: &str, default: &str) -> String {
    let clean = url.split('?').next().unwrap_or(url);
    match clean.rsplit('.').next().map(|e| e.to_ascii_lowercase()) {
        Some(e) if ["jpg", "jpeg", "png", "webp", "mp4", "webm", "gif"].contains(&e.as_str()) => e,
        _ => default.to_string(),
    }
}

pub fn spawn_download(ctx: Ctx, provider: String, entry: OnlineEntry) {
    std::thread::Builder::new()
        .name("hysperwal-download".into())
        .spawn(move || {
            let result = (|| -> Result<(), String> {
                let url = entry.download_url.clone();
                if !url.starts_with("http") {
                    return Err("Link de download invalido.".into());
                }
                let is_video = entry.kind == "video";
                let ext = ext_from_url(&url, if is_video { "mp4" } else { "jpg" });
                let dest = library_dir().join(format!("{}_{}.{}", provider, safe_name(&entry.id), ext));
                if !dest.exists() {
                    download_to(&ctx, &entry.id, &url, &dest)?;
                }
                let kind = if is_video { MediaKind::Video } else if ext == "gif" { MediaKind::AnimatedImage } else { MediaKind::Image };
                add_item(&ctx, &format!("{}_{}", provider, safe_name(&entry.id)), &entry.title, kind, &dest, &provider);
                Ok(())
            })();
            let id_js = serde_json::to_string(&entry.id).unwrap_or_default();
            match result {
                Ok(()) => {
                    emit_js(&ctx, format!("window.__HYSPERWAL_DL_DONE&&window.__HYSPERWAL_DL_DONE({id_js},true,\"\");"));
                    (ctx.emit)(Emit::State);
                }
                Err(e) => {
                    let msg = serde_json::to_string(&e).unwrap_or_default();
                    emit_js(&ctx, format!("window.__HYSPERWAL_DL_DONE&&window.__HYSPERWAL_DL_DONE({id_js},false,{msg});"));
                }
            }
        })
        .ok();
}

pub fn spawn_search(ctx: Ctx, provider: String, params: SearchParams, api_key: String) {
    std::thread::Builder::new()
        .name("hysperwal-search".into())
        .spawn(move || {
            let (q, pg) = (params.query.clone(), params.page.max(1));
            let payload = match search(&provider, &params, &api_key) {
                Ok(items) => serde_json::json!({ "provider": provider, "query": q, "page": pg, "ok": true, "items": items }),
                Err(e) => serde_json::json!({ "provider": provider, "query": q, "page": pg, "ok": false, "error": e, "items": [] }),
            };
            emit_js(&ctx, format!("window.__HYSPERWAL_ONLINE_RESULTS&&window.__HYSPERWAL_ONLINE_RESULTS({});", payload));
        })
        .ok();
}

// ----------------------------------------------------------------- steam

#[derive(Debug, Clone, Serialize)]
pub struct SteamEntry {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub supported: bool,
    pub file: String,
    pub preview_key: String,
}

fn steam_path() -> Option<PathBuf> {
    use windows::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, KEY_READ, RegCloseKey, RegOpenKeyExW, RegQueryValueExW};
    use windows::core::w;
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, w!("Software\\Valve\\Steam"), Some(0), KEY_READ, &mut hkey).is_err() {
            return None;
        }
        let mut buf = vec![0u16; 1024];
        let mut size = (buf.len() * 2) as u32;
        let ok = RegQueryValueExW(hkey, w!("SteamPath"), None, None, Some(buf.as_mut_ptr() as *mut u8), Some(&mut size)).is_ok();
        let _ = RegCloseKey(hkey);
        if !ok {
            return None;
        }
        let len = (size as usize / 2).min(buf.len());
        let s = String::from_utf16_lossy(&buf[..len]);
        let s = s.trim_end_matches('\0').replace('/', "\\");
        if s.is_empty() { None } else { Some(PathBuf::from(s)) }
    }
}

fn steam_libraries() -> Vec<PathBuf> {
    let mut libs = Vec::new();
    let Some(root) = steam_path() else { return libs };
    libs.push(root.clone());
    if let Ok(txt) = fs::read_to_string(root.join("steamapps").join("libraryfolders.vdf")) {
        for line in txt.lines() {
            let l = line.trim();
            if l.starts_with("\"path\"") {
                let parts: Vec<&str> = l.split('"').collect();
                if parts.len() >= 4 {
                    let p = PathBuf::from(parts[3].replace("\\\\", "\\"));
                    if !libs.contains(&p) {
                        libs.push(p);
                    }
                }
            }
        }
    }
    libs
}

/// Wallpaper Engine = app 431960 na Steam.
pub fn steam_scan(ctx: &Ctx) -> Vec<SteamEntry> {
    let mut out = Vec::new();
    for lib in steam_libraries() {
        let dir = lib.join("steamapps").join("workshop").join("content").join("431960");
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let folder = e.path();
            let Ok(raw) = fs::read_to_string(folder.join("project.json")) else { continue };
            let raw = raw.trim_start_matches('\u{feff}');
            let Ok(v) = serde_json::from_str::<serde_json::Value>(raw) else { continue };
            let wid = folder.file_name().and_then(|s| s.to_str()).unwrap_or("").to_string();
            let kind = v["type"].as_str().unwrap_or("").to_ascii_lowercase();
            let file = v["file"].as_str().unwrap_or("").to_string();
            let supported = (kind == "video" || kind == "web") && folder.join(&file).is_file();
            let preview_key = format!("steamprev_{wid}");
            if let Some(pv) = v["preview"].as_str() {
                let pp = folder.join(pv);
                if pp.is_file() {
                    if let Ok(mut m) = ctx.stream.files.lock() {
                        m.insert(preview_key.clone(), pp);
                    }
                }
            }
            out.push(SteamEntry {
                id: wid,
                title: v["title"].as_str().unwrap_or("Sem titulo").to_string(),
                kind,
                supported,
                file: folder.join(&file).to_string_lossy().to_string(),
                preview_key,
            });
        }
    }
    out
}

pub fn steam_import(ctx: &Ctx, ids: &[String]) -> usize {
    let mut added = 0;
    for ent in steam_scan(ctx) {
        if !ids.contains(&ent.id) || !ent.supported {
            continue;
        }
        let kind = if ent.kind == "web" { MediaKind::Html } else { MediaKind::Video };
        let before = ctx.config.lock().unwrap().items.len();
        add_item(ctx, &format!("steam_{}", ent.id), &ent.title, kind, Path::new(&ent.file), "steam");
        if ctx.config.lock().unwrap().items.len() > before {
            added += 1;
        }
    }
    added
}

/// Versao publica usada pela comunidade (mesmo download, com progresso).
pub fn download_to_pub(ctx: &Ctx, entry_id: &str, url: &str, dest: &Path) -> Result<(), String> {
    download_to(ctx, entry_id, url, dest)
}
