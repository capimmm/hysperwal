//! Leitura da midia em reproducao (SMTC do Windows) para o widget de musica.
//! So consulta enquanto existe um widget de musica ligado.

use crate::config::AppConfig;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Storage::Streams::DataReader;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

fn b64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len() * 4 / 3 + 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

fn esc(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into())
}

struct Info {
    title: String,
    artist: String,
    playing: bool,
    pos: f64,
    dur: f64,
    key: String,
}

fn read_art(props: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties) -> Option<String> {
    let thumb = props.Thumbnail().ok()?;
    let stream = thumb.OpenReadAsync().ok()?.get().ok()?;
    let size = stream.Size().ok()? as u32;
    if size == 0 || size > 1_500_000 {
        return None;
    }
    let reader = DataReader::CreateDataReader(&stream).ok()?;
    reader.LoadAsync(size).ok()?.get().ok()?;
    let mut buf = vec![0u8; size as usize];
    reader.ReadBytes(&mut buf).ok()?;
    Some(format!("data:image/jpeg;base64,{}", b64(&buf)))
}

fn poll(mgr: &Manager, want_art: bool) -> Option<(Info, Option<String>)> {
    let s = mgr.GetCurrentSession().ok()?;
    let props = s.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
    let title = props.Title().ok()?.to_string();
    let artist = props.Artist().ok().map(|a| a.to_string()).unwrap_or_default();
    let playing = s.GetPlaybackInfo().ok().and_then(|p| p.PlaybackStatus().ok()) == Some(Status::Playing);
    let (mut pos, mut dur) = (0.0, 0.0);
    if let Ok(tl) = s.GetTimelineProperties() {
        pos = tl.Position().map(|t| t.Duration as f64 / 1e7).unwrap_or(0.0);
        let start = tl.StartTime().map(|t| t.Duration as f64 / 1e7).unwrap_or(0.0);
        dur = tl.EndTime().map(|t| t.Duration as f64 / 1e7).unwrap_or(0.0) - start;
    }
    let art = if want_art { read_art(&props) } else { None };
    let key = format!("{title}\u{1}{artist}");
    Some((Info { title, artist, playing, pos, dur, key }, art))
}

/// Inicia a thread de leitura. `send` recebe JS para executar no wallpaper web.
pub fn spawn(config: Arc<Mutex<AppConfig>>, resend: Arc<AtomicBool>, send: impl Fn(String) + Send + 'static) {
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let mut mgr: Option<Manager> = None;
        let mut last_key = String::new();
        let mut last_sent = (false, 0u64);
        loop {
            std::thread::sleep(Duration::from_millis(1500));
            let wanted = {
                let c = config.lock().unwrap();
                c.widgets_enabled && c.widgets.iter().any(|w| w.kind == "music")
            };
            if !wanted {
                last_key.clear();
                continue;
            }
            if mgr.is_none() {
                mgr = Manager::RequestAsync().ok().and_then(|o| o.get().ok());
            }
            let Some(m) = &mgr else { continue };
            let force = resend.swap(false, Ordering::Relaxed);
            let first = poll(m, false);
            let msg = match first {
                Some((info, _)) => {
                    let changed = info.key != last_key || force;
                    let art = if changed {
                        poll(m, true).and_then(|(_, a)| a).unwrap_or_default()
                    } else {
                        String::new()
                    };
                    last_key = info.key.clone();
                    let sig = (info.playing, info.pos as u64 / 5);
                    if !changed && sig == last_sent {
                        continue;
                    }
                    last_sent = sig;
                    format!(
                        "window.__HW_MEDIA&&window.__HW_MEDIA({{title:{},artist:{},playing:{},pos:{:.1},dur:{:.1},art:{}}});",
                        esc(&info.title), esc(&info.artist), info.playing, info.pos, info.dur, esc(&art)
                    )
                }
                None => {
                    if last_key.is_empty() { continue; }
                    last_key.clear();
                    "window.__HW_MEDIA&&window.__HW_MEDIA({title:'',artist:'',playing:false,pos:0,dur:0,art:''});".to_string()
                }
            };
            send(msg);
        }
    });
}
