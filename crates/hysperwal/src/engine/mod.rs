pub mod native_media;
pub mod stream_server;
pub mod ui_html;

use crate::config::{AppConfig, FitMode, MediaKind, WallpaperItem, webview_data_dir};
use crate::engine::native_media::NativeMediaHost;
use crate::engine::stream_server::StreamServer;
use crate::win32::host::WebHost;
use crate::win32::occlusion::PauseReason;
use crate::win32::workerw::{find_workerw_host, resolve_target_rect};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

/// Videos ate este tamanho sao carregados inteiros na memoria do WebView (sem engasgo no loop
/// e sem depender de rede local). Acima disso continua em streaming.
const BLOB_PRELOAD_MAX_BYTES: u64 = 96 * 1024 * 1024;

/// Faz paginas HTML de terceiros (estilo Wallpaper Engine "web") respeitarem a pausa:
/// segura o requestAnimationFrame enquanto pausado e pausa <video>/<audio>.
const HTML_PAUSE_PATCH: &str = r#"(function(){
  if (window.__hysperwalRaf) return;
  var raf = window.requestAnimationFrame.bind(window);
  var st = { paused:false, q:[] };
  window.__hysperwalRaf = st;
  window.requestAnimationFrame = function(cb){
    if (st.paused) { st.q.push(cb); return 0; }
    return raf(cb);
  };
  window.__HYSPERWAL_SET_PAUSED = function(p){
    st.paused = !!p;
    var media = document.querySelectorAll('video,audio');
    if (st.paused) { media.forEach(function(m){ try{ m.pause(); }catch(e){} }); }
    else {
      media.forEach(function(m){ try{ m.play().catch(function(){}); }catch(e){} });
      var q = st.q.splice(0); q.forEach(function(cb){ raf(cb); });
    }
  };
})();"#;

/// Desenha os widgets (relogio, data, texto) por cima do wallpaper web. Idempotente.
const WIDGETS_JS: &str = include_str!("../../../../assets/widgets.js");

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActiveBackend {
    None,
    NativeGdi,
    WebGpu,
}

impl ActiveBackend {
    pub fn label(&self) -> &'static str {
        match self {
            ActiveBackend::None => "Inativo",
            ActiveBackend::NativeGdi => "Motor Nativo Win32 (Ultra-Leve)",
            ActiveBackend::WebGpu => "Motor GPU WebGL / Video",
        }
    }
}

pub struct WallpaperEngine {
    pub config: Arc<Mutex<AppConfig>>,
    pub stream: StreamServer,
    pub native_host: NativeMediaHost,
    pub host: Option<WebHost>,
    pub active_backend: ActiveBackend,
    pub last_pause_reason: PauseReason,
    pub last_item_id: Option<String>,
    active_kind: Option<MediaKind>,
    on_page_load: Rc<dyn Fn()>,
}

impl WallpaperEngine {
    pub fn new(config: Arc<Mutex<AppConfig>>, on_page_load: impl Fn() + 'static) -> Self {
        let stream = StreamServer::start(config.clone());
        let native_host = NativeMediaHost::new();

        Self {
            config,
            stream,
            native_host,
            host: None,
            on_page_load: Rc::new(on_page_load),
            active_backend: ActiveBackend::None,
            last_pause_reason: PauseReason::None,
            last_item_id: None,
            active_kind: None,
        }
    }

    fn hide_web(&self) {
        if let Some(h) = &self.host {
            h.show(false);
            h.load_url("about:blank");
        }
    }

    /// O WebView do wallpaper so e criado quando um wallpaper web precisa dele (inicio mais rapido
    /// e menos memoria para quem usa so imagens/GIFs).
    fn ensure_host(&mut self) {
        if self.host.is_some() {
            return;
        }
        let monitor = self.config.lock().unwrap().visual.monitor_index;
        let (_, rel) = resolve_target_rect(monitor);
        let cb = self.on_page_load.clone();
        match WebHost::new(find_workerw_host(), rel, webview_data_dir("webview-host"), move || cb()) {
            Ok(h) => self.host = Some(h),
            Err(e) => eprintln!("Falha ao criar a janela do wallpaper web: {e}"),
        }
    }

    /// Reaplica o wallpaper ativo (ex.: widgets ligados/desligados mudam o caminho das imagens).
    pub fn reapply_active(&mut self) {
        let cfg = self.config.lock().unwrap().clone();
        if let Some(id) = &cfg.active_wallpaper_id {
            if let Some(item) = cfg.items.iter().find(|i| &i.id == id).cloned() {
                self.apply_wallpaper(&item);
            }
        }
    }

