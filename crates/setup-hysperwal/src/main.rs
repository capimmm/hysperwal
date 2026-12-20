#![windows_subsystem = "windows"]

use flate2::read::ZlibDecoder;
use serde::Deserialize;
use std::env;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::Read;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::WindowBuilder;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize, IPersistFile,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_WRITE, REG_DWORD, REG_SZ, RegCloseKey, RegCreateKeyExW,
    RegDeleteKeyW, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW,
};
use windows::Win32::UI::Shell::{IShellLinkW, ShellExecuteW, ShellLink};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{Interface, PCWSTR, w};
use wry::WebViewBuilder;

static PAYLOAD_ZLIB: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/hysperwal.exe.zlib"));

const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Debug, Clone)]
enum SetupEvent {
    Ipc(String),
    Progress(u8, String, bool, bool),
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum SetupCmd {
    Ready,
    Drag,
    Minimize,
    Close,
    Browse,
    Install {
        desktop_shortcut: bool,
        startmenu_shortcut: bool,
        autostart: bool,
        launch_after: bool,
    },
    LaunchAndExit,
    OpenUrl { url: String },
    Uninstall { delete_data: bool },
}

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

fn default_install_dir() -> PathBuf {
    if let Ok(local) = env::var("LOCALAPPDATA") {
        PathBuf::from(local).join("Hysperwal")
    } else {
        PathBuf::from("C:\\Hysperwal")
    }
}

fn desktop_dir() -> Option<PathBuf> {
    env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("Desktop"))
}

fn startmenu_dir() -> Option<PathBuf> {
    env::var_os("APPDATA")
        .map(|p| PathBuf::from(p).join("Microsoft\\Windows\\Start Menu\\Programs"))
}

fn create_shortcut(target_exe: &Path, shortcut_path: &Path, description: &str) -> Result<(), String> {
    if let Some(parent) = shortcut_path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| format!("CoCreateInstance ShellLink: {e}"))?;

        let target_w = to_wide(&target_exe.to_string_lossy());
        let work_w = to_wide(
            &target_exe
                .parent()
                .unwrap_or_else(|| Path::new("."))
                .to_string_lossy(),
        );
        let desc_w = to_wide(description);
        let sc_w = to_wide(&shortcut_path.to_string_lossy());

        link.SetPath(PCWSTR(target_w.as_ptr()))
            .map_err(|e| e.to_string())?;
        link.SetWorkingDirectory(PCWSTR(work_w.as_ptr()))
            .map_err(|e| e.to_string())?;
        link.SetDescription(PCWSTR(desc_w.as_ptr()))
            .map_err(|e| e.to_string())?;
        link.SetIconLocation(PCWSTR(target_w.as_ptr()), 0)
            .map_err(|e| e.to_string())?;

        let persist: IPersistFile = link.cast().map_err(|e| e.to_string())?;
        persist
            .Save(PCWSTR(sc_w.as_ptr()), true)
            .map_err(|e| format!("Save shortcut: {e}"))?;

        CoUninitialize();
    }
    Ok(())
}

fn write_reg_sz(hkey: HKEY, name: &str, value: &str) {
    let nw = to_wide(name);
    let vw = to_wide(value);
    unsafe {
        let bytes = std::slice::from_raw_parts(vw.as_ptr() as *const u8, vw.len() * 2);
        let _ = RegSetValueExW(hkey, PCWSTR(nw.as_ptr()), Some(0), REG_SZ, Some(bytes));
    }
}

fn write_reg_dword(hkey: HKEY, name: &str, value: u32) {
    let nw = to_wide(name);
    let bytes = value.to_le_bytes();
    unsafe {
        let _ = RegSetValueExW(hkey, PCWSTR(nw.as_ptr()), Some(0), REG_DWORD, Some(&bytes));
    }
}

fn register_uninstall_entry(install_dir: &Path, exe_path: &Path, uninstall_exe: &Path, size_kb: u32) {
    let subkey = to_wide("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Hysperwal");
    unsafe {
        let mut hkey = HKEY::default();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            Some(0),
            None,
            windows::Win32::System::Registry::REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        )
        .is_ok()
        {
            write_reg_sz(hkey, "DisplayName", "Hysperwal");
            write_reg_sz(hkey, "DisplayVersion", "1.3.0");
            write_reg_sz(hkey, "URLInfoAbout", "https://www.hysperwal.com");
            write_reg_sz(hkey, "HelpLink", "https://www.hysperwal.com");
            write_reg_sz(hkey, "Publisher", "Hysperwal");
            write_reg_sz(hkey, "InstallLocation", &install_dir.to_string_lossy());
            write_reg_sz(hkey, "DisplayIcon", &exe_path.to_string_lossy());
            write_reg_sz(
                hkey,
                "UninstallString",
                &format!("\"{}\" --uninstall", uninstall_exe.display()),
            );
            write_reg_dword(hkey, "EstimatedSize", size_kb);
            write_reg_dword(hkey, "NoModify", 1);
            write_reg_dword(hkey, "NoRepair", 1);
            let _ = RegCloseKey(hkey);
        }
    }
}

