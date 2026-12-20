#![windows_subsystem = "windows"]

mod community;
mod config;
mod engine;
mod online;
mod sources;
mod supabase;
mod tools;
mod win32;

use community::{Community, PeerItem};
use config::{
    AppConfig, MediaKind, PerformanceSettings, SystemSettings, VisualSettings, clean_uninstall_self,
    create_item_from_path, is_windows_autostart_enabled, load_config, save_config,
    set_windows_autostart, webview_data_dir,
};
use engine::WallpaperEngine;
use online::{Ctx, Emit, OnlineEntry};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::{Window, WindowBuilder};
use win32::auto_perf::{HardwareProfile, compute_optimal_performance, detect_hardware_profile, power_status};
use win32::occlusion::{PauseReason, evaluate_pause_reason};
use win32::process_stats::current_process_ram_mb;
use win32::tray::{TrayCommand, spawn_tray};
use win32::workerw::{enumerate_monitors, resolve_target_rect, restore_desktop_wallpaper};
use windows::Win32::Foundation::HWND;
use wry::{DragDropEvent, WebContext, WebViewBuilder};

/// Raio dos cantos da janela do app, igual a `--raio-janela` no CSS (px logicos).

#[derive(Debug, Clone)]
enum AppEvent {
    Ipc(String),
    Tray(TrayCommand),
    TelemetryTick(PauseReason),
    PowerChanged,
    DragHover(bool),
    FilesDropped(Vec<PathBuf>),
    HostPageLoaded,
    /// JavaScript vindo de threads de trabalho (downloads, buscas, comunidade).
    UiCall(String),
    /// A biblioteca mudou em outra thread.
    StateChanged,
    /// JS para o wallpaper web (widget de musica).
    HostJs(String),
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum IpcCommand {
    Ready,
    Drag,
    Minimize,
    Maximize,
    Close,
    TogglePause,
    ToggleMute,
    PickFiles,
    SelectWallpaper { id: String },
    RemoveWallpaper { id: String },
    RevealFile { id: String },
    SetShared { id: String, shared: bool },
    UpdateVisual { visual: VisualSettings },
    UpdatePerformance { performance: PerformanceSettings },
    UpdateSystem { system: SystemSettings },
    SourceTest { url: String, header_name: String, header_value: String },
    SourceAdd { name: String, url: String, header_name: String, header_value: String },
    SourceRemove { id: String },
    SourceSearch { id: String, query: String, page: u32 },
    OpenUrl { url: String },
    OpenLibraryFolder,
    UpdateWidgets { enabled: bool, widgets: Vec<config::Widget> },
    WidgetPickImage { id: String },
    LinkImport { url: String },
    EnhanceImage { id: String, #[serde(default)] strength: u32 },
    SupabaseSearch {
        query: String,
        page: u32,
        #[serde(default)]
        request_id: u64,
        #[serde(default)]
        category: String,
        #[serde(default)]
        resolution: String,
        #[serde(default)]
        ratio: String,
    },
    ToggleFavorite { id: String },
    SetWindowsWallpaper { id: String },
    OnlineDownload { provider: String, entry: OnlineEntry },
    SupabaseDownload { id: String },
    SteamScan,
    SteamImport { ids: Vec<String> },
    CommunityRefresh,
    CommunityConnect { addr: String },
    CommunityDownload { addr: String, nick: String, item: PeerItem },
    RestoreDesktop,
    QuitApp,
}

#[derive(Serialize)]
struct TelemetryPayload {
    status_label: String,
    is_paused: bool,
    fps: u32,
    ram_mb: f32,
    backend: String,
    muted: bool,
}

#[derive(Serialize)]
struct FullStatePayload {
    config: AppConfig,
    monitors: Vec<win32::workerw::MonitorInfo>,
    stream_port: u16,
    telemetry: TelemetryPayload,
    hardware: HardwareProfile,
    community_address: String,
    library_path: String,
}

fn apply_round_region(window: &Window, css_rounded: bool) {
    // Sem SetWindowRgn (serrilhado). No Windows 11 o DWM arredonda e suaviza os cantos sozinho;
    // no Windows 10 a janela fica reta e limpa.
    use windows::Win32::Graphics::Dwm::DwmSetWindowAttribute;
    use windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE;
    if let Ok(handle) = window.window_handle() {
        if let RawWindowHandle::Win32(h32) = handle.as_raw() {
            let hwnd = HWND(h32.hwnd.get() as *mut _);
            unsafe {
                // Com janela transparente o CSS desenha os cantos; senao o DWM (Windows 11) arredonda.
                let corner: u32 = if css_rounded { 1 } else { 2 }; // DONOTROUND / ROUND
                let _ = DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE(33), &corner as *const u32 as *const _, 4);
                let border: u32 = 0x0030_2828; // COLORREF (BGR) cinza escuro
                let _ = DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE(34), &border as *const u32 as *const _, 4);
                let dark: u32 = 1;
                let _ = DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE(20), &dark as *const u32 as *const _, 4);
            }
        }
    }
}

