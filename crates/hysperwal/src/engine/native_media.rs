use crate::config::{FitMode, MediaKind, VisualSettings};
use crate::win32::workerw::{find_workerw_host, resolve_target_rect};
use image::codecs::gif::GifDecoder;
use image::codecs::webp::WebPDecoder;
use image::imageops::FilterType;
use image::{AnimationDecoder, DynamicImage, ImageReader, RgbaImage};
use std::fs::File;
use std::io::BufReader;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, EndPaint, InvalidateRect,
    HALFTONE, PAINTSTRUCT, RGBQUAD, SRCCOPY, SetStretchBltMode, StretchDIBits,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, GetWindowLongPtrW, MSG,
    PostMessageW, PostQuitMessage, RegisterClassW, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE,
    SWP_NOZORDER, SetParent, SetWindowLongPtrW, SetWindowPos, ShowWindow, TranslateMessage,
    GWLP_USERDATA, HWND_BOTTOM, WM_APP, WM_ERASEBKGND, WM_PAINT, WNDCLASSW,
    WS_CHILD, WS_CLIPSIBLINGS, WS_POPUP, WINDOW_EX_STYLE,
};
use windows::core::w;

const WM_UPDATE_BOUNDS: u32 = WM_APP + 11;
const WM_SHOW_WINDOW: u32 = WM_APP + 12;

#[derive(Clone)]
pub struct PreScaledFrame {
    pub width: i32,
    pub height: i32,
    pub bgra: Arc<Vec<u8>>,
    pub delay_ms: u32,
}

#[derive(Default)]
struct SharedFrameState {
    frames: Vec<PreScaledFrame>,
    current_idx: usize,
    generation: u64,
}

pub struct NativeMediaHost {
    hwnd_raw: Arc<AtomicU64>,
    state: Arc<Mutex<SharedFrameState>>,
    paused: Arc<AtomicBool>,
    visible: Arc<AtomicBool>,
    max_fps: Arc<AtomicU32>,
    speed_x100: Arc<AtomicU32>,
    current_fps: Arc<AtomicU32>,
    wake_pair: Arc<(Mutex<bool>, Condvar)>,
    load_seq: Arc<AtomicU64>,
}

impl NativeMediaHost {
    pub fn new() -> Self {
        let state = Arc::new(Mutex::new(SharedFrameState::default()));
        let hwnd_raw = Arc::new(AtomicU64::new(0));
        let paused = Arc::new(AtomicBool::new(false));
        let visible = Arc::new(AtomicBool::new(false));
        let max_fps = Arc::new(AtomicU32::new(60));
        let speed_x100 = Arc::new(AtomicU32::new(100));
        let current_fps = Arc::new(AtomicU32::new(0));
        let wake_pair = Arc::new((Mutex::new(false), Condvar::new()));
        let load_seq = Arc::new(AtomicU64::new(0));

        // 1) Win32 window thread for Native GDI Wallpaper Child Window
        let hwnd_out = hwnd_raw.clone();
        let st_win = state.clone();
        let (tx, rx) = std::sync::mpsc::sync_channel::<()>(1);
        std::thread::Builder::new()
            .name("hysperwal-native-wnd".into())
            .spawn(move || unsafe {
                let hinst = GetModuleHandleW(None).unwrap_or_default();
                let cls = w!("HysperwalNativeWallpaperWnd");
                let wc = WNDCLASSW {
                    lpfnWndProc: Some(native_wnd_proc),
                    hInstance: hinst.into(),
                    lpszClassName: cls,
                    ..Default::default()
                };
                let _ = RegisterClassW(&wc);

                let ctx_ptr = Box::into_raw(Box::new(st_win));
                let hwnd = CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    cls,
                    w!("HysperwalNativeSurface"),
                    WS_POPUP | WS_CLIPSIBLINGS,
                    0,
                    0,
                    1920,
                    1080,
                    None,
                    None,
                    Some(hinst.into()),
                    None,
                )
                .expect("Failed to create native wallpaper window");

                SetWindowLongPtrW(hwnd, GWLP_USERDATA, ctx_ptr as isize);
                if let Some(workerw) = find_workerw_host() {
                    let _ = SetParent(hwnd, Some(workerw));
                    let style = windows::Win32::UI::WindowsAndMessaging::GetWindowLongW(
                        hwnd,
                        windows::Win32::UI::WindowsAndMessaging::GWL_STYLE,
                    ) as u32;
                    let new_style = (style & !WS_POPUP.0) | WS_CHILD.0;
                    windows::Win32::UI::WindowsAndMessaging::SetWindowLongW(
                        hwnd,
                        windows::Win32::UI::WindowsAndMessaging::GWL_STYLE,
                        new_style as i32,
                    );
                }

                hwnd_out.store(hwnd.0 as u64, Ordering::Release);
                let _ = tx.send(());

                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                drop(Box::from_raw(ctx_ptr));
            })
            .expect("Failed to spawn native wallpaper window thread");
        let _ = rx.recv();

