//! Janela "host" do wallpaper web (shaders / video / HTML).
//!
//! Antes isso era uma janela do `tao` que depois recebia `SetParent` + troca de estilo.
//! O `tao` reaplica os estilos da janela sempre que algo muda (por exemplo `set_visible`),
//! o que desfazia o `WS_CHILD` e deixava uma moldura clara de ~8px em volta da tela.
//!
//! Aqui a janela e criada diretamente como FILHA do WorkerW, com classe propria, fundo preto
//! e sem nenhuma moldura. Ninguem mexe nos estilos depois. O WebView2 e criado dentro dela
//! com `build_as_child` e redimensionado manualmente com `set_bounds`.

use raw_window_handle::{HandleError, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle};
use std::num::NonZeroIsize;
use std::path::PathBuf;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{BLACK_BRUSH, GetStockObject, HBRUSH};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, HWND_BOTTOM, IDC_ARROW, LoadCursorW, MA_NOACTIVATE,
    RegisterClassW, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SetWindowPos, ShowWindow, WINDOW_EX_STYLE,
    WM_ERASEBKGND, WM_MOUSEACTIVATE, WNDCLASSW, WS_CHILD, WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::w;
use windows_core_62::Interface as _;
use wry::dpi::{PhysicalPosition, PhysicalSize};
use wry::{Rect, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows};

/// Argumentos do WebView2 pensados para wallpaper:
///  - CalculateNativeWinOcclusion: o Chromium achava que a janela (atras dos icones) estava
///    "coberta" e reduzia a taxa de quadros. Era uma das causas das engasgadas.
///  - os flags de backgrounding impedem que o renderizador seja freado quando a janela
///    nao tem foco, que e o caso permanente de um wallpaper.
///  - autoplay liberado (precisa de som sem gesto do usuario).
const HOST_BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,CalculateNativeWinOcclusion \
--disable-background-timer-throttling --disable-renderer-backgrounding --disable-backgrounding-occluded-windows \
--autoplay-policy=no-user-gesture-required --enable-gpu-rasterization --ignore-gpu-blocklist";

struct RawHwnd(HWND);

impl HasWindowHandle for RawHwnd {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let nz = NonZeroIsize::new(self.0.0 as isize).ok_or(HandleError::Unavailable)?;
        let handle = Win32WindowHandle::new(nz);
        // SAFETY: o HWND vive enquanto o `WebHost` existir.
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Win32(handle)) })
    }
}

unsafe extern "system" fn host_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        // Wallpaper nunca deve roubar o foco.
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub struct WebHost {
    pub hwnd: HWND,
    pub webview: WebView,
    _ctx: WebContext,
}

impl WebHost {
    pub fn new(
        parent: Option<HWND>,
        rel: RECT,
        data_dir: PathBuf,
        on_page_load: impl Fn() + 'static,
    ) -> Result<Self, String> {
        let w_px = (rel.right - rel.left).max(64);
        let h_px = (rel.bottom - rel.top).max(64);

        let hwnd = unsafe {
            let hinst = GetModuleHandleW(None).map_err(|e| e.to_string())?;
            let cls = w!("HysperwalHostWnd");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(host_wnd_proc),
                hInstance: hinst.into(),
                lpszClassName: cls,
                hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);

            let (style, ex_style) = if parent.is_some() {
                (WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS, WINDOW_EX_STYLE(0))
            } else {
                // Sem WorkerW (muito raro): popup sem foco, escondido da barra de tarefas.
                (WS_POPUP | WS_CLIPCHILDREN, WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW)
            };

            CreateWindowExW(
                ex_style,
                cls,
                w!("HysperwalHost"),
                style,
                rel.left,
                rel.top,
                w_px,
                h_px,
                parent,
                None,
                Some(hinst.into()),
                None,
            )
            .map_err(|e| e.to_string())?
        };

        let holder = RawHwnd(hwnd);
        let mut ctx = WebContext::new(Some(data_dir));
        let webview = WebViewBuilder::new_with_web_context(&mut ctx)
            .with_url("about:blank")
            .with_autoplay(true)
            .with_additional_browser_args(HOST_BROWSER_ARGS)
            .with_background_color((0, 0, 0, 255))
            .with_bounds(Rect {
                position: PhysicalPosition::new(0, 0).into(),
                size: PhysicalSize::new(w_px as u32, h_px as u32).into(),
            })
            .with_on_page_load_handler(move |event, _url| {
                if matches!(event, wry::PageLoadEvent::Finished) {
                    on_page_load();
                }
            })
            .build_as_child(&holder)
            .map_err(|e| {
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
                e.to_string()
            })?;

        Ok(Self {
            hwnd,
            webview,
            _ctx: ctx,
        })
    }

    /// Posiciona a janela (coordenadas relativas ao WorkerW) e ajusta o WebView2 ao novo tamanho.
    pub fn place(&self, rel: RECT) {
        let w_px = (rel.right - rel.left).max(1);
        let h_px = (rel.bottom - rel.top).max(1);
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                Some(HWND_BOTTOM),
                rel.left,
                rel.top,
                w_px,
                h_px,
                SWP_NOACTIVATE,
            );
        }
        let _ = self.webview.set_bounds(Rect {
            position: PhysicalPosition::new(0, 0).into(),
            size: PhysicalSize::new(w_px as u32, h_px as u32).into(),
        });
    }

    pub fn show(&self, visible: bool) {
        unsafe {
            let _ = ShowWindow(self.hwnd, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
        }
        // Com o controller invisivel o Chromium para de renderizar de verdade (0% GPU).
        let _ = self.webview.set_visible(visible);
    }

    pub fn load_url(&self, url: &str) {
        let _ = self.webview.load_url(url);
    }

    pub fn eval(&self, js: &str) {
        let _ = self.webview.evaluate_script(js);
    }

    /// Silencia o WebView2 inteiro (cobre <video>, <audio> e WebAudio de wallpapers HTML).
    pub fn set_muted(&self, muted: bool) {
        let core = self.webview.webview();
        if let Ok(core8) = core.cast::<webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_8>() {
            unsafe {
                let _ = core8.SetIsMuted(muted);
            }
        }
    }
}

impl Drop for WebHost {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}
