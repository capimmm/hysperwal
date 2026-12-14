use crate::config::{library_dir, MediaKind};
use crate::online::{self, Ctx, Emit, OnlineEntry};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const PROJECT_URL: &str = "https://qcuffenjcflbrweyinkq.supabase.co";
const PUBLISHABLE_KEY: &str = "sb_publishable_8GZ1M6aeDGx1Y1doUItRkw_kxd7rT6i";
const IMAGEKIT_PREFIX: &str = "https://ik.imagekit.io/hysperwal/";
const PAGE_SIZE: u32 = 30;
const MAX_RESPONSE_BYTES: u64 = 4 * 1024 * 1024;
const CACHE_TTL: Duration = Duration::from_secs(5 * 60);

type SearchCache = HashMap<String, (Instant, Vec<OnlineEntry>, bool)>;
static CACHE: OnceLock<Mutex<SearchCache>> = OnceLock::new();
static ACTIVE_DOWNLOADS: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();

#[derive(Debug, Clone)]
pub struct SearchParams {
    pub query: String,
    pub page: u32,
    pub category: String,
    pub resolution: String,
    pub ratio: String,
    pub request_id: u64,
}

#[derive(Debug, Deserialize)]
struct WallpaperRow {
    #[serde(default)]
    public_id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    category: Option<String>,
    #[serde(default)]
    format: Option<String>,
    #[serde(default)]
    width: Option<u32>,
    #[serde(default)]
    height: Option<u32>,
    #[serde(default)]
    image_url: String,
    #[serde(default)]
    file_size_bytes: Option<u64>,
    #[serde(default)]
    status: String,
}

fn api_agent() -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::Rustls)
        .build();
    let config = ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(Duration::from_secs(30)))
        .timeout_connect(Some(Duration::from_secs(10)))
        .user_agent("Hysperwal/1.2")
        .build();
    ureq::Agent::new_with_config(config)
}

fn get_json(url: &str) -> Result<String, String> {
    let mut response = api_agent()
        .get(url)
        .header("apikey", PUBLISHABLE_KEY)
        .header("Accept", "application/json")
        .call()
        .map_err(|error| format!("Supabase indisponível: {error}"))?;

    response
        .body_mut()
        .with_config()
        .limit(MAX_RESPONSE_BYTES)
        .lossy_utf8(true)
        .read_to_string()
        .map_err(|error| format!("Resposta inválida do Supabase: {error}"))
}

fn url_encode(value: &str) -> String {
    let mut encoded = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(byte as char);
            }
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

fn escape_like(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

fn resolution_bounds(resolution: &str) -> Result<(u32, u32), String> {
    match resolution {
        "" | "fhd" => Ok((1920, 1080)),
        "hd" => Ok((1280, 720)),
        "qhd" => Ok((2560, 1440)),
        "4k" => Ok((3840, 2160)),
        "8k" => Ok((7680, 4320)),
        _ => Err("Filtro de resolução inválido.".into()),
    }
}

fn canonical_category(category: &str) -> Result<Option<&'static str>, String> {
    if category.is_empty() {
        return Ok(None);
    }
    [
        "Anime",
        "Natureza",
        "Jogos",
        "Abstrato",
        "Minimalista",
        "Espaço",
        "Cidade",
        "Carros",
        "Outros",
    ]
    .into_iter()
    .find(|value| value.eq_ignore_ascii_case(category))
    .map(Some)
    .ok_or_else(|| "Filtro de categoria inválido.".into())
}

