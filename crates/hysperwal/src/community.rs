//! Biblioteca da comunidade: PCs com o Hysperwal aberto e compartilhamento ligado
//! aparecem para os outros enquanto estiverem online.
//!
//!  - Descoberta automatica na mesma rede (LAN, Wi-Fi de casa, e VPNs de jogo como
//!    Radmin/ZeroTier/Hamachi) por broadcast UDP.
//!  - Fora da rede local: "Conectar por IP:porta" (amigo com a porta liberada ou VPN).
//!  - Somente leitura: so itens marcados como "Compartilhado" sao servidos, sempre por ID
//!    (o cliente nunca informa caminho de arquivo).

use crate::config::{AppConfig, MediaKind, library_dir};
use crate::engine::stream_server::{send_file_with_range, send_text};
use crate::online::{Ctx, Emit, add_item};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const DISCOVERY_PORT: u16 = 47821;
const FIRST_SHARE_PORT: u16 = 47820;
const ALLOWED_EXT: [&str; 7] = ["jpg", "jpeg", "png", "webp", "gif", "mp4", "webm"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PeerItem {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub ext: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PeerList {
    pub nick: String,
    pub items: Vec<PeerItem>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PeerView {
    pub addr: String,
    pub nick: String,
    pub items: Vec<PeerItem>,
    pub error: String,
}

pub struct Community {
    enabled: Arc<AtomicBool>,
    started: AtomicBool,
    port: Arc<AtomicU16>,
}

impl Community {
    pub fn new() -> Self {
        Self {
            enabled: Arc::new(AtomicBool::new(false)),
            started: AtomicBool::new(false),
            port: Arc::new(AtomicU16::new(0)),
        }
    }

    pub fn port(&self) -> u16 {
        self.port.load(Ordering::Relaxed)
    }

    pub fn local_address(&self) -> String {
        let ip = local_ip().map(|i| i.to_string()).unwrap_or_else(|| "?".into());
        format!("{}:{}", ip, self.port())
    }

    /// Liga/desliga o compartilhamento. Os sockets so sao abertos na primeira vez que o
    /// usuario liga (assim o firewall do Windows nao pergunta nada antes disso).
    pub fn set_sharing(&self, on: bool, cfg: Arc<Mutex<AppConfig>>) {
        self.enabled.store(on, Ordering::Relaxed);
        if on && !self.started.swap(true, Ordering::SeqCst) {
            let listener = (FIRST_SHARE_PORT..FIRST_SHARE_PORT + 20)
                .find_map(|p| TcpListener::bind(("0.0.0.0", p)).ok())
                .or_else(|| TcpListener::bind(("0.0.0.0", 0)).ok());
            let Some(listener) = listener else {
                self.started.store(false, Ordering::SeqCst);
                return;
            };
            let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
            self.port.store(port, Ordering::Relaxed);

            let en = self.enabled.clone();
            let cfg_srv = cfg.clone();
            std::thread::Builder::new()
                .name("hysperwal-share".into())
                .spawn(move || {
                    for stream in listener.incoming().flatten() {
                        let en = en.clone();
                        let cfg = cfg_srv.clone();
                        std::thread::spawn(move || {
                            let _ = handle_peer(stream, en, cfg);
                        });
                    }
                })
                .ok();

            let en = self.enabled.clone();
            std::thread::Builder::new()
                .name("hysperwal-announce".into())
                .spawn(move || {
                    let Ok(sock) = UdpSocket::bind("0.0.0.0:0") else { return };
                    let _ = sock.set_broadcast(true);
                    loop {
                        if en.load(Ordering::Relaxed) {
                            let nick = cfg.lock().unwrap().system.community_nickname.clone();
                            let msg = serde_json::json!({ "hysperwal": 1, "nick": nick, "port": port }).to_string();
                            let _ = sock.send_to(msg.as_bytes(), ("255.255.255.255", DISCOVERY_PORT));
                        }
                        std::thread::sleep(Duration::from_secs(4));
                    }
                })
                .ok();
        }
    }
}

fn local_ip() -> Option<IpAddr> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("8.8.8.8:80").ok()?; // nao envia nada, so descobre a interface de saida
    Some(s.local_addr().ok()?.ip())
}

fn handle_peer(mut stream: TcpStream, enabled: Arc<AtomicBool>, cfg: Arc<Mutex<AppConfig>>) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line)? == 0 {
        return Ok(());
    }
    let mut range: Option<String> = None;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            break;
        }
        let t = line.trim();
        if t.is_empty() {
            break;
        }
        if let Some((k, v)) = t.split_once(':') {
            if k.eq_ignore_ascii_case("range") {
                range = Some(v.trim().to_string());
            }
        }
    }

    if !enabled.load(Ordering::Relaxed) {
        return send_text(&mut stream, "403 Forbidden", "text/plain", "Compartilhamento desligado");
    }

    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("/");
    if method != "GET" && method != "HEAD" {
        return send_text(&mut stream, "405 Method Not Allowed", "text/plain", "");
    }

    if target == "/c/list" {
        let c = cfg.lock().unwrap();
        let items: Vec<PeerItem> = c
            .items
            .iter()
            .filter(|i| i.shared && !i.builtin)
            .filter_map(|i| {
                let ext = PathBuf::from(&i.source)
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.to_ascii_lowercase())?;
                if !ALLOWED_EXT.contains(&ext.as_str()) {
                    return None;
                }
                let kind = match i.kind {
                    MediaKind::Video => "video",
                    MediaKind::Image => "image",
                    MediaKind::AnimatedImage => "image",
                    _ => return None, // HTML/shaders nao sao compartilhados (executam codigo)
                };
                Some(PeerItem {
                    id: i.id.clone(),
                    title: i.title.clone(),
                    kind: kind.into(),
                    ext,
                    size: i.file_size_bytes,
                })
            })
            .collect();
        let body = serde_json::to_string(&PeerList {
            nick: c.system.community_nickname.clone(),
            items,
        })
        .unwrap_or_default();
        return send_text(&mut stream, "200 OK", "application/json; charset=utf-8", &body);
    }

    if let Some(id) = target.strip_prefix("/c/file/") {
        let path = {
            let c = cfg.lock().unwrap();
            c.items
                .iter()
                .find(|i| i.shared && !i.builtin && i.id == id)
                .filter(|i| matches!(i.kind, MediaKind::Video | MediaKind::Image | MediaKind::AnimatedImage))
                .map(|i| PathBuf::from(&i.source))
        };
        if let Some(p) = path {
            return send_file_with_range(&mut stream, &p, range.as_deref(), method == "HEAD");
        }
    }
    send_text(&mut stream, "404 Not Found", "text/plain", "Not found")
}