        // 2) Animation thread (completely sleeps when paused or single-frame static image!)
        let anim_state = state.clone();
        let anim_hwnd = hwnd_raw.clone();
        let anim_paused = paused.clone();
        let anim_vis = visible.clone();
        let anim_fps_cap = max_fps.clone();
        let anim_speed = speed_x100.clone();
        let anim_cur_fps = current_fps.clone();
        let anim_wake = wake_pair.clone();

        std::thread::Builder::new()
            .name("hysperwal-native-anim".into())
            .spawn(move || {
                let mut frame_counter = 0u32;
                let mut fps_timer = Instant::now();

                loop {
                    let is_paused = anim_paused.load(Ordering::Acquire);
                    let is_vis = anim_vis.load(Ordering::Acquire);
                    let (frame_count, delay_ms) = {
                        let st = anim_state.lock().unwrap();
                        let cnt = st.frames.len();
                        let d = st
                            .frames
                            .get(st.current_idx)
                            .map(|f| f.delay_ms)
                            .unwrap_or(100);
                        (cnt, d)
                    };

                    if is_paused || !is_vis || frame_count <= 1 {
                        anim_cur_fps.store(0, Ordering::Relaxed);
                        let (lock, cvar) = &*anim_wake;
                        let mut guard = lock.lock().unwrap();
                        while !*guard {
                            guard = cvar.wait(guard).unwrap();
                        }
                        *guard = false;
                        fps_timer = Instant::now();
                        frame_counter = 0;
                        continue;
                    }

                    let spd = (anim_speed.load(Ordering::Relaxed).max(25) as f32) / 100.0;
                    let mut wait_ms = ((delay_ms.max(16) as f32) / spd).round() as u32;
                    let cap = anim_fps_cap.load(Ordering::Relaxed);
                    if cap > 0 {
                        let min_ms = (1000 / cap).max(8);
                        if wait_ms < min_ms {
                            wait_ms = min_ms;
                        }
                    }

                    {
                        let (lock, cvar) = &*anim_wake;
                        let mut guard = lock.lock().unwrap();
                        let (new_guard, _) = cvar
                            .wait_timeout(guard, Duration::from_millis(wait_ms as u64))
                            .unwrap();
                        guard = new_guard;
                        *guard = false;
                    }

                    if anim_paused.load(Ordering::Acquire) || !anim_vis.load(Ordering::Acquire) {
                        continue;
                    }

                    {
                        let mut st = anim_state.lock().unwrap();
                        if st.frames.len() > 1 {
                            st.current_idx = (st.current_idx + 1) % st.frames.len();
                        }
                    }

                    let h = anim_hwnd.load(Ordering::Acquire);
                    if h != 0 {
                        unsafe {
                            let _ = InvalidateRect(Some(HWND(h as *mut _)), None, false);
                        }
                    }

                    frame_counter += 1;
                    let elapsed = fps_timer.elapsed();
                    if elapsed >= Duration::from_millis(500) {
                        let measured = ((frame_counter as f32) / elapsed.as_secs_f32()).round() as u32;
                        anim_cur_fps.store(measured, Ordering::Relaxed);
                        frame_counter = 0;
                        fps_timer = Instant::now();
                    }
                }
            })
            .expect("Failed to spawn native animation thread");