fn build_search_url(params: &SearchParams) -> Result<String, String> {
    let (min_width, min_height) = resolution_bounds(&params.resolution)?;
    if !matches!(
        params.ratio.as_str(),
        "" | "16x9" | "16x10" | "21x9" | "32x9"
    ) {
        return Err("Filtro de proporção inválido.".into());
    }

    let page = params.page.max(1);
    let offset = page.saturating_sub(1).saturating_mul(PAGE_SIZE);
    let mut url = format!(
        "{PROJECT_URL}/rest/v1/wallpapers?select=public_id,title,category,format,width,height,image_url,file_size_bytes,status&status=eq.approved&order=created_at.desc&limit={PAGE_SIZE}&offset={offset}&width=gte.{min_width}&height=gte.{min_height}"
    );

    if let Some(category) = canonical_category(params.category.trim())? {
        url.push_str("&category=eq.");
        url.push_str(&url_encode(category));
    }

    let query: String = params.query.trim().chars().take(100).collect();
    if !query.is_empty() {
        let pattern = format!("\"*{}*\"", escape_like(&query));
        let expression = format!("(title.ilike.{pattern},description.ilike.{pattern})");
        url.push_str("&or=");
        url.push_str(&url_encode(&expression));
    }

    Ok(url)
}

fn is_valid_public_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    bytes.len() == 11
        && &bytes[..3] == b"HW-"
        && bytes[3..]
            .iter()
            .all(|byte| byte.is_ascii_digit() || (b'A'..=b'F').contains(byte))
}

fn is_allowed_image_url(url: &str) -> bool {
    url.starts_with(IMAGEKIT_PREFIX)
        && !url
            .bytes()
            .any(|byte| matches!(byte, b'\r' | b'\n' | b' ' | b'\\'))
        && !url.contains('@')
}

fn thumbnail_url(url: &str) -> String {
    let separator = if url.contains('?') { '&' } else { '?' };
    format!("{url}{separator}tr=w-480,q-75")
}

fn format_extension(format: Option<&str>) -> Result<&'static str, String> {
    match format.unwrap_or_default().to_ascii_lowercase().as_str() {
        "jpg" => Ok("jpg"),
        "jpeg" => Ok("jpeg"),
        "png" => Ok("png"),
        "webp" => Ok("webp"),
        _ => Err("Formato de imagem não suportado.".into()),
    }
}

fn matches_ratio(width: Option<u32>, height: Option<u32>, ratio: &str) -> bool {
    let target = match ratio {
        "" => return true,
        "16x9" => 16.0 / 9.0,
        "16x10" => 16.0 / 10.0,
        "21x9" => 21.0 / 9.0,
        "32x9" => 32.0 / 9.0,
        _ => return false,
    };
    match (width, height) {
        (Some(width), Some(height)) if height > 0 => {
            let actual = width as f64 / height as f64;
            (actual - target).abs() <= target * 0.04
        }
        _ => false,
    }
}

fn to_online_entry(row: WallpaperRow) -> Result<OnlineEntry, String> {
    let id = row.public_id.trim().to_ascii_uppercase();
    if !is_valid_public_id(&id) {
        return Err("Um wallpaper retornado tem um ID público inválido.".into());
    }
    if !is_allowed_image_url(&row.image_url) {
        return Err(format!(
            "O wallpaper {id} tem um endereço de imagem inválido."
        ));
    }

    let category = row.category.unwrap_or_else(|| "Outros".into());
    let resolution = match (row.width, row.height) {
        (Some(width), Some(height)) => format!("{width}×{height}"),
        _ => "Resolução desconhecida".into(),
    };
    let format = row.format.unwrap_or_else(|| "jpg".into());
    let size = row
        .file_size_bytes
        .map(|bytes| format!(" • {:.1} MB", bytes as f64 / (1024.0 * 1024.0)))
        .unwrap_or_default();
    let title = if row.title.trim().is_empty() {
        "Wallpaper da comunidade".into()
    } else {
        row.title
    };

    Ok(OnlineEntry {
        id: id.clone(),
        title,
        thumb: thumbnail_url(&row.image_url),
        kind: "image".into(),
        download_url: row.image_url,
        page_url: format!("https://www.hysperwal.com/biblioteca/#/w/{id}"),
        preview_url: String::new(),
        info: format!(
            "{category} • {resolution} • {} • {id}{size}",
            format.to_uppercase()
        ),
    })
}