// ------------------------------------------------------------------ cliente

fn plain_agent() -> ureq::Agent {
    let cfg = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(8)))
        .timeout_connect(Some(Duration::from_secs(3)))
        .build();
    ureq::Agent::new_with_config(cfg)
}

fn fetch_list(addr: &str) -> Result<PeerList, String> {
    let url = format!("http://{addr}/c/list");
    let mut resp = plain_agent().get(&url).call().map_err(|e| e.to_string())?;
    let txt = resp
        .body_mut()
        .with_config()
        .limit(2 * 1024 * 1024)
        .read_to_string()
        .map_err(|e| e.to_string())?;
    serde_json::from_str::<PeerList>(&txt).map_err(|e| e.to_string())
}

/// Escuta os anuncios da rede por alguns segundos.
fn discover(listen_for: Duration) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let Ok(sock) = UdpSocket::bind(("0.0.0.0", DISCOVERY_PORT)) else { return found };
    let _ = sock.set_read_timeout(Some(Duration::from_millis(500)));
    let start = Instant::now();
    let mut buf = [0u8; 512];
    while start.elapsed() < listen_for {
        if let Ok((n, SocketAddr::V4(src))) = sock.recv_from(&mut buf) {
            if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&buf[..n]) {
                if v["hysperwal"] == 1 {
                    if let Some(port) = v["port"].as_u64() {
                        let ip: Ipv4Addr = *src.ip();
                        let a = format!("{}:{}", ip, port);
                        if !found.contains(&a) {
                            found.push(a);
                        }
                    }
                }
            }
        }
    }
    found
}

pub fn spawn_refresh(ctx: Ctx, my_addr: String, manual: Vec<String>) {
    std::thread::Builder::new()
        .name("hysperwal-community-scan".into())
        .spawn(move || {
            let mut addrs = discover(Duration::from_secs(5));
            for m in manual {
                if !addrs.contains(&m) {
                    addrs.push(m);
                }
            }
            // Nao listar a si mesmo.
            addrs.retain(|a| *a != my_addr && !a.starts_with("127."));
            let mut peers: Vec<PeerView> = Vec::new();
            for a in addrs {
                match fetch_list(&a) {
                    Ok(l) => peers.push(PeerView { addr: a, nick: l.nick, items: l.items, error: String::new() }),
                    Err(e) => peers.push(PeerView { addr: a, nick: "?".into(), items: vec![], error: e }),
                }
            }
            let js = format!(
                "window.__HYSPERWAL_COMMUNITY&&window.__HYSPERWAL_COMMUNITY({});",
                serde_json::to_string(&peers).unwrap_or_else(|_| "[]".into())
            );
            (ctx.emit)(Emit::Js(js));
        })
        .ok();
}

pub fn spawn_download(ctx: Ctx, addr: String, nick: String, item: PeerItem) {
    std::thread::Builder::new()
        .name("hysperwal-community-dl".into())
        .spawn(move || {
            let result = (|| -> Result<(), String> {
                if !ALLOWED_EXT.contains(&item.ext.as_str()) {
                    return Err("Tipo de arquivo nao permitido.".into());
                }
                let safe_id: String = item
                    .id
                    .chars()
                    .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                    .take(48)
                    .collect();
                let dest = library_dir().join(format!("community_{}.{}", safe_id, item.ext));
                if !dest.exists() {
                    crate::online::download_to_pub(&ctx, &item.id, &format!("http://{addr}/c/file/{}", item.id), &dest)?;
                }
                let kind = if item.kind == "video" {
                    MediaKind::Video
                } else if item.ext == "gif" {
                    MediaKind::AnimatedImage
                } else {
                    MediaKind::Image
                };
                add_item(&ctx, &format!("community_{}", safe_id), &format!("{} ({})", item.title, nick), kind, &dest, "community");
                Ok(())
            })();
            let id_js = serde_json::to_string(&item.id).unwrap_or_default();
            match result {
                Ok(()) => {
                    (ctx.emit)(Emit::Js(format!("window.__HYSPERWAL_DL_DONE&&window.__HYSPERWAL_DL_DONE({id_js},true,\"\");")));
                    (ctx.emit)(Emit::State);
                }
                Err(e) => {
                    let msg = serde_json::to_string(&e).unwrap_or_default();
                    (ctx.emit)(Emit::Js(format!("window.__HYSPERWAL_DL_DONE&&window.__HYSPERWAL_DL_DONE({id_js},false,{msg});")));
                }
            }
        })
        .ok();
}