fn set_autostart(exe_path: &Path, enabled: bool) {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run"),
            Some(0),
            KEY_WRITE,
            &mut hkey,
        )
        .is_ok()
        {
            if enabled {
                write_reg_sz(
                    hkey,
                    "Hysperwal",
                    &format!("\"{}\" --minimized", exe_path.display()),
                );
            } else {
                let _ = RegDeleteValueW(hkey, w!("Hysperwal"));
            }
            let _ = RegCloseKey(hkey);
        }
    }
}

fn open_allowed_link(url: &str) {
    let ok = url.starts_with("https://www.hysperwal.com/") && !url.bytes().any(|b| b <= 0x20 || b == b'"');
    if ok {
        let t = to_wide(url);
        unsafe {
            ShellExecuteW(None, w!("open"), PCWSTR(t.as_ptr()), None, None, SW_SHOWNORMAL);
        }
    }
}

fn data_dir() -> Option<PathBuf> {
    env::var_os("APPDATA").map(|p| PathBuf::from(p).join("Hysperwal"))
}

fn delete_reg_value(subkey: &str, name: &str) {
    let sk = to_wide(subkey);
    let nm = to_wide(name);
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sk.as_ptr()), Some(0), KEY_WRITE, &mut hkey).is_ok() {
            let _ = RegDeleteValueW(hkey, PCWSTR(nm.as_ptr()));
            let _ = RegCloseKey(hkey);
        }
    }
}

/// Remove restos da versao antiga (CapimmWallpaper) para nao ficar duplicado no Windows.
fn cleanup_legacy() {
    delete_reg_value("Software\\Microsoft\\Windows\\CurrentVersion\\Run", "CapimmWallpaper");
    let old = to_wide("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\CapimmWallpaper");
    unsafe {
        let _ = RegDeleteKeyW(HKEY_CURRENT_USER, PCWSTR(old.as_ptr()));
    }
    if let Some(d) = desktop_dir() {
        let _ = fs::remove_file(d.join("CapimmWallpaper.lnk"));
    }
    if let Some(sm) = startmenu_dir() {
        let _ = fs::remove_file(sm.join("CapimmWallpaper.lnk"));
    }
}

fn stop_running_app() {
    let _ = Command::new("taskkill")
        .args(["/IM", "hysperwal.exe", "/F"])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    std::thread::sleep(std::time::Duration::from_millis(250));
}

fn perform_install(
    install_dir: &Path,
    desktop_sc: bool,
    startmenu_sc: bool,
    autostart: bool,
    progress: impl Fn(u8, &str),
) -> Result<PathBuf, String> {
    if PAYLOAD_ZLIB.is_empty() {
        return Err("Payload de hysperwal.exe não embutido nesta build.".into());
    }

    let upgrading = install_dir.join("hysperwal.exe").exists();
    progress(10, if upgrading { "Atualizando: fechando o Hysperwal em execução..." } else { "Preparando a instalação..." });
    stop_running_app();
    progress(20, "Removendo restos de versões antigas...");
    cleanup_legacy();

    progress(35, "Criando pasta de instalação...");
    fs::create_dir_all(install_dir).map_err(|e| format!("Falha ao criar pasta: {e}"))?;

    progress(55, "Extraindo Hysperwal nativo...");
    let exe_path = install_dir.join("hysperwal.exe");
    let mut decoder = ZlibDecoder::new(PAYLOAD_ZLIB);
    let mut raw_exe = Vec::new();
    decoder
        .read_to_end(&mut raw_exe)
        .map_err(|e| format!("Falha ao descompactar executável: {e}"))?;
    {
        let mut f = File::create(&exe_path).map_err(|e| format!("Falha ao gravar EXE: {e}"))?;
        std::io::Write::write_all(&mut f, &raw_exe)
            .map_err(|e| format!("Falha ao escrever EXE: {e}"))?;
    }

    // Copia o instalador como desinstalador (o Windows chama este arquivo em "Aplicativos").
    progress(68, "Preparando o desinstalador...");
    let uninstall_exe = install_dir.join("uninstall.exe");
    if let Ok(me) = env::current_exe() {
        if me != uninstall_exe {
            let _ = fs::copy(&me, &uninstall_exe);
        }
    }

    progress(75, "Criando atalhos no Windows...");
    if desktop_sc {
        if let Some(d) = desktop_dir() {
            let _ = create_shortcut(
                &exe_path,
                &d.join("Hysperwal.lnk"),
                "Hysperwal - Papeis de Parede",
            );
        }
    }
    if startmenu_sc {
        if let Some(sm) = startmenu_dir() {
            let _ = create_shortcut(
                &exe_path,
                &sm.join("Hysperwal.lnk"),
                "Hysperwal - Papeis de Parede",
            );
        }
    }

    progress(90, "Registrando aplicativo no Windows 10...");
    let size_kb = (raw_exe.len() / 1024) as u32;
    register_uninstall_entry(install_dir, &exe_path, &uninstall_exe, size_kb);
    set_autostart(&exe_path, autostart);

    progress(100, "Hysperwal instalado com sucesso!");
    Ok(exe_path)
}