fn search(params: &SearchParams) -> Result<(Vec<OnlineEntry>, bool), String> {
    let url = build_search_url(params)?;
    let cache_key = format!("{url}&ratio={}", params.ratio);
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some((created, entries, has_more)) = cache.lock().unwrap().get(&cache_key) {
        if created.elapsed() < CACHE_TTL {
            return Ok((entries.clone(), *has_more));
        }
    }

    let body = get_json(&url)?;
    let rows: Vec<WallpaperRow> = serde_json::from_str(&body)
        .map_err(|error| format!("Resposta inválida do Supabase: {error}"))?;
    let has_more = rows.len() == PAGE_SIZE as usize;
    let mut entries = Vec::with_capacity(rows.len());
    for row in rows {
        if row.status != "approved" || !matches_ratio(row.width, row.height, &params.ratio) {
            continue;
        }
        entries.push(to_online_entry(row)?);
    }

    {
        let mut cache = cache.lock().unwrap();
        if cache.len() > 60 {
            cache.retain(|_, (created, _, _)| created.elapsed() < CACHE_TTL);
        }
        cache.insert(cache_key, (Instant::now(), entries.clone(), has_more));
    }

    Ok((entries, has_more))
}

fn emit_search(ctx: &Ctx, params: &SearchParams, result: Result<(Vec<OnlineEntry>, bool), String>) {
    let payload = match result {
        Ok((items, has_more)) => serde_json::json!({
            "provider": "hysperwal",
            "query": params.query.trim(),
            "page": params.page.max(1),
            "request_id": params.request_id,
            "ok": true,
            "has_more": has_more,
            "items": items
        }),
        Err(error) => serde_json::json!({
            "provider": "hysperwal",
            "query": params.query.trim(),
            "page": params.page.max(1),
            "request_id": params.request_id,
            "ok": false,
            "has_more": false,
            "error": error,
            "items": []
        }),
    };
    let json = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".into());
    (ctx.emit)(Emit::Js(format!(
        "window.__HYSPERWAL_ONLINE_RESULTS&&window.__HYSPERWAL_ONLINE_RESULTS({json});"
    )));
}

pub fn spawn_search(ctx: Ctx, params: SearchParams) {
    let error_ctx = ctx.clone();
    let error_params = params.clone();
    if let Err(error) = std::thread::Builder::new()
        .name("hysperwal-supabase-search".into())
        .spawn(move || {
            let result = search(&params);
            emit_search(&ctx, &params, result);
        })
    {
        emit_search(
            &error_ctx,
            &error_params,
            Err(format!("Não foi possível iniciar a busca: {error}")),
        );
    }
}

fn fetch_approved_wallpaper(id: &str) -> Result<WallpaperRow, String> {
    let url = format!(
        "{PROJECT_URL}/rest/v1/wallpapers?select=public_id,title,image_url,format,file_size_bytes,status&status=eq.approved&public_id=eq.{}&limit=1",
        url_encode(id)
    );
    let body = get_json(&url)?;
    let mut rows: Vec<WallpaperRow> = serde_json::from_str(&body)
        .map_err(|error| format!("Resposta inválida do Supabase: {error}"))?;
    let row = rows
        .pop()
        .ok_or_else(|| "Este wallpaper não está mais disponível para download.".to_string())?;
    if row.status != "approved" {
        return Err("Somente wallpapers aprovados podem ser baixados.".into());
    }
    if !is_allowed_image_url(&row.image_url) {
        return Err("O endereço da imagem não pertence ao ImageKit oficial.".into());
    }
    Ok(row)
}

fn download(ctx: &Ctx, id: &str) -> Result<(), String> {
    let row = fetch_approved_wallpaper(id)?;
    let extension = format_extension(row.format.as_deref())?;
    let safe_id = id.to_ascii_uppercase();
    let local_id = format!("hysperwal_{safe_id}");
    let destination = library_dir().join(format!("{local_id}.{extension}"));

    if !destination.exists() {
        online::download_to_pub(ctx, id, &row.image_url, &destination)?;
    }
    online::add_item(
        ctx,
        &local_id,
        &row.title,
        MediaKind::Image,
        &destination,
        "hysperwal",
    );
    Ok(())
}

