use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tao::event_loop::EventLoopProxy;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, GetCursorPos, GetMessageW, LoadImageW, MF_SEPARATOR, MF_STRING, MSG,
    PostQuitMessage, RegisterClassW, SetForegroundWindow, TPM_BOTTOMALIGN, TPM_LEFTALIGN,
    TrackPopupMenu, TranslateMessage, WINDOW_EX_STYLE, WM_APP, WM_COMMAND, WM_DESTROY,
    WM_LBUTTONDBLCLK, WM_RBUTTONUP, WNDCLASSW, WS_OVERLAPPED, IMAGE_ICON, LR_DEFAULTSIZE,
    LR_SHARED,
};
use windows::core::{PCWSTR, w};

#[derive(Debug, Clone)]
pub enum TrayCommand {
    ShowWindow,
    TogglePause,
    NextWallpaper,
    ToggleMute,
    Quit,
}

const WM_TRAYICON: u32 = WM_APP + 101;
const CMD_SHOW: usize = 1001;
const CMD_PAUSE: usize = 1002;
const CMD_NEXT: usize = 1003;
const CMD_QUIT: usize = 1004;
const CMD_MUTE: usize = 1005;

struct TrayState<F: Fn(TrayCommand) + Send + Sync + 'static> {
    callback: Arc<F>,
    is_paused: Arc<AtomicBool>,
    is_muted: Arc<AtomicBool>,
}

pub struct TrayHandle {
    hwnd_raw: isize,
}

impl Drop for TrayHandle {
    fn drop(&mut self) {
        if self.hwnd_raw != 0 {
            unsafe {
                let hwnd = HWND(self.hwnd_raw as *mut _);
                let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                    Some(hwnd),
                    windows::Win32::UI::WindowsAndMessaging::WM_CLOSE,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }
}

pub fn spawn_tray<T, F>(
    proxy: EventLoopProxy<T>,
    map_event: F,
    is_paused: Arc<AtomicBool>,
    is_muted: Arc<AtomicBool>,
) -> TrayHandle
where
    T: Send + 'static,
    F: Fn(TrayCommand) -> T + Send + Sync + 'static,
{
    let (tx, rx) = std::sync::mpsc::sync_channel::<isize>(1);
    let callback = Arc::new(move |cmd: TrayCommand| {
        let ev = map_event(cmd);
        let _ = proxy.send_event(ev);
    });

    std::thread::Builder::new()
        .name("hysperwal-tray".into())
        .spawn(move || unsafe {
            let hinstance = GetModuleHandleW(None).unwrap_or_default();
            let class_name = w!("HysperwalTrayClass");

            let wc = WNDCLASSW {
                lpfnWndProc: Some(tray_wnd_proc::<Box<dyn Fn(TrayCommand) + Send + Sync>>),
                hInstance: hinstance.into(),
                lpszClassName: class_name,
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);

            let boxed_cb: Box<dyn Fn(TrayCommand) + Send + Sync> = Box::new(move |c| callback(c));
            let state = Box::new(TrayState {
                callback: Arc::new(boxed_cb),
                is_paused,
                is_muted,
            });
            let state_ptr = Box::into_raw(state);

            let hwnd = match CreateWindowExW(
                WINDOW_EX_STYLE(0),
                class_name,
                w!("HysperwalTray"),
                WS_OVERLAPPED,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(hinstance.into()),
                Some(state_ptr as *const _),
            ) {
                Ok(h) => h,
                Err(_) => {
                    drop(Box::from_raw(state_ptr));
                    let _ = tx.send(0);
                    return;
                }
            };

            windows::Win32::UI::WindowsAndMessaging::SetWindowLongPtrW(
                hwnd,
                windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
                state_ptr as isize,
            );

            let icon_handle = LoadImageW(
                Some(hinstance.into()),
                PCWSTR(1 as *const u16),
                IMAGE_ICON,
                0,
                0,
                LR_DEFAULTSIZE | LR_SHARED,
            )
            .ok();

            let mut nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: hwnd,
                uID: 1,
                uFlags: NIF_MESSAGE | NIF_TIP | if icon_handle.is_some() { NIF_ICON } else { windows::Win32::UI::Shell::NOTIFY_ICON_DATA_FLAGS(0) },
                uCallbackMessage: WM_TRAYICON,
                ..Default::default()
            };
            if let Some(ic) = icon_handle {
                nid.hIcon = windows::Win32::UI::WindowsAndMessaging::HICON(ic.0);
            }
            let tip = crate::win32::to_wide("Hysperwal - Papel de Parede");
            let len = tip.len().min(nid.szTip.len());
            nid.szTip[..len].copy_from_slice(&tip[..len]);

            let _ = Shell_NotifyIconW(NIM_ADD, &nid);
            let _ = tx.send(hwnd.0 as isize);

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            drop(Box::from_raw(state_ptr));
        })
        .expect("Failed to spawn tray thread");

    let hwnd_raw = rx.recv().unwrap_or(0);
    TrayHandle { hwnd_raw }
}

unsafe extern "system" fn tray_wnd_proc<F: Fn(TrayCommand) + Send + Sync + 'static>(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
        hwnd,
        windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
    ) as *const TrayState<F>;

    match msg {
        WM_TRAYICON => {
            let ev = lparam.0 as u32;
            if ev == WM_LBUTTONDBLCLK {
                if !ptr.is_null() {
                    ((*ptr).callback)(TrayCommand::ShowWindow);
                }
            } else if ev == WM_RBUTTONUP {
                if !ptr.is_null() {
                    let st = &*ptr;
                    if let Ok(menu) = CreatePopupMenu() {
                        let paused = st.is_paused.load(Ordering::Relaxed);
                        let _ = AppendMenuW(menu, MF_STRING, CMD_SHOW, w!("Abrir Hysperwal"));
                        let pause_lbl = if paused {
                            w!("Retomar Wallpaper")
                        } else {
                            w!("Pausar Wallpaper")
                        };
                        let _ = AppendMenuW(menu, MF_STRING, CMD_PAUSE, pause_lbl);
                        let _ = AppendMenuW(menu, MF_STRING, CMD_NEXT, w!("Próximo Wallpaper"));
                        let mute_lbl = if st.is_muted.load(Ordering::Relaxed) {
                            w!("Ativar som")
                        } else {
                            w!("Silenciar som")
                        };
                        let _ = AppendMenuW(menu, MF_STRING, CMD_MUTE, mute_lbl);
                        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
                        let _ = AppendMenuW(menu, MF_STRING, CMD_QUIT, w!("Sair do Hysperwal"));

                        let mut pt = POINT::default();
                        let _ = GetCursorPos(&mut pt);
                        let _ = SetForegroundWindow(hwnd);
                        let _ = TrackPopupMenu(
                            menu,
                            TPM_BOTTOMALIGN | TPM_LEFTALIGN,
                            pt.x,
                            pt.y,
                            None,
                            hwnd,
                            None,
                        );
                        let _ = DestroyMenu(menu);
                    }
                }
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            if !ptr.is_null() {
                let st = &*ptr;
                match wparam.0 & 0xFFFF {
                    CMD_SHOW => (st.callback)(TrayCommand::ShowWindow),
                    CMD_PAUSE => (st.callback)(TrayCommand::TogglePause),
                    CMD_NEXT => (st.callback)(TrayCommand::NextWallpaper),
                    CMD_MUTE => (st.callback)(TrayCommand::ToggleMute),
                    CMD_QUIT => (st.callback)(TrayCommand::Quit),
                    _ => {}
                }
            }
            LRESULT(0)
        }
        windows::Win32::UI::WindowsAndMessaging::WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