/// Pausa/retoma toda a renderizacao da interface (shader de fundo + WebView2).
/// Com o app na bandeja a UI nao pode gastar GPU: isso tambem causava engasgos no wallpaper.
fn set_ui_active(webview: &wry::WebView, active: bool) {
    // Nao usa webview.set_visible: esconder o WebView2 deixava a janela branca ao fechar/minimizar.
    let _ = webview.evaluate_script(&format!(
        "window.__HYSPERWAL_UI_ACTIVE && window.__HYSPERWAL_UI_ACTIVE({});",
        active
    ));
}

/// Aplica o perfil automatico ao config (quando o modo automatico esta ligado).
fn apply_auto_if_enabled(config: &Arc<Mutex<AppConfig>>) {
    let mut c = config.lock().unwrap();
    if c.performance.auto_performance {
        let (opt, _) = compute_optimal_performance(&c.performance);
        c.performance = opt;
        save_config(&c);
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--uninstall") {
        clean_uninstall_self();
        restore_desktop_wallpaper();
        return;
    }

    let start_minimized = args.iter().any(|a| a == "--minimized");
    let _instance_guard = match win32::acquire_single_instance() {
        Some(g) => g,
        None => return,
    };

    let mut initial_cfg = load_config();
    initial_cfg.system.start_with_windows = is_windows_autostart_enabled();
    let config = Arc::new(Mutex::new(initial_cfg));
    apply_auto_if_enabled(&config);

    let event_loop = EventLoopBuilder::<AppEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    // Outra execucao (atalho / busca do Windows) pede para mostrar a janela por aqui,
    // pelo mesmo caminho da bandeja, mantendo o estado da janela consistente.
    if let Some(ev) = win32::create_show_event() {
        let show_proxy = proxy.clone();
        std::thread::spawn(move || loop {
            if win32::wait_show_event(ev, 1000) {
                let _ = show_proxy.send_event(AppEvent::Tray(TrayCommand::ShowWindow));
            }
        });
    }

    let load_proxy = proxy.clone();
    let mut engine = WallpaperEngine::new(config.clone(), move || {
        let _ = load_proxy.send_event(AppEvent::HostPageLoaded);
    });

    // Ponte das threads de trabalho para a interface.
    let emit_proxy = Mutex::new(proxy.clone());
    let emitter: online::Emitter = Arc::new(move |e| {
        if let Ok(p) = emit_proxy.lock() {
            let _ = match e {
                Emit::Js(js) => p.send_event(AppEvent::UiCall(js)),
                Emit::State => p.send_event(AppEvent::StateChanged),
            };
        }
    });
    let ctx = Ctx {
        config: config.clone(),
        stream: engine.stream.state.clone(),
        emit: emitter,
    };

    let media_resend = Arc::new(AtomicBool::new(false));
    {
        let mp = Mutex::new(proxy.clone());
        win32::media::spawn(config.clone(), media_resend.clone(), move |js| {
            if let Ok(p) = mp.lock() {
                let _ = p.send_event(AppEvent::HostJs(js));
            }
        });
    }

    let community = Community::new();
    if config.lock().unwrap().system.share_community_live {
        community.set_sharing(true, config.clone());
    }

    // Registra arquivos do usuario no servidor local e aplica o wallpaper ativo
    {
        let cfg = config.lock().unwrap();
        for item in &cfg.items {
            if !item.builtin {
                engine.stream.register_file(&item.id, PathBuf::from(&item.source));
            }
        }
        if let Some(active_id) = &cfg.active_wallpaper_id {
            if let Some(active_item) = cfg.items.iter().find(|i| &i.id == active_id).cloned() {
                drop(cfg);
                engine.apply_wallpaper(&active_item);
            }
        }
    }

    let show_at_start = !start_minimized && !config.lock().unwrap().system.start_minimized;
    // Bordas retas: a janela arredondada por regiao GDI ficava serrilhada, com pontas brancas.
    let round_window = false;
    let ui_window = WindowBuilder::new()
        .with_title("Hysperwal")
        .with_decorations(false)
        .with_transparent(round_window)
        .with_resizable(true)
        .with_visible(show_at_start)
        .with_inner_size(LogicalSize::new(1120.0, 700.0))
        .with_min_inner_size(LogicalSize::new(900.0, 600.0))
        .build(&event_loop)
        .expect("Failed to create main UI window");
    apply_round_region(&ui_window, round_window);

    let ipc_proxy = proxy.clone();
    let drop_proxy = proxy.clone();
    let ui_url = format!("http://127.0.0.1:{}/ui", engine.stream.port);

    let mut ui_ctx = WebContext::new(Some(webview_data_dir("webview-ui")));
    let ui_webview = WebViewBuilder::new_with_web_context(&mut ui_ctx)
        .with_url(&ui_url)
        .with_transparent(round_window)
        .with_background_color(if round_window { (0, 0, 0, 0) } else { (11, 11, 12, 255) })
        .with_autoplay(true)
        .with_ipc_handler(move |req| {
            let _ = ipc_proxy.send_event(AppEvent::Ipc(req.body().to_string()));
        })
        .with_drag_drop_handler(move |ev| {
            match ev {
                DragDropEvent::Enter { .. } => {
                    let _ = drop_proxy.send_event(AppEvent::DragHover(true));
                }
                DragDropEvent::Leave => {
                    let _ = drop_proxy.send_event(AppEvent::DragHover(false));
                }
                DragDropEvent::Drop { paths, .. } => {
                    let _ = drop_proxy.send_event(AppEvent::DragHover(false));
                    let _ = drop_proxy.send_event(AppEvent::FilesDropped(paths));
                }
                _ => {}
            }
            true
        })
        .build(&ui_window)
        .expect("Failed to create UI WebView2");

    if !show_at_start {
        set_ui_active(&ui_webview, false);
    }

    let tray_paused_flag = Arc::new(AtomicBool::new(false));
    let tray_muted_flag = Arc::new(AtomicBool::new(config.lock().unwrap().visual.muted));
    let _tray_handle = spawn_tray(proxy.clone(), AppEvent::Tray, tray_paused_flag.clone(), tray_muted_flag.clone());

    // Monitor: janelas na frente, bateria, bloqueio de tela e troca AC <-> bateria.
    let mon_cfg = config.clone();
    let mon_proxy = proxy.clone();
    std::thread::Builder::new()
        .name("hysperwal-occlusion-mon".into())
        .spawn(move || {
            let mut last_reason: Option<PauseReason> = None;
            let mut last_send = Instant::now() - Duration::from_secs(10);
            let mut last_on_battery = power_status().1;
            loop {
                let (manual_paused, perf, mon_idx) = {
                    let c = mon_cfg.lock().unwrap();
                    (c.paused_manually, c.performance.clone(), c.visual.monitor_index)
                };
                let (abs_rect, _) = resolve_target_rect(mon_idx);
                let reason = evaluate_pause_reason(manual_paused, &perf, abs_rect);
                if last_reason.as_ref() != Some(&reason) || last_send.elapsed() >= Duration::from_millis(900) {
                    last_reason = Some(reason.clone());
                    last_send = Instant::now();
                    let _ = mon_proxy.send_event(AppEvent::TelemetryTick(reason));
                }
                let on_battery = power_status().1;
                if on_battery != last_on_battery {
                    last_on_battery = on_battery;
                    let _ = mon_proxy.send_event(AppEvent::PowerChanged);
                }
                std::thread::sleep(Duration::from_millis(400));
            }
        })
        .expect("Failed to spawn occlusion monitor");

    let mut last_telemetry_push = Instant::now();

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;

        match event {
            Event::WindowEvent {
                window_id,
                event: win_ev,
                ..
            } if window_id == ui_window.id() => match win_ev {
                WindowEvent::CloseRequested => {
                    let min_to_tray = config.lock().unwrap().system.minimize_to_tray_on_close;
                    if min_to_tray {
                        ui_window.set_visible(false);
                        set_ui_active(&ui_webview, false);
                    } else {
                        restore_desktop_wallpaper();
                        *control_flow = ControlFlow::Exit;
                    }
                }
                WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                    apply_round_region(&ui_window, round_window);
                    let is_max = ui_window.is_maximized();
                    let _ = ui_webview.evaluate_script(&format!(
                        "window.__HYSPERWAL_MAXIMIZED && window.__HYSPERWAL_MAXIMIZED({});",
                        is_max
                    ));
                    set_ui_active(&ui_webview, ui_window.is_visible() && !ui_window.is_minimized());
                }
                _ => {}
            },

            Event::UserEvent(app_ev) => match app_ev {
                AppEvent::DragHover(show) => {
                    let _ = ui_webview.evaluate_script(&format!(
                        "window.__HYSPERWAL_DRAG_HOVER && window.__HYSPERWAL_DRAG_HOVER({});",
                        show
                    ));
                }
                AppEvent::FilesDropped(paths) => {
                    import_paths_and_apply(&paths, &config, &mut engine, &ui_webview, &community);
                }
                AppEvent::HostJs(js) => {
                    engine.eval_host(&js);
                }
                AppEvent::HostPageLoaded => {
                    media_resend.store(true, Ordering::Relaxed);
                    engine.on_host_page_loaded();
                }
                AppEvent::UiCall(js) => {
                    let _ = ui_webview.evaluate_script(&js);
                }
                AppEvent::StateChanged => {
                    push_full_state(&engine, &config, &ui_webview, &community);
                }
                AppEvent::PowerChanged => {
                    let auto = config.lock().unwrap().performance.auto_performance;
                    if auto {
                        apply_auto_if_enabled(&config);
                        let (fps, speed) = {
                            let c = config.lock().unwrap();
                            (c.performance.max_fps, c.visual.playback_speed)
                        };
                        engine.native_host.set_perf(fps, speed);
                        engine.update_visual_or_reload();
                        push_full_state(&engine, &config, &ui_webview, &community);
                    }
                }
                AppEvent::TelemetryTick(reason) => {
                    let changed = engine.last_pause_reason != reason;
                    tray_paused_flag.store(reason.is_paused(), Ordering::Relaxed);
                    engine.apply_pause_state(reason);

                    if ui_window.is_visible()
                        && (changed || last_telemetry_push.elapsed() >= Duration::from_millis(650))
                    {
                        last_telemetry_push = Instant::now();
                        push_telemetry(&engine, &config, &ui_webview);
                    }
                }
                AppEvent::Tray(cmd) => match cmd {
                    TrayCommand::ShowWindow => {
                        ui_window.set_visible(true);
                        ui_window.set_minimized(false);
                        ui_window.set_focus();
                        set_ui_active(&ui_webview, true);
                        push_full_state(&engine, &config, &ui_webview, &community);
                    }
                    TrayCommand::TogglePause => {
                        let mut c = config.lock().unwrap();
                        c.paused_manually = !c.paused_manually;
                        save_config(&c);
                        drop(c);
                        push_telemetry(&engine, &config, &ui_webview);
                    }
                    TrayCommand::ToggleMute => {
                        toggle_mute(&config, &engine, &tray_muted_flag);
                        push_full_state(&engine, &config, &ui_webview, &community);
                    }
                    TrayCommand::NextWallpaper => {
                        cycle_next_wallpaper(&config, &mut engine, &ui_webview, &community);
                    }
                    TrayCommand::Quit => {
                        restore_desktop_wallpaper();
                        *control_flow = ControlFlow::Exit;
                    }
                },
                AppEvent::Ipc(raw) => {
                    if let Ok(cmd) = serde_json::from_str::<IpcCommand>(&raw) {
                        match cmd {
                            IpcCommand::Ready => {
                                push_full_state(&engine, &config, &ui_webview, &community);
                                // Mostra a aba Steam so se o usuario tem wallpapers do Workshop no PC.
                                let c2 = ctx.clone();
                                std::thread::spawn(move || {
                                    let n = online::steam_scan(&c2).len();
                                    (c2.emit)(Emit::Js(format!("window.__HYSPERWAL_STEAM_PRESENT&&window.__HYSPERWAL_STEAM_PRESENT({n});")));
                                });
                            }
                            IpcCommand::Drag => {
                                let _ = ui_window.drag_window();
                            }
                            IpcCommand::Minimize => {
                                ui_window.set_minimized(true);
                                set_ui_active(&ui_webview, false);
                            }
                            IpcCommand::Maximize => {
                                let next = !ui_window.is_maximized();
                                ui_window.set_maximized(next);
                                apply_round_region(&ui_window, round_window);
                                let _ = ui_webview.evaluate_script(&format!(
                                    "window.__HYSPERWAL_MAXIMIZED && window.__HYSPERWAL_MAXIMIZED({});",
                                    next
                                ));
                            }
                            IpcCommand::Close => {
                                let min_to_tray =
                                    config.lock().unwrap().system.minimize_to_tray_on_close;
                                if min_to_tray {
                                    ui_window.set_visible(false);
                                    set_ui_active(&ui_webview, false);
                                } else {
                                    restore_desktop_wallpaper();
                                    *control_flow = ControlFlow::Exit;
                                }
                            }
                            IpcCommand::TogglePause => {
                                {
                                    let mut c = config.lock().unwrap();
                                    c.paused_manually = !c.paused_manually;
                                    save_config(&c);
                                }
                                let (manual_paused, perf, mon_idx) = {
                                    let c = config.lock().unwrap();
                                    (c.paused_manually, c.performance.clone(), c.visual.monitor_index)
                                };
                                let (abs_rect, _) = resolve_target_rect(mon_idx);
                                let reason = evaluate_pause_reason(manual_paused, &perf, abs_rect);
                                engine.apply_pause_state(reason.clone());
                                tray_paused_flag.store(reason.is_paused(), Ordering::Relaxed);
                                push_telemetry(&engine, &config, &ui_webview);
                            }
                            IpcCommand::ToggleMute => {
                                toggle_mute(&config, &engine, &tray_muted_flag);
                                push_full_state(&engine, &config, &ui_webview, &community);
                            }
                            IpcCommand::PickFiles => {
                                if let Some(paths) = rfd::FileDialog::new()
                                    .set_title("Escolher Mídias para Wallpaper")
                                    .add_filter(
                                        "Mídias Suportadas",
                                        &[
                                            "png", "jpg", "jpeg", "webp", "gif", "bmp", "mp4",
                                            "webm", "mkv", "mov", "m4v", "avi", "wmv", "html",
                                            "htm", "tiff", "tif", "ico", "tga", "svg", "qoi", "pnm", "ppm",
                                            "hdr", "dds",
                                        ],
                                    )
                                    .pick_files()
                                {
                                    import_paths_and_apply(
                                        &paths,
                                        &config,
                                        &mut engine,
                                        &ui_webview,
                                        &community,
                                    );
                                }
                            }
                            IpcCommand::SelectWallpaper { id } => {
                                let item_opt = {
                                    let mut c = config.lock().unwrap();
                                    c.active_wallpaper_id = Some(id.clone());
                                    c.paused_manually = false;
                                    save_config(&c);
                                    c.items.iter().find(|i| i.id == id).cloned()
                                };
                                if let Some(item) = item_opt {
                                    if !item.builtin {
                                        engine
                                            .stream
                                            .register_file(&item.id, PathBuf::from(&item.source));
                                    }
                                    engine.apply_wallpaper(&item);
                                }
                                push_full_state(&engine, &config, &ui_webview, &community);
                            }
                            IpcCommand::RemoveWallpaper { id } => {
                                let (next_active, removed_active) = {
                                    let mut c = config.lock().unwrap();
                                    let was_active = c.active_wallpaper_id.as_deref() == Some(&id);
                                    c.items.retain(|i| i.id != id || i.builtin);
                                    if was_active {
                                        c.active_wallpaper_id = c.items.first().map(|i| i.id.clone());
                                    }
                                    save_config(&c);
                                    (
                                        c.active_wallpaper_id
                                            .as_ref()
                                            .and_then(|aid| c.items.iter().find(|i| &i.id == aid))
                                            .cloned(),
                                        was_active,
                                    )
                                };
                                if removed_active {
                                    if let Some(item) = next_active {
                                        engine.apply_wallpaper(&item);
                                    }
                                }
                                push_full_state(&engine, &config, &ui_webview, &community);
                            }
                            IpcCommand::RevealFile { id } => {
                                let src = config
                                    .lock()
                                    .unwrap()
                                    .items
                                    .iter()
                                    .find(|i| i.id == id)
                                    .map(|i| i.source.clone());
                                if let Some(s) = src {
                                    win32::open_folder_and_select(std::path::Path::new(&s));
                                }
                            }
                            IpcCommand::SetShared { id, shared } => {
                                {
                                    let mut c = config.lock().unwrap();
                                    if let Some(it) = c.items.iter_mut().find(|i| i.id == id && !i.builtin) {
                                        it.shared = shared;
                                    }
                                    save_config(&c);
                                }
                                push_full_state(&engine, &config, &ui_webview, &community);
                            }
                            IpcCommand::UpdateVisual { visual } => {
                                let audio_only = {
                                    let mut c = config.lock().unwrap();
                                    let mut a = serde_json::to_value(&c.visual).unwrap_or_default();
                                    let mut b = serde_json::to_value(&visual).unwrap_or_default();
                                    for v in [&mut a, &mut b] {
                                        if let Some(o) = v.as_object_mut() {
                                            o.remove("volume");
                                            o.remove("muted");
                                        }
                                    }
                                    c.visual = visual;
                                    save_config(&c);
                                    a == b
                                };
                                tray_muted_flag.store(config.lock().unwrap().visual.muted, Ordering::Relaxed);
                                if audio_only {
                                    engine.refresh_audio();
                                } else {
                                    engine.update_visual_or_reload();
                                }
                            }
                            IpcCommand::UpdatePerformance { performance } => {
                                {
                                    let mut c = config.lock().unwrap();
                                    c.performance = performance;
                                    save_config(&c);
                                }
                                // Ligou o automatico (ou mexeu em algo com ele ligado): recalcula.
                                apply_auto_if_enabled(&config);
                                let (fps, speed) = {
                                    let c = config.lock().unwrap();
                                    (c.performance.max_fps, c.visual.playback_speed)
                                };
                                engine.native_host.set_perf(fps, speed);
                                engine.update_visual_or_reload();
                                push_full_state(&engine, &config, &ui_webview, &community);
                            }
                            IpcCommand::UpdateSystem { system } => {
                                set_windows_autostart(system.start_with_windows);
                                let share = system.share_community_live;
                                {
                                    let mut c = config.lock().unwrap();
                                    c.system = system;
                                    save_config(&c);
                                }
                                community.set_sharing(share, config.clone());
                                push_full_state(&engine, &config, &ui_webview, &community);
                            }
                            IpcCommand::SourceTest { url, header_name, header_value } => {
                                sources::spawn_test(ctx.clone(), url, header_name, header_value);
                            }
                            IpcCommand::SourceAdd { name, url, header_name, header_value } => {
                                sources::spawn_add(ctx.clone(), name, url, header_name, header_value);
                            }
                            IpcCommand::SourceRemove { id } => {
                                sources::remove(&config, &id);
                                push_full_state(&engine, &config, &ui_webview, &community);
                            }
                            IpcCommand::SourceSearch { id, query, page } => {
                                let src = config.lock().unwrap().system.sources.iter().find(|s| s.id == id).cloned();
                                if let Some(src) = src {
                                    sources::spawn_search(ctx.clone(), src, query, page);
                                }
                            }
                            IpcCommand::OpenUrl { url } => {
                                if win32::is_allowed_link(&url) {
                                    win32::shell_open(&url);
                                }
                            }
                            IpcCommand::OpenLibraryFolder => {
                                let dir = config::library_dir();
                                let _ = std::fs::create_dir_all(&dir);
                                win32::shell_open(&dir.to_string_lossy());
                            }
                            IpcCommand::UpdateWidgets { enabled, widgets } => {
                                let (uses_image, mode_flipped) = {
                                    let mut c = config.lock().unwrap();
                                    let before = c.widgets_enabled && !c.widgets.is_empty();
                                    c.widgets_enabled = enabled;
                                    c.widgets = widgets.into_iter().take(12).collect();
                                    let after = c.widgets_enabled && !c.widgets.is_empty();
                                    save_config(&c);
                                    let img = c.active_wallpaper_id.as_ref().and_then(|id| c.items.iter().find(|i| &i.id == id))
                                        .map_or(false, |i| matches!(i.kind, MediaKind::Image | MediaKind::AnimatedImage));
                                    (img, before != after)
                                };
                                // So recarrega a pagina quando o modo (com/sem widgets) muda; edicoes
                                // normais atualizam no lugar, sem piscar.
                                if uses_image && mode_flipped { engine.reapply_active(); } else { engine.apply_widgets(); }
                                push_full_state(&engine, &config, &ui_webview, &community);
                            }
                            IpcCommand::LinkImport { url } => {
                                tools::spawn_link_import(ctx.clone(), url);
                            }
                            IpcCommand::EnhanceImage { id, strength } => {
                                tools::spawn_enhance(ctx.clone(), id, strength);
                            }
                            IpcCommand::WidgetPickImage { id } => {
                                if let Some(p) = rfd::FileDialog::new()
                                    .set_title("Imagem do widget")
                                    .add_filter("Imagens", &["png", "jpg", "jpeg", "webp", "gif", "bmp"])
                                    .pick_file()
                                {
                                    let js = format!(
                                        "window.__HYSPERWAL_WIDGET_IMAGE&&window.__HYSPERWAL_WIDGET_IMAGE({},{});",
                                        serde_json::to_string(&id).unwrap_or_default(),
                                        serde_json::to_string(&p.to_string_lossy()).unwrap_or_default()
                                    );
                                    let _ = ui_webview.evaluate_script(&js);
                                }
                            }
                            IpcCommand::SupabaseSearch { query, page, request_id, category, resolution, ratio } => {
                                let params = supabase::SearchParams {
                                    query,
                                    page,
                                    category,
                                    resolution,
                                    ratio,
                                    request_id,
                                };
                                supabase::spawn_search(ctx.clone(), params);
                            }
                            IpcCommand::ToggleFavorite { id } => {
                                {
                                    let mut c = config.lock().unwrap();
                                    if let Some(it) = c.items.iter_mut().find(|i| i.id == id) {
                                        it.favorite = !it.favorite;
                                    }
                                    save_config(&c);
                                }
                                push_full_state(&engine, &config, &ui_webview, &community);
                            }
                            IpcCommand::SetWindowsWallpaper { id } => {
                                let path = {
                                    let c = config.lock().unwrap();
                                    c.items.iter().find(|i| i.id == id && !i.builtin && matches!(i.kind, MediaKind::Image)).map(|i| i.source.clone())
                                };
                                let msg = match path {
                                    Some(p) if win32::set_windows_wallpaper(&p) => "Definido como papel de parede do Windows",
                                    Some(_) => "Nao consegui definir o papel de parede do Windows",
                                    None => "So imagens podem virar papel de parede estatico do Windows",
                                };
                                let _ = ui_webview.evaluate_script(&format!("window.__HYSPERWAL_TOAST && window.__HYSPERWAL_TOAST('{msg}');"));
                            }
                            IpcCommand::OnlineDownload { provider, entry } => {
                                online::spawn_download(ctx.clone(), provider, entry);
                            }
                            IpcCommand::SupabaseDownload { id } => {
                                supabase::spawn_download(ctx.clone(), id);
                            }
                            IpcCommand::SteamScan => {
                                let list = online::steam_scan(&ctx);
                                let json = serde_json::to_string(&list).unwrap_or_else(|_| "[]".into());
                                let _ = ui_webview.evaluate_script(&format!(
                                    "window.__HYSPERWAL_STEAM && window.__HYSPERWAL_STEAM({});",
                                    json
                                ));
                            }
                            IpcCommand::SteamImport { ids } => {
                                let n = online::steam_import(&ctx, &ids);
                                let _ = ui_webview.evaluate_script(&format!(
                                    "window.__HYSPERWAL_TOAST && window.__HYSPERWAL_TOAST('{} wallpaper(s) importado(s) da Steam');",
                                    n
                                ));
                                push_full_state(&engine, &config, &ui_webview, &community);
                            }
                            IpcCommand::CommunityRefresh => {
                                let manual = config.lock().unwrap().system.community_peers.clone();
                                community::spawn_refresh(ctx.clone(), community.local_address(), manual);
                            }
                            IpcCommand::CommunityConnect { addr } => {
                                let ok = addr.len() <= 60
                                    && addr.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == ':' || c == '-')
                                    && addr.contains(':');
                                if ok {
                                    let manual = {
                                        let mut c = config.lock().unwrap();
                                        if !c.system.community_peers.contains(&addr) {
                                            c.system.community_peers.push(addr.clone());
                                            save_config(&c);
                                        }
                                        c.system.community_peers.clone()
                                    };
                                    community::spawn_refresh(ctx.clone(), community.local_address(), manual);
                                    push_full_state(&engine, &config, &ui_webview, &community);
                                }
                            }
                            IpcCommand::CommunityDownload { addr, nick, item } => {
                                community::spawn_download(ctx.clone(), addr, nick, item);
                            }
                            IpcCommand::RestoreDesktop => {
                                engine.clear_wallpaper();
                                {
                                    let mut c = config.lock().unwrap();
                                    c.active_wallpaper_id = None;
                                    save_config(&c);
                                }
                                restore_desktop_wallpaper();
                                push_full_state(&engine, &config, &ui_webview, &community);
                            }
                            IpcCommand::QuitApp => {
                                restore_desktop_wallpaper();
                                *control_flow = ControlFlow::Exit;
                            }
                        }
                    }
                }
            },
            _ => {}
        }
    });
}