fn perform_uninstall(delete_data: bool, progress: impl Fn(u8, &str)) -> Result<(), String> {
    progress(10, "Fechando o Hysperwal...");
    stop_running_app();

    progress(30, "Removendo atalhos...");
    if let Some(d) = desktop_dir() {
        let _ = fs::remove_file(d.join("Hysperwal.lnk"));
    }
    if let Some(sm) = startmenu_dir() {
        let _ = fs::remove_file(sm.join("Hysperwal.lnk"));
    }

    progress(50, "Removendo da inicialização e do registro do Windows...");
    delete_reg_value("Software\\Microsoft\\Windows\\CurrentVersion\\Run", "Hysperwal");
    let uninst = to_wide("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Hysperwal");
    unsafe {
        let _ = RegDeleteKeyW(HKEY_CURRENT_USER, PCWSTR(uninst.as_ptr()));
    }

    if delete_data {
        progress(70, "Apagando seus dados (configurações e wallpapers baixados)...");
        if let Some(d) = data_dir() {
            let _ = fs::remove_dir_all(d);
        }
    }

    progress(88, "Removendo os arquivos do programa...");
    // O desinstalador esta dentro da pasta: apaga depois que este processo terminar.
    let dir = env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .filter(|p| p.join("hysperwal.exe").exists() || p.join("uninstall.exe").exists())
        .unwrap_or_else(default_install_dir);
    let _ = fs::remove_file(dir.join("hysperwal.exe"));
    // Sem cmd/ping: uma copia temporaria deste programa apaga a pasta quando este processo terminar.
    if let Ok(me) = env::current_exe() {
        let tmp = env::temp_dir().join(format!("hysperwal-uninst-{}.exe", std::process::id()));
        if fs::copy(&me, &tmp).is_ok() {
            let _ = Command::new(&tmp)
                .arg("--cleanup")
                .arg(dir.as_os_str())
                .creation_flags(CREATE_NO_WINDOW)
                .spawn();
        }
    }

    progress(100, if delete_data { "Hysperwal e seus dados foram removidos." } else { "Hysperwal removido. Seus dados foram mantidos." });
    Ok(())
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--cleanup") {
        if let Some(d) = args.get(i + 1) {
            let d = PathBuf::from(d);
            for _ in 0..60 {
                if !d.exists() || fs::remove_dir_all(&d).is_ok() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(250));
            }
        }
        return;
    }
    let uninstall_mode = args.iter().any(|a| a == "--uninstall");
    if uninstall_mode && args.iter().any(|a| a == "--silent") {
        let _ = perform_uninstall(false, |_, _| {});
        return;
    }
    if args.iter().any(|a| a.eq_ignore_ascii_case("/S")) {
        let dir = default_install_dir();
        if let Ok(exe) = perform_install(&dir, true, true, true, |_, _| {}) {
            let _ = Command::new(exe).spawn();
        }
        return;
    }

    let install_dir = Arc::new(Mutex::new(default_install_dir()));
    let installed_exe: Arc<Mutex<Option<PathBuf>>> = Arc::new(Mutex::new(None));

    let event_loop = EventLoopBuilder::<SetupEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let window = WindowBuilder::new()
        .with_title(if uninstall_mode { "Desinstalar Hysperwal" } else { "Instalar Hysperwal" })
        .with_decorations(true)
        .with_resizable(false)
        .with_maximizable(false)
        .with_inner_size(LogicalSize::new(640.0, 440.0))
        .build(&event_loop)
        .expect("Failed to create installer window");

    let ipc_proxy = proxy.clone();
    let html = include_str!("../../../assets/ui/installer.html")
        .replace("__LICENSE__", &include_str!("../../../assets/license.txt").replace("</script", "<\\/script"))
        .replace("__VER__", env!("CARGO_PKG_VERSION"));
    let webview = WebViewBuilder::new()
        .with_html(html)
        .with_background_color((20, 21, 26, 255))
        .with_ipc_handler(move |req| {
            let _ = ipc_proxy.send_event(SetupEvent::Ipc(req.body().to_string()));
        })
        .build(&window)
        .expect("Failed to create installer WebView2");

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;

        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(ev) => match ev {
                SetupEvent::Progress(pct, msg, done, err) => {
                    let msg_json = serde_json::to_string(&msg).unwrap_or_else(|_| "\"\"".into());
                    let _ = webview.evaluate_script(&format!(
                        "window.__SETUP_PROGRESS && window.__SETUP_PROGRESS({pct}, {msg_json}, {done}, {err});"
                    ));
                }
                SetupEvent::Ipc(raw) => {
                    if let Ok(cmd) = serde_json::from_str::<SetupCmd>(&raw) {
                        match cmd {
                            SetupCmd::Ready => {
                                let dir_str = install_dir.lock().unwrap().to_string_lossy().to_string();
                                let json = serde_json::to_string(&dir_str).unwrap();
                                let _ = webview.evaluate_script(&format!(
                                    "window.__SETUP_INIT && window.__SETUP_INIT({{ install_dir: {json}, mode: \"{}\" }});",
                                    if uninstall_mode { "uninstall" } else { "install" }
                                ));
                            }
                            SetupCmd::Drag => {
                                let _ = window.drag_window();
                            }
                            SetupCmd::Minimize => {
                                window.set_minimized(true);
                            }
                            SetupCmd::Close => {
                                *control_flow = ControlFlow::Exit;
                            }
                            SetupCmd::Browse => {
                                if let Some(folder) = rfd::FileDialog::new()
                                    .set_title("Escolher pasta de instalação")
                                    .pick_folder()
                                {
                                    let chosen = folder.join("Hysperwal");
                                    let s = chosen.to_string_lossy().to_string();
                                    *install_dir.lock().unwrap() = chosen;
                                    let json = serde_json::to_string(&s).unwrap();
                                    let _ = webview.evaluate_script(&format!(
                                        "window.__SETUP_PATH && window.__SETUP_PATH({json});"
                                    ));
                                }
                            }
                            SetupCmd::Install {
                                desktop_shortcut,
                                startmenu_shortcut,
                                autostart,
                                launch_after,
                            } => {
                                let dir = install_dir.lock().unwrap().clone();
                                let p_proxy = proxy.clone();
                                let exe_out = installed_exe.clone();
                                std::thread::spawn(move || {
                                    let res = perform_install(
                                        &dir,
                                        desktop_shortcut,
                                        startmenu_shortcut,
                                        autostart,
                                        |pct, msg| {
                                            let _ = p_proxy.send_event(SetupEvent::Progress(
                                                pct,
                                                msg.to_string(),
                                                false,
                                                false,
                                            ));
                                        },
                                    );
                                    match res {
                                        Ok(exe_path) => {
                                            *exe_out.lock().unwrap() = Some(exe_path.clone());
                                            let _ = p_proxy.send_event(SetupEvent::Progress(
                                                100,
                                                "Instalação concluída! Clique em Concluir para iniciar.".into(),
                                                true,
                                                false,
                                            ));
                                            if launch_after {
                                                let _ = Command::new(&exe_path).spawn();
                                            }
                                        }
                                        Err(e) => {
                                            let _ = p_proxy.send_event(SetupEvent::Progress(
                                                0,
                                                format!("Erro: {e}"),
                                                false,
                                                true,
                                            ));
                                        }
                                    }
                                });
                            }
                            SetupCmd::OpenUrl { url } => open_allowed_link(&url),
                            SetupCmd::Uninstall { delete_data } => {
                                let p_proxy = proxy.clone();
                                std::thread::spawn(move || {
                                    let res = perform_uninstall(delete_data, |pct, msg| {
                                        let _ = p_proxy.send_event(SetupEvent::Progress(pct, msg.to_string(), false, false));
                                    });
                                    let (msg, err) = match res {
                                        Ok(()) => ("Pronto! Pode fechar esta janela.".to_string(), false),
                                        Err(e) => (format!("Erro: {e}"), true),
                                    };
                                    let _ = p_proxy.send_event(SetupEvent::Progress(if err { 0 } else { 100 }, msg, !err, err));
                                });
                            }
                            SetupCmd::LaunchAndExit => {
                                if let Some(exe) = installed_exe.lock().unwrap().clone() {
                                    // Avoid spawning twice if already launched, single-instance guard focuses it anyway
                                    let _ = Command::new(exe).spawn();
                                }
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
