//! Fontes de wallpapers por API definidas pelo usuario. Antes de salvar, o app faz uma
//! requisicao de teste e so aceita a fonte se a resposta for JSON com itens que tenham
//! um link https de imagem/video. Nada e presumido: a fonte precisa devolver os dados.

use crate::config::{protect_secret, save_config, unprotect_secret, AppConfig, SourceCfg};
use crate::online::{self, Ctx, Emit, OnlineEntry};
use serde_json::Value;
use std::sync::{Arc, Mutex};

const MAX_ITEMS: usize = 60;
const MEDIA_EXT: [&str; 7] = ["jpg", "jpeg", "png", "webp", "gif", "mp4", "webm"];

/// Aceita so https e recusa enderecos locais/privados (evita o app ser usado para varrer a rede).
pub fn validate_url(url: &str) -> Result<(), String> {
    let rest = url.strip_prefix("https://").ok_or("O endereco precisa comecar com https://")?;
    if url.len() > 600 || url.bytes().any(|b| b <= 0x20 || b == b'\\') {
        return Err("Endereco invalido.".into());
    }
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.rsplit('@').next().unwrap_or(host);
    let host = host.split(':').next().unwrap_or("").to_ascii_lowercase();
    if host.is_empty() || !host.contains('.') {
        return Err("Endereco invalido.".into());
    }
    let private = host == "localhost"
        || host.ends_with(".local")
        || host.ends_with(".internal")
        || host.starts_with("127.")
        || host.starts_with("10.")
        || host.starts_with("192.168.")
        || host.starts_with("169.254.")
        || host.starts_with("0.")
        || (host.starts_with("172.")
            && host.split('.').nth(1).and_then(|n| n.parse::<u8>().ok()).map_or(false, |n| (16..=31).contains(&n)))
        || host.starts_with('[');
    if private {
        return Err("Enderecos locais ou de rede privada nao sao permitidos.".into());
    }
    Ok(())
}

fn valid_header(name: &str, value: &str) -> bool {
    let ok_name = name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    ok_name && !value.bytes().any(|b| b == b'\r' || b == b'\n') && name.len() <= 40 && value.len() <= 300
}

fn build_url(template: &str, query: &str, page: u32) -> String {
    let q = online::url_encode(query.trim());
    template.replace("{query}", &q).replace("{page}", &page.max(1).to_string())
}

fn dig<'a>(v: &'a Value, path: &str) -> &'a Value {
    let mut cur = v;
    for seg in path.split('.') {
        cur = &cur[seg];
    }
    cur
}

fn pick_url(v: &Value, paths: &[&str]) -> Option<String> {
    for p in paths {
        if let Some(s) = dig(v, p).as_str() {
            if s.starts_with("https://") && validate_url(s).is_ok() {
                return Some(s.to_string());
            }
        }
    }
    None
}

fn media_ext(url: &str) -> Option<&'static str> {
    let clean = url.split(['?', '#']).next().unwrap_or(url);
    let ext = clean.rsplit('.').next()?.to_ascii_lowercase();
    MEDIA_EXT.iter().find(|e| **e == ext).copied()
}

fn find_array(v: &Value) -> Option<&Vec<Value>> {
    if let Some(a) = v.as_array() {
        return Some(a);
    }
    let obj = v.as_object()?;
    for k in ["data", "items", "results", "wallpapers", "photos", "hits", "list"] {
        if let Some(a) = obj.get(k).and_then(|x| x.as_array()) {
            return Some(a);
        }
        // { "data": { "items": [...] } }
        if let Some(inner) = obj.get(k).and_then(|x| x.as_object()) {
            if let Some(a) = inner.values().find_map(|x| x.as_array()) {
                return Some(a);
            }
        }
    }
    obj.values().find_map(|x| x.as_array())
}

fn extract(v: &Value, source_name: &str) -> Vec<OnlineEntry> {
    let Some(arr) = find_array(v) else { return Vec::new() };
    let mut out = Vec::new();
    for (i, it) in arr.iter().enumerate().take(MAX_ITEMS) {
        let full = pick_url(
            it,
            &[
                "image_url", "imageUrl", "original", "full", "download_url", "video_url", "path", "file",
                "src.original", "urls.full", "urls.raw", "url", "src", "image",
            ],
        );
        let Some(full) = full else { continue };
        let Some(ext) = media_ext(&full) else { continue }; // sem extensao conhecida: nao baixa
        let thumb = pick_url(
            it,
            &["thumb_url", "thumbnail_url", "thumbnail", "thumb", "preview_url", "preview", "thumbs.large", "urls.small", "src.medium", "src.large"],
        )
        .filter(|t| media_ext(t).map_or(true, |e| e != "mp4" && e != "webm"))
        .unwrap_or_else(|| if matches!(ext, "mp4" | "webm") { String::new() } else { full.clone() });
        let id = ["id", "public_id", "uuid", "slug"]
            .iter()
            .find_map(|k| match &it[*k] {
                Value::String(s) if !s.is_empty() => Some(s.clone()),
                Value::Number(n) => Some(n.to_string()),
                _ => None,
            })
            .unwrap_or_else(|| format!("i{i}_{}", full.len()));
        let title = ["title", "name", "alt", "alt_description", "description"]
            .iter()
            .find_map(|k| it[*k].as_str().filter(|s| !s.trim().is_empty()).map(|s| s.chars().take(80).collect::<String>()))
            .unwrap_or_else(|| source_name.to_string());
        let (w, h) = (
            it["width"].as_u64().or_else(|| it["w"].as_u64()),
            it["height"].as_u64().or_else(|| it["h"].as_u64()),
        );
        let info = match (w, h) {
            (Some(w), Some(h)) => format!("{w}×{h} • {source_name}"),
            _ => source_name.to_string(),
        };
        out.push(OnlineEntry {
            id,
            title,
            thumb,
            kind: if matches!(ext, "mp4" | "webm") { "video".into() } else { "image".into() },
            download_url: full.clone(),
            preview_url: String::new(),
            page_url: String::new(),
            info,
        });
    }
    out
}

