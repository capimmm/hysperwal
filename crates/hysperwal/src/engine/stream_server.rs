use crate::config::{AppConfig, FitMode};
use crate::engine::ui_html::{image_wallpaper_html, shader_wallpaper_html, video_wallpaper_html};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub struct StreamState {
    pub files: Arc<Mutex<HashMap<String, PathBuf>>>,
    pub html_roots: Arc<Mutex<HashMap<String, PathBuf>>>,
    pub config: Arc<Mutex<AppConfig>>,
}

pub struct StreamServer {
    pub port: u16,
    pub state: StreamState,
}

impl StreamServer {
    pub fn start(config: Arc<Mutex<AppConfig>>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("Failed to bind local stream server");
        let port = listener.local_addr().unwrap().port();
        let state = StreamState {
            files: Arc::new(Mutex::new(HashMap::new())),
            html_roots: Arc::new(Mutex::new(HashMap::new())),
            config,
        };

        let st = state.clone();
        std::thread::Builder::new()
            .name("hysperwal-stream".into())
            .spawn(move || {
                for stream in listener.incoming().flatten() {
                    let s = st.clone();
                    std::thread::spawn(move || {
                        let _ = handle_client(stream, s);
                    });
                }
            })
            .expect("Failed to spawn stream server");

        Self { port, state }
    }

    pub fn register_file(&self, key: &str, path: PathBuf) {
        if let Ok(mut map) = self.state.files.lock() {
            map.insert(key.to_string(), path);
        }
    }

    pub fn register_html_root(&self, key: &str, dir: PathBuf) {
        if let Ok(mut map) = self.state.html_roots.lock() {
            map.insert(key.to_string(), dir);
        }
    }
}

pub(crate) fn mime_for_path(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("mp4") | Some("m4v") => "video/mp4",
        Some("webm") => "video/webm",
        Some("mkv") => "video/x-matroska",
        Some("mov") => "video/quicktime",
        Some("avi") => "video/x-msvideo",
        Some("wmv") => "video/x-ms-wmv",
        Some("ogv") => "video/ogg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("bmp") => "image/bmp",
        Some("html") | Some("htm") => "text/html; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("js") => "application/javascript; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("json") => "application/json",
        _ => "application/octet-stream",
    }
}

fn fit_str(f: &FitMode) -> &'static str {
    match f {
        FitMode::Auto => "auto",
        FitMode::Cover => "cover",
        FitMode::Contain => "contain",
        FitMode::Fill => "fill",
        FitMode::Center => "center",
    }
}

fn handle_client(mut stream: TcpStream, state: StreamState) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line)? == 0 {
        return Ok(());
    }

    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let raw_target = parts.next().unwrap_or("/");
    if method != "GET" && method != "HEAD" {
        return send_text(&mut stream, "405 Method Not Allowed", "text/plain", "");
    }

    let mut range_header: Option<String> = None;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            if k.eq_ignore_ascii_case("range") {
                range_header = Some(v.trim().to_string());
            }
        }
    }

    let (path_part, query_part) = raw_target.split_once('?').unwrap_or((raw_target, ""));

    if path_part == "/ui" {
        let html = include_str!("../../../../assets/ui/index.html")
            .replace("__CSS_PLACEHOLDER__", include_str!("../../../../assets/ui/styles.css"))
            .replace("__WIDGETS_PLACEHOLDER__", include_str!("../../../../assets/widgets.js"))
            .replace("__JS_PLACEHOLDER__", include_str!("../../../../assets/ui/app.js"));
        return send_text(&mut stream, "200 OK", "text/html; charset=utf-8", &html);
    }

    if let Some(shader_name) = path_part.strip_prefix("/shader/") {
        let cfg = state.config.lock().unwrap().clone();
        let html = shader_wallpaper_html(
            shader_name,
            cfg.performance.max_fps,
            cfg.visual.playback_speed,
            cfg.visual.brightness,
            cfg.visual.contrast,
            cfg.visual.saturate,
            cfg.visual.blur_px,
        );
        return send_text(&mut stream, "200 OK", "text/html; charset=utf-8", &html);
    }

    if path_part == "/image-host" {
        let key: String = query_part
            .split('&')
            .find_map(|kv| kv.strip_prefix("key="))
            .unwrap_or("active")
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .collect();
        let cfg = state.config.lock().unwrap().clone();
        let html = image_wallpaper_html(&format!("/media/{key}"), fit_str(&cfg.visual.fit_mode));
        return send_text(&mut stream, "200 OK", "text/html; charset=utf-8", &html);
    }

    if path_part == "/video-host" {
        let key = query_part
            .split('&')
            .find_map(|kv| kv.strip_prefix("key="))
            .unwrap_or("active");
        let preload_blob = query_part.split('&').any(|kv| kv == "blob=1");
        let cfg = state.config.lock().unwrap().clone();
        let media_url = format!("/media/{}", key);
        let html = video_wallpaper_html(
            &media_url,
            fit_str(&cfg.visual.fit_mode),
            cfg.visual.playback_speed,
            cfg.visual.volume,
            cfg.visual.muted,
            preload_blob,
            cfg.visual.brightness,
            cfg.visual.contrast,
            cfg.visual.saturate,
            cfg.visual.blur_px,
        );
        return send_text(&mut stream, "200 OK", "text/html; charset=utf-8", &html);
    }

    if let Some(key) = path_part.strip_prefix("/media/") {
        let file_path = state.files.lock().ok().and_then(|m| m.get(key).cloned());
        if let Some(p) = file_path {
            return send_file_with_range(&mut stream, &p, range_header.as_deref(), method == "HEAD");
        }
        return send_text(&mut stream, "404 Not Found", "text/plain", "Not found");
    }

    if let Some(rest) = path_part.strip_prefix("/html/") {
        if let Some((key, rel)) = rest.split_once('/') {
            let root = state.html_roots.lock().ok().and_then(|m| m.get(key).cloned());
            if let Some(root_dir) = root {
                let decoded = percent_decode(rel);
                let candidate = root_dir.join(decoded);
                if let (Ok(canon_root), Ok(canon_file)) =
                    (fs::canonicalize(&root_dir), fs::canonicalize(&candidate))
                {
                    if canon_file.starts_with(&canon_root) && canon_file.is_file() {
                        return send_file_with_range(
                            &mut stream,
                            &canon_file,
                            range_header.as_deref(),
                            method == "HEAD",
                        );
                    }
                }
            }
        }
        return send_text(&mut stream, "404 Not Found", "text/plain", "Not found");
    }

    send_text(&mut stream, "404 Not Found", "text/plain", "Not found")
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(val) = u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or(""), 16) {
                out.push(val);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub(crate) fn send_text(stream: &mut TcpStream, status: &str, content_type: &str, body: &str) -> std::io::Result<()> {
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes())?;
    stream.write_all(body.as_bytes())
}