    pub fn apply_widgets(&self) {
        if self.active_backend != ActiveBackend::WebGpu {
            return;
        }
        let (enabled, list) = {
            let c = self.config.lock().unwrap();
            (c.widgets_enabled, c.widgets.clone())
        };
        let mut vals: Vec<serde_json::Value> = Vec::new();
        if enabled {
            for w in &list {
                let mut v = serde_json::to_value(w).unwrap_or_default();
                if w.kind == "image" {
                    let t = w.text.trim();
                    let src = if t.starts_with("http://") || t.starts_with("https://") || t.starts_with("data:") {
                        t.to_string()
                    } else if !t.is_empty() && std::path::Path::new(t).is_file() {
                        let key = format!("w_{}", w.id.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>());
                        self.stream.register_file(&key, PathBuf::from(t));
                        format!("http://127.0.0.1:{}/media/{}", self.stream.port, key)
                    } else {
                        String::new()
                    };
                    v["src"] = serde_json::Value::String(src);
                }
                vals.push(v);
            }
        }
        let json = serde_json::to_string(&vals).unwrap_or_else(|_| "[]".into());
        if let Some(h) = &self.host {
            h.eval(&format!("{WIDGETS_JS}({json});"));
        }
    }

    /// Executa JS no wallpaper web (usado pelo widget de musica).
    pub fn eval_host(&self, js: &str) {
        if let Some(h) = &self.host {
            h.eval(js);
        }
    }

    fn show_web(&mut self, monitor_index: Option<usize>) {
        self.ensure_host();
        if let Some(h) = &self.host {
            let (_, rel) = resolve_target_rect(monitor_index);
            h.place(rel);
            h.show(true);
        }
    }

    pub fn apply_wallpaper(&mut self, item: &WallpaperItem) {
        let cfg = self.config.lock().unwrap().clone();
        self.last_item_id = Some(item.id.clone());
        self.active_kind = Some(item.kind.clone());

        match item.kind {
            MediaKind::Image | MediaKind::AnimatedImage
                if cfg.widgets_enabled && !cfg.widgets.is_empty() =>
            {
                // Com widgets ligados a imagem passa pelo WebView (que desenha o overlay).
                self.native_host.hide_and_clear();
                self.show_web(cfg.visual.monitor_index);
                self.active_backend = ActiveBackend::WebGpu;
                let key: String = item.id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').collect();
                self.stream.register_file(&key, PathBuf::from(&item.source));
                let url = format!("http://127.0.0.1:{}/image-host?key={}", self.stream.port, key);
                if let Some(h) = &self.host {
                    h.load_url(&url);
                }
            }
            MediaKind::Image | MediaKind::AnimatedImage => {
                self.hide_web();
                self.active_backend = ActiveBackend::NativeGdi;

                let path = PathBuf::from(&item.source);
                self.native_host
                    .set_perf(cfg.performance.max_fps, cfg.visual.playback_speed);
                self.native_host.load_and_show(
                    path,
                    item.kind.clone(),
                    cfg.visual.clone(),
                    cfg.performance.low_memory_mode,
                );
            }
            MediaKind::Shader => {
                self.native_host.hide_and_clear();
                self.show_web(cfg.visual.monitor_index);
                self.active_backend = ActiveBackend::WebGpu;

                let url = format!("http://127.0.0.1:{}/shader/{}", self.stream.port, item.source);
                if let Some(h) = &self.host {
                    h.load_url(&url);
                }
            }
            MediaKind::Video => {
                self.native_host.hide_and_clear();
                self.show_web(cfg.visual.monitor_index);
                self.active_backend = ActiveBackend::WebGpu;

                let key = item.id.clone();
                self.stream.register_file(&key, PathBuf::from(&item.source));
                let size = std::fs::metadata(&item.source).map(|m| m.len()).unwrap_or(0);
                let blob = if size > 0 && size <= BLOB_PRELOAD_MAX_BYTES { 1 } else { 0 };
                let url = format!(
                    "http://127.0.0.1:{}/video-host?key={}&blob={}",
                    self.stream.port, key, blob
                );
                if let Some(h) = &self.host {
                    h.load_url(&url);
                }
            }
            MediaKind::Html => {
                self.native_host.hide_and_clear();
                self.show_web(cfg.visual.monitor_index);
                self.active_backend = ActiveBackend::WebGpu;

                let path = PathBuf::from(&item.source);
                let parent = path.parent().unwrap_or_else(|| std::path::Path::new(".")).to_path_buf();
                let fname = path.file_name().and_then(|s| s.to_str()).unwrap_or("index.html");
                let key = item.id.clone();
                self.stream.register_html_root(&key, parent);
                let url = format!("http://127.0.0.1:{}/html/{}/{}", self.stream.port, key, fname);
                if let Some(h) = &self.host {
                    h.load_url(&url);
                }
            }
        }
        self.apply_audio();
    }