        Self {
            hwnd_raw,
            state,
            paused,
            visible,
            max_fps,
            speed_x100,
            current_fps,
            wake_pair,
            load_seq,
        }
    }

    pub fn current_fps(&self) -> u32 {
        self.current_fps.load(Ordering::Relaxed)
    }

    pub fn set_paused(&self, p: bool) {
        let prev = self.paused.swap(p, Ordering::AcqRel);
        if prev != p {
            self.notify_anim();
        }
    }

    pub fn set_perf(&self, max_fps: u32, speed: f32) {
        self.max_fps.store(max_fps, Ordering::Relaxed);
        self.speed_x100
            .store((speed * 100.0).round().clamp(25.0, 300.0) as u32, Ordering::Relaxed);
        self.notify_anim();
    }

    pub fn hide_and_clear(&self) {
        self.load_seq.fetch_add(1, Ordering::AcqRel);
        self.visible.store(false, Ordering::Release);
        {
            let mut st = self.state.lock().unwrap();
            st.frames.clear();
            st.current_idx = 0;
            st.generation += 1;
        }
        self.current_fps.store(0, Ordering::Relaxed);
        let h = self.hwnd_raw.load(Ordering::Acquire);
        if h != 0 {
            unsafe {
                let _ = PostMessageW(Some(HWND(h as *mut _)), WM_SHOW_WINDOW, WPARAM(0), LPARAM(0));
            }
        }
        self.notify_anim();
    }

    pub fn load_and_show(
        &self,
        path: PathBuf,
        kind: MediaKind,
        visual: VisualSettings,
        low_memory_mode: bool,
    ) {
        let seq = self.load_seq.fetch_add(1, Ordering::AcqRel) + 1;
        let (_, rel) = resolve_target_rect(visual.monitor_index);
        let target_w = (rel.right - rel.left).max(1) as u32;
        let target_h = (rel.bottom - rel.top).max(1) as u32;

        // Position & show native surface on WorkerW
        let h = self.hwnd_raw.load(Ordering::Acquire);
        if h != 0 {
            let packed_pos = ((rel.left as i16 as u16 as u32) | ((rel.top as i16 as u16 as u32) << 16)) as usize;
            let packed_size = ((target_w as u32) | ((target_h as u32) << 16)) as isize;
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(h as *mut _)),
                    WM_UPDATE_BOUNDS,
                    WPARAM(packed_pos),
                    LPARAM(packed_size),
                );
                let _ = PostMessageW(Some(HWND(h as *mut _)), WM_SHOW_WINDOW, WPARAM(1), LPARAM(0));
            }
        }
        self.visible.store(true, Ordering::Release);
        self.speed_x100
            .store((visual.playback_speed * 100.0).round().clamp(25.0, 300.0) as u32, Ordering::Relaxed);

        let state_ref = self.state.clone();
        let seq_ref = self.load_seq.clone();
        let wake_ref = self.wake_pair.clone();

        std::thread::Builder::new()
            .name("hysperwal-media-decode".into())
            .spawn(move || {
                let canvas_w = target_w.max(64);
                let canvas_h = target_h.max(64);

                let decoded = decode_media_frames(&path, &kind, canvas_w, canvas_h, &visual, low_memory_mode);

                if seq_ref.load(Ordering::Acquire) != seq {
                    return;
                }

                if let Ok(frames) = decoded {
                    if !frames.is_empty() {
                        {
                            let mut st = state_ref.lock().unwrap();
                            st.frames = frames;
                            st.current_idx = 0;
                            st.generation += 1;
                        }
                        if h != 0 {
                            unsafe {
                                let _ = InvalidateRect(Some(HWND(h as *mut _)), None, false);
                            }
                        }
                        let (lock, cvar) = &*wake_ref;
                        let mut g = lock.lock().unwrap();
                        *g = true;
                        cvar.notify_all();
                    }
                }
            })
            .ok();
    }

    fn notify_anim(&self) {
        let (lock, cvar) = &*self.wake_pair;
        if let Ok(mut g) = lock.lock() {
            *g = true;
            cvar.notify_all();
        }
    }
}