fn toggle_mute(config: &Arc<Mutex<AppConfig>>, engine: &WallpaperEngine, tray_flag: &Arc<AtomicBool>) {
    let muted = {
        let mut c = config.lock().unwrap();
        c.visual.muted = !c.visual.muted;
        save_config(&c);
        c.visual.muted
    };
    tray_flag.store(muted, Ordering::Relaxed);
    engine.refresh_audio();
}

fn import_paths_and_apply(
    paths: &[PathBuf],
    config: &Arc<Mutex<AppConfig>>,
    engine: &mut WallpaperEngine,
    ui_webview: &wry::WebView,
    community: &Community,
) {
    let mut first_new: Option<config::WallpaperItem> = None;
    // formatos extras (SVG, QOI, PNM, HDR, DDS) viram PNG na biblioteca
    let converted: Vec<PathBuf> = paths
        .iter()
        .filter_map(|p| if tools::needs_conversion(p) { tools::convert_to_png(p).ok() } else { Some(p.clone()) })
        .collect();
    let paths = &converted[..];
    {
        let mut c = config.lock().unwrap();
        for p in paths {
            if let Some(item) = create_item_from_path(p) {
                if !c.items.iter().any(|existing| existing.source == item.source) {
                    engine
                        .stream
                        .register_file(&item.id, PathBuf::from(&item.source));
                    if first_new.is_none() {
                        first_new = Some(item.clone());
                    }
                    c.items.push(item);
                } else if first_new.is_none() {
                    if let Some(existing) = c.items.iter().find(|e| e.source == item.source) {
                        first_new = Some(existing.clone());
                    }
                }
            }
        }
        if let Some(ref item) = first_new {
            c.active_wallpaper_id = Some(item.id.clone());
            c.paused_manually = false;
        }
        save_config(&c);
    }

    if let Some(item) = first_new {
        engine.apply_wallpaper(&item);
    }
    push_full_state(engine, config, ui_webview, community);
}