    /// Chamado quando o WebView do wallpaper termina de carregar uma pagina.
    pub fn on_host_page_loaded(&mut self) {
        if self.active_kind == Some(MediaKind::Html) {
            if let Some(h) = &self.host {
                h.eval(HTML_PAUSE_PATCH);
            }
        }
        // Pagina nova sempre nasce "tocando": reaplica pausa e som se necessario.
        if self.last_pause_reason.is_paused() {
            self.push_pause_js(true);
        }
        self.apply_audio();
        self.update_visual_or_reload_web_only();
        self.apply_widgets();
    }

    /// Atualiza volume/mudo sem recarregar o wallpaper.
    pub fn refresh_audio(&self) {
        self.apply_audio();
        self.update_visual_or_reload_web_only();
    }

    pub fn apply_audio(&self) {
        let (muted, volume) = {
            let c = self.config.lock().unwrap();
            (c.visual.muted, c.visual.volume)
        };
        if let Some(h) = &self.host {
            h.set_muted(muted || volume == 0);
        }
    }

    pub fn update_visual_or_reload(&mut self) {
        let cfg = self.config.lock().unwrap().clone();
        self.apply_audio();
        match self.active_backend {
            ActiveBackend::NativeGdi => {
                if let Some(id) = &cfg.active_wallpaper_id {
                    if let Some(item) = cfg.items.iter().find(|i| &i.id == id).cloned() {
                        self.apply_wallpaper(&item);
                    }
                }
            }
            ActiveBackend::WebGpu => {
                if let Some(h) = &self.host {
                    let (_, rel) = resolve_target_rect(cfg.visual.monitor_index);
                    h.place(rel);
                }
                self.update_visual_or_reload_web_only();
            }
            ActiveBackend::None => {}
        }
    }

    fn update_visual_or_reload_web_only(&self) {
        if self.active_backend != ActiveBackend::WebGpu {
            return;
        }
        let cfg = self.config.lock().unwrap().clone();
        let fit = match cfg.visual.fit_mode {
            FitMode::Auto => "auto",
            FitMode::Cover => "cover",
            FitMode::Contain => "contain",
            FitMode::Fill => "fill",
            FitMode::Center => "center",
        };
        let js = format!(
            "window.__HYSPERWAL_SET_VISUAL && window.__HYSPERWAL_SET_VISUAL({{ fit:'{fit}', speed:{}, volume:{}, muted:{}, brightness:{}, contrast:{}, saturate:{}, blur:{} }}); window.__HYSPERWAL_SET_FPS && window.__HYSPERWAL_SET_FPS({});",
            cfg.visual.playback_speed,
            cfg.visual.volume,
            cfg.visual.muted,
            cfg.visual.brightness,
            cfg.visual.contrast,
            cfg.visual.saturate,
            cfg.visual.blur_px,
            cfg.performance.max_fps
        );
        if let Some(h) = &self.host {
            h.eval(&js);
            if self.active_kind == Some(MediaKind::Html) {
                // Volume para <audio>/<video> de wallpapers HTML (o mudo total e feito no WebView2).
                let vol = (cfg.visual.volume as f32 / 100.0).clamp(0.0, 1.0);
                h.eval(&format!(
                    "document.querySelectorAll('video,audio').forEach(function(m){{ try{{ m.volume={vol}; }}catch(e){{}} }});"
                ));
            }
        }
    }

    fn push_pause_js(&self, paused: bool) {
        if self.active_backend == ActiveBackend::WebGpu {
            if let Some(h) = &self.host {
                h.eval(&format!(
                    "window.__HYSPERWAL_SET_PAUSED && window.__HYSPERWAL_SET_PAUSED({});",
                    if paused { "true" } else { "false" }
                ));
            }
        }
    }

    pub fn apply_pause_state(&mut self, reason: PauseReason) {
        let paused = reason.is_paused();
        if self.last_pause_reason != reason {
            let was_paused = self.last_pause_reason.is_paused();
            self.last_pause_reason = reason;
            self.native_host.set_paused(paused);
            if was_paused != paused {
                self.push_pause_js(paused);
            }
        }
    }

    pub fn current_fps_estimate(&self, max_fps: u32) -> u32 {
        if self.last_pause_reason.is_paused() {
            return 0;
        }
        match self.active_backend {
            ActiveBackend::NativeGdi => {
                let f = self.native_host.current_fps();
                if f == 0 { 1 } else { f }
            }
            ActiveBackend::WebGpu => {
                if max_fps == 0 { 60 } else { max_fps }
            }
            ActiveBackend::None => 0,
        }
    }

    pub fn clear_wallpaper(&mut self) {
        self.native_host.hide_and_clear();
        self.hide_web();
        self.active_backend = ActiveBackend::None;
        self.active_kind = None;
    }
}