fn decode_media_frames(
    path: &PathBuf,
    kind: &MediaKind,
    canvas_w: u32,
    canvas_h: u32,
    visual: &VisualSettings,
    low_memory_mode: bool,
) -> Result<Vec<PreScaledFrame>, String> {
    match kind {
        MediaKind::AnimatedImage => {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();

            let file = File::open(path).map_err(|e| e.to_string())?;
            let reader = BufReader::new(file);

            let raw_frames = if ext == "webp" {
                let dec = WebPDecoder::new(reader).map_err(|e| e.to_string())?;
                dec.into_frames().collect_frames().map_err(|e| e.to_string())?
            } else {
                let dec = GifDecoder::new(reader).map_err(|e| e.to_string())?;
                dec.into_frames().collect_frames().map_err(|e| e.to_string())?
            };

            // Orcamento de memoria: antes um GIF longo em 1080p guardava ate 260 quadros de ~8MB
            // (mais de 2GB) e travava o PC. Agora a resolucao de cada quadro encolhe (o Windows
            // estica na hora de pintar) e, so em ultimo caso, descartamos quadros.
            let raw_len = raw_frames.len().max(1);
            let budget: u64 = (if low_memory_mode { 160u64 } else { 320u64 }) * 1024 * 1024;
            let full_frame = (canvas_w as u64) * (canvas_h as u64) * 4;
            let mut canvas_w = canvas_w;
            let mut canvas_h = canvas_h;
            let mut step = 1usize;
            if full_frame * raw_len as u64 > budget {
                let mut s = (budget as f64 / (full_frame as f64 * raw_len as f64)).sqrt();
                if s < 0.45 {
                    s = 0.45;
                    let per = ((full_frame as f64) * s * s) as u64;
                    let fit = (budget / per.max(1)).max(8) as usize;
                    step = ((raw_len + fit - 1) / fit).max(1);
                }
                canvas_w = ((canvas_w as f64 * s).round() as u32).max(64);
                canvas_h = ((canvas_h as f64 * s).round() as u32).max(64);
            }

            let mut out = Vec::with_capacity((raw_frames.len() / step).max(1));
            for (i, frame) in raw_frames.into_iter().enumerate() {
                if i % step != 0 {
                    continue;
                }
                let (num, den) = frame.delay().numer_denom_ms();
                let delay_ms = if den == 0 { 80 } else { (num / den).max(20) } * step as u32;
                let dyn_img = DynamicImage::ImageRgba8(frame.into_buffer());
                let bgra = compose_and_convert(&dyn_img, canvas_w, canvas_h, visual, FilterType::Triangle);
                out.push(PreScaledFrame {
                    width: canvas_w as i32,
                    height: canvas_h as i32,
                    bgra: Arc::new(bgra),
                    delay_ms,
                });
            }
            Ok(out)
        }
        MediaKind::Image => {
            let reader = ImageReader::open(path)
                .map_err(|e| e.to_string())?
                .with_guessed_format()
                .map_err(|e| e.to_string())?;
            let img = reader.decode().map_err(|e| e.to_string())?;
            let bgra = compose_and_convert(&img, canvas_w, canvas_h, visual, FilterType::Lanczos3);
            Ok(vec![PreScaledFrame {
                width: canvas_w as i32,
                height: canvas_h as i32,
                bgra: Arc::new(bgra),
                delay_ms: 1000,
            }])
        }
        _ => Ok(Vec::new()),
    }
}

fn compose_and_convert(
    img: &DynamicImage,
    canvas_w: u32,
    canvas_h: u32,
    visual: &VisualSettings,
    filter: FilterType,
) -> Vec<u8> {
    let src_w = img.width().max(1);
    let src_h = img.height().max(1);

    let mut fit = visual.fit_mode.clone();
    let mut blurred_bg: Option<RgbaImage> = None;
    if fit == FitMode::Auto {
        let sa = src_w as f32 / src_h as f32;
        let ca = canvas_w as f32 / canvas_h as f32;
        let ratio = if sa > ca { sa / ca } else { ca / sa };
        if ratio <= 1.28 {
            fit = FitMode::Cover;
        } else {
            fit = FitMode::Contain;
            // fundo: a propria imagem em "cover", minuscula e desfocada (barato) e ampliada.
            let tiny = img.resize_to_fill(48, (48.0 / ca).round().max(1.0) as u32, FilterType::Triangle).to_rgba8();
            let tiny = image::imageops::fast_blur(&tiny, 2.0);
            let mut bg = image::imageops::resize(&tiny, canvas_w, canvas_h, FilterType::Triangle);
            for p in bg.pixels_mut() {
                p.0[0] = (p.0[0] as f32 * 0.55) as u8;
                p.0[1] = (p.0[1] as f32 * 0.55) as u8;
                p.0[2] = (p.0[2] as f32 * 0.55) as u8;
            }
            blurred_bg = Some(bg);
        }
    }
    let (draw_w, draw_h, off_x, off_y) = match fit {
        FitMode::Auto => (canvas_w, canvas_h, 0i64, 0i64),
        FitMode::Fill => (canvas_w, canvas_h, 0i64, 0i64),
        FitMode::Center => {
            let ox = (canvas_w as i64 - src_w as i64) / 2;
            let oy = (canvas_h as i64 - src_h as i64) / 2;
            (src_w, src_h, ox, oy)
        }
        FitMode::Contain => {
            let scale = (canvas_w as f32 / src_w as f32).min(canvas_h as f32 / src_h as f32);
            let dw = (src_w as f32 * scale).round().max(1.0) as u32;
            let dh = (src_h as f32 * scale).round().max(1.0) as u32;
            (
                dw,
                dh,
                (canvas_w as i64 - dw as i64) / 2,
                (canvas_h as i64 - dh as i64) / 2,
            )
        }
        FitMode::Cover => {
            let scale = (canvas_w as f32 / src_w as f32).max(canvas_h as f32 / src_h as f32);
            let dw = (src_w as f32 * scale).round().max(1.0) as u32;
            let dh = (src_h as f32 * scale).round().max(1.0) as u32;
            (
                dw,
                dh,
                (canvas_w as i64 - dw as i64) / 2,
                (canvas_h as i64 - dh as i64) / 2,
            )
        }
    };

    let mut resized = if draw_w == src_w && draw_h == src_h {
        img.to_rgba8()
    } else {
        img.resize_exact(draw_w, draw_h, filter).to_rgba8()
    };

    if visual.blur_px > 0.5 {
        resized = image::imageops::fast_blur(&resized, (visual.blur_px * 0.6).min(18.0));
    }

    let mut canvas = blurred_bg.unwrap_or_else(|| RgbaImage::from_pixel(canvas_w, canvas_h, image::Rgba([0, 0, 0, 255])));
    image::imageops::overlay(&mut canvas, &resized, off_x, off_y);

    let bright = visual.brightness / 100.0;
    let contrast = visual.contrast / 100.0;
    let sat = visual.saturate / 100.0;
    let adjust_color = (bright - 1.0).abs() > 0.01
        || (contrast - 1.0).abs() > 0.01
        || (sat - 1.0).abs() > 0.01;

    let raw = canvas.as_raw();
    let mut bgra = Vec::with_capacity(raw.len());
    if !adjust_color {
        for px in raw.chunks_exact(4) {
            bgra.push(px[2]);
            bgra.push(px[1]);
            bgra.push(px[0]);
            bgra.push(255);
        }
    } else {
        for px in raw.chunks_exact(4) {
            let mut r = px[0] as f32 / 255.0;
            let mut g = px[1] as f32 / 255.0;
            let mut b = px[2] as f32 / 255.0;

            r *= bright;
            g *= bright;
            b *= bright;

            r = (r - 0.5) * contrast + 0.5;
            g = (g - 0.5) * contrast + 0.5;
            b = (b - 0.5) * contrast + 0.5;

            let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            r = luma + (r - luma) * sat;
            g = luma + (g - luma) * sat;
            b = luma + (b - luma) * sat;

            bgra.push((b.clamp(0.0, 1.0) * 255.0) as u8);
            bgra.push((g.clamp(0.0, 1.0) * 255.0) as u8);
            bgra.push((r.clamp(0.0, 1.0) * 255.0) as u8);
            bgra.push(255);
        }
    }
    bgra
}