pub(crate) fn send_file_with_range(
    stream: &mut TcpStream,
    path: &Path,
    range_header: Option<&str>,
    head_only: bool,
) -> std::io::Result<()> {
    let mut file = File::open(path)?;
    let total_len = file.metadata()?.len();
    let mime = mime_for_path(path);

    if total_len == 0 {
        let hdr = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: 0\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n"
        );
        return stream.write_all(hdr.as_bytes());
    }

    let (status, start, end) = if let Some(rh) = range_header {
        if let Some(spec) = rh.strip_prefix("bytes=") {
            let (s_str, e_str) = spec.split_once('-').unwrap_or((spec, ""));
            let start = s_str.trim().parse::<u64>().unwrap_or(0).min(total_len - 1);
            let end = if e_str.trim().is_empty() {
                (start + 8 * 1024 * 1024 - 1).min(total_len - 1)
            } else {
                e_str
                    .trim()
                    .parse::<u64>()
                    .unwrap_or(total_len - 1)
                    .min(total_len - 1)
            };
            ("206 Partial Content", start, end.max(start))
        } else {
            ("200 OK", 0, total_len - 1)
        }
    } else {
        ("200 OK", 0, total_len - 1)
    };

    let content_len = end - start + 1;
    let header = if status.starts_with("206") {
        format!(
            "HTTP/1.1 206 Partial Content\r\nContent-Type: {mime}\r\nAccept-Ranges: bytes\r\nContent-Range: bytes {start}-{end}/{total_len}\r\nContent-Length: {content_len}\r\nConnection: close\r\n\r\n"
        )
    } else {
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nAccept-Ranges: bytes\r\nContent-Length: {content_len}\r\nConnection: close\r\n\r\n"
        )
    };

    stream.write_all(header.as_bytes())?;
    if head_only {
        return Ok(());
    }

    file.seek(SeekFrom::Start(start))?;
    let mut remaining = content_len;
    let mut buf = vec![0u8; 256 * 1024];
    while remaining > 0 {
        let to_read = (remaining as usize).min(buf.len());
        let n = file.read(&mut buf[..to_read])?;
        if n == 0 {
            break;
        }
        if stream.write_all(&buf[..n]).is_err() {
            break;
        }
        remaining -= n as u64;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn stream_server_serves_ui_and_range_bytes() {
        let cfg = Arc::new(Mutex::new(AppConfig::default()));
        let srv = StreamServer::start(cfg);

        // Test /ui endpoint
        let mut conn = TcpStream::connect(("127.0.0.1", srv.port)).unwrap();
        conn.write_all(b"GET /ui HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").unwrap();
        let mut resp = String::new();
        conn.read_to_string(&mut resp).unwrap();
        assert!(resp.starts_with("HTTP/1.1 200 OK"));
        assert!(resp.contains("Hysperwal"));

        // Test HTTP 206 Partial Content Range streaming
        let tmp = std::env::temp_dir().join("hysperwal_range_test.mp4");
        fs::write(&tmp, b"0123456789ABCDEF").unwrap();
        srv.register_file("test_vid", tmp.clone());

        let mut rconn = TcpStream::connect(("127.0.0.1", srv.port)).unwrap();
        rconn
            .write_all(b"GET /media/test_vid HTTP/1.1\r\nHost: 127.0.0.1\r\nRange: bytes=4-9\r\n\r\n")
            .unwrap();
        let mut rresp = Vec::new();
        rconn.read_to_end(&mut rresp).unwrap();
        let txt = String::from_utf8_lossy(&rresp);
        assert!(txt.starts_with("HTTP/1.1 206 Partial Content"));
        assert!(txt.contains("Content-Range: bytes 4-9/16"));
        assert!(txt.ends_with("456789"));

        let _ = fs::remove_file(tmp);
    }
}