fn emit_download_done(ctx: &Ctx, id: &str, result: Result<(), String>) {
    let id_json = serde_json::to_string(id).unwrap_or_else(|_| "\"\"".into());
    let (ok, error) = match result {
        Ok(()) => (true, String::new()),
        Err(error) => (false, error),
    };
    let error_json =
        serde_json::to_string(&error).unwrap_or_else(|_| "\"Falha no download\"".into());
    (ctx.emit)(Emit::Js(format!(
        "window.__HYSPERWAL_DL_DONE&&window.__HYSPERWAL_DL_DONE({id_json},{ok},{error_json});"
    )));
    if ok {
        (ctx.emit)(Emit::State);
    }
}

pub fn spawn_download(ctx: Ctx, id: String) {
    let id = id.trim().to_ascii_uppercase();
    if !is_valid_public_id(&id) {
        emit_download_done(&ctx, &id, Err("ID público inválido.".into()));
        return;
    }

    let active = ACTIVE_DOWNLOADS.get_or_init(|| Mutex::new(HashSet::new()));
    if !active.lock().unwrap().insert(id.clone()) {
        emit_download_done(
            &ctx,
            &id,
            Err("Este wallpaper já está sendo baixado.".into()),
        );
        return;
    }

    let worker_ctx = ctx.clone();
    let error_ctx = ctx.clone();
    let worker_id = id.clone();
    let error_id = id.clone();
    if let Err(error) = std::thread::Builder::new()
        .name("hysperwal-supabase-download".into())
        .spawn(move || {
            let result = download(&worker_ctx, &worker_id);
            ACTIVE_DOWNLOADS
                .get()
                .expect("download set initialized")
                .lock()
                .unwrap()
                .remove(&worker_id);
            emit_download_done(&worker_ctx, &worker_id, result);
        })
    {
        active.lock().unwrap().remove(&id);
        emit_download_done(
            &error_ctx,
            &error_id,
            Err(format!("Não foi possível iniciar o download: {error}")),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params() -> SearchParams {
        SearchParams {
            query: "luz azul".into(),
            page: 2,
            category: "Natureza".into(),
            resolution: "qhd".into(),
            ratio: "16x9".into(),
            request_id: 1,
        }
    }

    #[test]
    fn search_url_restricts_results_and_applies_filters() {
        let url = build_search_url(&params()).unwrap();
        assert!(url.contains("status=eq.approved"));
        assert!(url.contains("order=created_at.desc"));
        assert!(url.contains("category=eq.Natureza"));
        assert!(url.contains("width=gte.2560"));
        assert!(url.contains("height=gte.1440"));
        assert!(url.contains("offset=30"));
        assert!(url.contains("&or=%28"));
    }

    #[test]
    fn search_rejects_invalid_filters() {
        let mut request = params();
        request.category = "all)".into();
        assert!(build_search_url(&request).is_err());
        request.category.clear();
        request.resolution = "16k".into();
        assert!(build_search_url(&request).is_err());
    }

    #[test]
    fn only_imagekit_urls_and_public_ids_are_accepted() {
        assert!(is_valid_public_id("HW-A82F91D2"));
        assert!(!is_valid_public_id("HW-../../.."));
        assert!(is_allowed_image_url(
            "https://ik.imagekit.io/hysperwal/wallpapers/test.png"
        ));
        assert!(!is_allowed_image_url("https://example.com/image.png"));
    }

    #[test]
    fn imagekit_thumbnails_preserve_existing_query_parameters() {
        assert_eq!(
            thumbnail_url("https://ik.imagekit.io/hysperwal/test.png"),
            "https://ik.imagekit.io/hysperwal/test.png?tr=w-480,q-75"
        );
        assert_eq!(
            thumbnail_url("https://ik.imagekit.io/hysperwal/test.png?x=1"),
            "https://ik.imagekit.io/hysperwal/test.png?x=1&tr=w-480,q-75"
        );
    }

    #[test]
    #[ignore = "requires network access to Supabase"]
    fn supabase_rest_tls_smoke_test() {
        let url = format!("{PROJECT_URL}/rest/v1/wallpapers?select=public_id&limit=1");
        let response = get_json(&url).expect("Supabase REST request should succeed over TLS");
        let _: Vec<serde_json::Value> =
            serde_json::from_str(&response).expect("Supabase should return a JSON array");
    }
}