fn fetch(url: &str, header: Option<(&str, &str)>) -> Result<Value, String> {
    validate_url(url)?;
    let mut headers: Vec<(&str, &str)> = vec![("Accept", "application/json")];
    if let Some((n, v)) = header {
        headers.push((n, v));
    }
    let body = online::http_text(url, &headers).map_err(|e| {
        if e.contains("401") || e.contains("403") {
            "A fonte recusou o acesso (401/403). Confira a chave/cabecalho.".to_string()
        } else if e.contains("404") {
            "Endereco nao encontrado (404).".to_string()
        } else if e.contains("429") {
            "A fonte limitou as requisicoes (429). Tente de novo mais tarde.".to_string()
        } else {
            e
        }
    })?;
    serde_json::from_str::<Value>(&body).map_err(|_| "A resposta nao e JSON valido.".to_string())
}

/// Teste completo: rede -> JSON -> lista -> itens com link de midia. Devolve a quantidade e um exemplo.
pub fn test_source(url: &str, hname: &str, hvalue: &str) -> Result<(usize, String), String> {
    if !hname.is_empty() && !valid_header(hname, hvalue) {
        return Err("Cabecalho invalido.".into());
    }
    let header = if hname.is_empty() { None } else { Some((hname, hvalue)) };
    let v = fetch(&build_url(url, "", 1), header)?;
    if find_array(&v).is_none() {
        return Err("O JSON nao tem uma lista de itens (esperado: lista ou {data|items|results: [...]}).".into());
    }
    let items = extract(&v, "teste");
    if items.is_empty() {
        return Err("Nenhum item tem link https de imagem/video (.jpg .png .webp .gif .mp4 .webm). Campos aceitos: image_url, url, original, full, src.original, urls.full.".into());
    }
    Ok((items.len(), items[0].title.clone()))
}

fn js(ctx: &Ctx, name: &str, payload: serde_json::Value) {
    (ctx.emit)(Emit::Js(format!("window.{name}&&window.{name}({payload});")));
}

pub fn spawn_test(ctx: Ctx, url: String, hname: String, hvalue: String) {
    std::thread::Builder::new()
        .name("hysperwal-source-test".into())
        .spawn(move || {
            let p = match test_source(url.trim(), hname.trim(), &hvalue) {
                Ok((n, sample)) => serde_json::json!({ "ok": true, "count": n, "sample": sample }),
                Err(e) => serde_json::json!({ "ok": false, "error": e }),
            };
            js(&ctx, "__HYSPERWAL_SOURCE_TEST", p);
        })
        .ok();
}

/// Testa e so entao salva. A chave/valor do cabecalho e guardada cifrada (DPAPI).
pub fn spawn_add(ctx: Ctx, name: String, url: String, hname: String, hvalue: String) {
    std::thread::Builder::new()
        .name("hysperwal-source-add".into())
        .spawn(move || {
            let name: String = name.trim().chars().take(30).collect();
            let url = url.trim().to_string();
            let hname = hname.trim().to_string();
            let result = if name.is_empty() {
                Err("De um nome para a fonte.".to_string())
            } else {
                test_source(&url, &hname, &hvalue)
            };
            let p = match result {
                Ok((n, _)) => {
                    let id = format!("{:x}", {
                        let mut h: u64 = 1469598103934665603;
                        for b in url.bytes().chain(name.bytes()) {
                            h = (h ^ b as u64).wrapping_mul(1099511628211);
                        }
                        h & 0xffff_ffff
                    });
                    {
                        let mut c = ctx.config.lock().unwrap();
                        c.system.sources.retain(|s| s.id != id);
                        c.system.sources.push(SourceCfg {
                            id,
                            name: name.clone(),
                            url,
                            header_name: hname,
                            header_value: protect_secret(&hvalue),
                        });
                        save_config(&c);
                    }
                    (ctx.emit)(Emit::State);
                    serde_json::json!({ "ok": true, "count": n, "name": name })
                }
                Err(e) => serde_json::json!({ "ok": false, "error": e }),
            };
            js(&ctx, "__HYSPERWAL_SOURCE_ADDED", p);
        })
        .ok();
}

pub fn remove(config: &Arc<Mutex<AppConfig>>, id: &str) {
    let mut c = config.lock().unwrap();
    c.system.sources.retain(|s| s.id != id);
    save_config(&c);
}

pub fn spawn_search(ctx: Ctx, src: SourceCfg, query: String, page: u32) {
    std::thread::Builder::new()
        .name("hysperwal-source-search".into())
        .spawn(move || {
            let provider = format!("src_{}", src.id);
            let hv = unprotect_secret(&src.header_value);
            let header = if src.header_name.is_empty() { None } else { Some((src.header_name.as_str(), hv.as_str())) };
            let result = fetch(&build_url(&src.url, &query, page), header).map(|v| extract(&v, &src.name));
            let payload = match result {
                Ok(items) => serde_json::json!({ "provider": provider, "query": query, "page": page, "ok": true, "items": items }),
                Err(e) => serde_json::json!({ "provider": provider, "query": query, "page": page, "ok": false, "error": e, "items": [] }),
            };
            js(&ctx, "__HYSPERWAL_ONLINE_RESULTS", payload);
        })
        .ok();
}