fn cycle_next_wallpaper(
    config: &Arc<Mutex<AppConfig>>,
    engine: &mut WallpaperEngine,
    ui_webview: &wry::WebView,
    community: &Community,
) {
    let next_item = {
        let mut c = config.lock().unwrap();
        if c.items.is_empty() {
            None
        } else {
            let idx = c
                .active_wallpaper_id
                .as_ref()
                .and_then(|id| c.items.iter().position(|i| &i.id == id))
                .map(|p| (p + 1) % c.items.len())
                .unwrap_or(0);
            let item = c.items[idx].clone();
            c.active_wallpaper_id = Some(item.id.clone());
            save_config(&c);
            Some(item)
        }
    };
    if let Some(item) = next_item {
        engine.apply_wallpaper(&item);
        push_full_state(engine, config, ui_webview, community);
    }
}

fn build_telemetry(engine: &WallpaperEngine, config: &Arc<Mutex<AppConfig>>) -> TelemetryPayload {
    let (max_fps, muted) = {
        let c = config.lock().unwrap();
        (c.performance.max_fps, c.visual.muted)
    };
    TelemetryPayload {
        status_label: engine.last_pause_reason.as_pt_label().to_string(),
        is_paused: engine.last_pause_reason.is_paused(),
        fps: engine.current_fps_estimate(max_fps),
        ram_mb: current_process_ram_mb(),
        backend: engine.active_backend.label().to_string(),
        muted,
    }
}

fn push_telemetry(
    engine: &WallpaperEngine,
    config: &Arc<Mutex<AppConfig>>,
    ui_webview: &wry::WebView,
) {
    let t = build_telemetry(engine, config);
    if let Ok(json) = serde_json::to_string(&t) {
        let _ = ui_webview.evaluate_script(&format!(
            "window.__HYSPERWAL_TELEMETRY && window.__HYSPERWAL_TELEMETRY({});",
            json
        ));
    }
}

fn push_full_state(
    engine: &WallpaperEngine,
    config: &Arc<Mutex<AppConfig>>,
    ui_webview: &wry::WebView,
    community: &Community,
) {
    let cfg = config.lock().unwrap().clone();
    let payload = FullStatePayload {
        config: cfg,
        monitors: enumerate_monitors(),
        stream_port: engine.stream.port,
        telemetry: build_telemetry(engine, config),
        hardware: detect_hardware_profile(),
        community_address: community.local_address(),
        library_path: config::library_dir().to_string_lossy().to_string(),
    };
    if let Ok(json) = serde_json::to_string(&payload) {
        let _ = ui_webview.evaluate_script(&format!(
            "window.__HYSPERWAL_STATE && window.__HYSPERWAL_STATE({});",
            json
        ));
    }
}