unsafe extern "system" fn native_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_UPDATE_BOUNDS => {
            let x = (wparam.0 & 0xFFFF) as u16 as i16 as i32;
            let y = ((wparam.0 >> 16) & 0xFFFF) as u16 as i16 as i32;
            let w = (lparam.0 as usize & 0xFFFF) as i32;
            let h = ((lparam.0 as usize >> 16) & 0xFFFF) as i32;
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_BOTTOM),
                x,
                y,
                w.max(1),
                h.max(1),
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
            LRESULT(0)
        }
        WM_SHOW_WINDOW => {
            let show = wparam.0 != 0;
            let _ = ShowWindow(hwnd, if show { SW_SHOWNOACTIVATE } else { SW_HIDE });
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);

            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Arc<Mutex<SharedFrameState>>;
            if !ptr.is_null() {
                let state = &*ptr;
                let frame_opt = {
                    let st = state.lock().unwrap();
                    st.frames.get(st.current_idx).cloned()
                };

                if let Some(frame) = frame_opt {
                    let mut client = RECT::default();
                    let _ = windows::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut client);
                    let dst_w = (client.right - client.left).max(1);
                    let dst_h = (client.bottom - client.top).max(1);

                    let bmi = BITMAPINFO {
                        bmiHeader: BITMAPINFOHEADER {
                            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                            biWidth: frame.width,
                            biHeight: -frame.height,
                            biPlanes: 1,
                            biBitCount: 32,
                            biCompression: BI_RGB.0,
                            ..Default::default()
                        },
                        bmiColors: [RGBQUAD::default(); 1],
                    };

                    if frame.width != dst_w || frame.height != dst_h {
                        SetStretchBltMode(hdc, HALFTONE);
                    }
                    let _ = StretchDIBits(
                        hdc,
                        0,
                        0,
                        dst_w,
                        dst_h,
                        0,
                        0,
                        frame.width,
                        frame.height,
                        Some(frame.bgra.as_ptr() as *const _),
                        &bmi,
                        DIB_RGB_COLORS,
                        SRCCOPY,
                    );
                }
            }

            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        windows::Win32::UI::WindowsAndMessaging::WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
