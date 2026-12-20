//! Importacao por link (Pinterest e imagens diretas), conversao de formatos extras e
//! ferramenta de melhoria de qualidade de imagem.

use crate::config::{MediaKind, library_dir};
use crate::online::{self, Ctx, Emit};
use image::{DynamicImage, GenericImageView, imageops::FilterType};
use std::path::{Path, PathBuf};

fn toast(ctx: &Ctx, msg: &str, err: bool) {
    let m = serde_json::to_string(msg).unwrap_or_default();
    (ctx.emit)(Emit::Js(format!(
        "window.__HYSPERWAL_TOAST&&window.__HYSPERWAL_TOAST({m},{err});window.__HYSPERWAL_TOOL_DONE&&window.__HYSPERWAL_TOOL_DONE();"
    )));
}

fn stamp() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

// ------------------------------------------------------------- formatos

/// Extensoes que o Hysperwal converte para PNG ao importar (alem das nativas).
pub const EXTRA_EXTS: &[&str] = &["svg", "qoi", "pnm", "ppm", "pgm", "pbm", "hdr", "dds"];

pub fn needs_conversion(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .map(|e| EXTRA_EXTS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

fn unpremultiply(d: &[u8]) -> Vec<u8> {
    let mut v = d.to_vec();
    for p in v.chunks_exact_mut(4) {
        let a = p[3] as u32;
        if a > 0 && a < 255 {
            for c in &mut p[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    v
}

fn render_svg(bytes: &[u8]) -> Result<DynamicImage, String> {
    use resvg::{tiny_skia, usvg};
    let tree = usvg::Tree::from_data(bytes, &usvg::Options::default()).map_err(|e| format!("SVG invalido: {e}"))?;
    let size = tree.size();
    let (w, h) = (size.width().max(1.0), size.height().max(1.0));
    // renderiza em ate 3840 de lado maior (vetor nao perde qualidade)
    let scale = (3840.0 / w.max(h)).clamp(0.25, 8.0);
    let (pw, ph) = ((w * scale).round() as u32, (h * scale).round() as u32);
    let mut pix = tiny_skia::Pixmap::new(pw.max(1), ph.max(1)).ok_or("SVG grande demais")?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut pix.as_mut());
    let img = image::RgbaImage::from_raw(pw, ph, unpremultiply(pix.data())).ok_or("Falha ao rasterizar o SVG")?;
    Ok(DynamicImage::ImageRgba8(img))
}

/// Converte formatos extras para PNG dentro da biblioteca. Devolve o caminho do PNG.
pub fn convert_to_png(src: &Path) -> Result<PathBuf, String> {
    let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let img = if ext == "svg" {
        render_svg(&std::fs::read(src).map_err(|e| e.to_string())?)?
    } else {
        image::open(src).map_err(|e| format!("Formato nao suportado: {e}"))?
    };
    let stem: String = src.file_stem().and_then(|s| s.to_str()).unwrap_or("imagem").chars().take(40).collect();
    let dest = library_dir().join(format!("{}_{:x}.png", stem.replace(|c: char| !c.is_alphanumeric() && c != '-' && c != '_', "_"), stamp()));
    img.save(&dest).map_err(|e| e.to_string())?;
    Ok(dest)
}

// ------------------------------------------------------------- links

fn meta_content(html: &str, prop: &str) -> Option<String> {
    let needle = format!("\"{prop}\"");
    let mut from = 0;
    while let Some(i) = html[from..].find(&needle) {
        let at = from + i;
        let start = html[..at].rfind("<meta").unwrap_or(at);
        let end = html[at..].find('>').map(|e| at + e).unwrap_or(html.len());
        let tag = &html[start..end];
        if let Some(c) = tag.find("content=\"") {
            let v = &tag[c + 9..];
            if let Some(q) = v.find('"') {
                return Some(v[..q].replace("&amp;", "&"));
            }
        }
        from = at + needle.len();
    }
    None
}

fn is_pinterest(url: &str) -> bool {
    let u = url.to_ascii_lowercase();
    u.contains("pinterest.") || u.contains("pin.it/")
}

fn upgrade_pin(url: &str) -> Vec<String> {
    let mut v = Vec::new();
    for size in ["/236x/", "/474x/", "/564x/", "/736x/", "/600x/"] {
        if url.contains(size) {
            v.push(url.replace(size, "/originals/"));
        }
    }
    v.push(url.to_string());
    v
}

fn resolve_candidates(url: &str) -> Result<Vec<String>, String> {
    if is_pinterest(url) && !url.to_ascii_lowercase().contains("pinimg.com") {
        let html = online::http_text(url, &[("Accept", "text/html"), ("Accept-Language", "en-US,en;q=0.8")])?;
        let img = meta_content(&html, "og:image")
            .or_else(|| meta_content(&html, "twitter:image"))
            .ok_or("Nao achei a imagem nesse pin (talvez seja privado ou precise de login). Abra o pin, clique com o botao direito na foto > 'Copiar endereco da imagem' e cole aqui.")?;
        Ok(upgrade_pin(&img))
    } else if url.to_ascii_lowercase().contains("pinimg.com") {
        Ok(upgrade_pin(url))
    } else {
        Ok(vec![url.to_string()])
    }
}

pub fn spawn_link_import(ctx: Ctx, url: String) {
    std::thread::Builder::new()
        .name("hysperwal-link".into())
        .spawn(move || {
            let r = (|| -> Result<String, String> {
                let url = url.trim().to_string();
                if !(url.starts_with("https://") || url.starts_with("http://")) {
                    return Err("Cole um link que comece com https://".into());
                }
                let tmp = library_dir().join(format!("link_{:x}.bin", stamp()));
                let mut last_err = String::from("Falha ao baixar.");
                let mut ok = false;
                for cand in resolve_candidates(&url)? {
                    match online::download_to_pub(&ctx, "link", &cand, &tmp) {
                        Ok(()) => {
                            ok = true;
                            break;
                        }
                        Err(e) => last_err = e,
                    }
                }
                if !ok {
                    return Err(last_err);
                }
                let head = std::fs::read(&tmp).map_err(|e| e.to_string())?;
                let ext = if let Ok(f) = image::guess_format(&head) {
                    match f {
                        image::ImageFormat::Png => "png",
                        image::ImageFormat::Jpeg => "jpg",
                        image::ImageFormat::Gif => "gif",
                        image::ImageFormat::WebP => "webp",
                        image::ImageFormat::Bmp => "bmp",
                        image::ImageFormat::Tiff => "tiff",
                        image::ImageFormat::Qoi => "qoi",
                        _ => "png",
                    }
                } else if head.windows(4).take(512).any(|w| w == b"<svg") {
                    "svg"
                } else {
                    let _ = std::fs::remove_file(&tmp);
                    return Err("Esse link nao e uma imagem (AVIF/HEIC ainda nao sao suportados).".into());
                };
                let mut dest = tmp.with_extension(ext);
                std::fs::rename(&tmp, &dest).map_err(|e| e.to_string())?;
                if needs_conversion(&dest) {
                    let png = convert_to_png(&dest)?;
                    let _ = std::fs::remove_file(&dest);
                    dest = png;
                }
                let kind = if ext == "gif" { MediaKind::AnimatedImage } else { MediaKind::Image };
                let id = format!("link_{:x}", stamp());
                let title = if is_pinterest(&url) { "Pinterest" } else { "Imagem de link" };
                online::add_item(&ctx, &id, title, kind, &dest, "link");
                Ok(title.to_string())
            })();
            match r {
                Ok(t) => {
                    (ctx.emit)(Emit::State);
                    toast(&ctx, &format!("{t} adicionado à galeria"), false);
                }
                Err(e) => toast(&ctx, &e, true),
            }
        })
        .ok();
}

// ------------------------------------------------------------- melhorar qualidade

/// Aumenta a resolucao (Lanczos3, ate 4K) e aplica nitidez. Nao e IA: melhora fotos
/// pequenas/suaves, mas nao inventa detalhes que nao existem.
pub fn enhance_image(src: &Path, strength: u32) -> Result<(PathBuf, (u32, u32)), String> {
    let img = image::open(src).map_err(|e| format!("Nao consegui abrir a imagem: {e}"))?;
    let (w, h) = img.dimensions();
    let long = w.max(h) as f32;
    let target_long = 3840.0f32.max(long);
    let scale = (target_long / long).clamp(1.0, 4.0);
    let mut out = if scale > 1.02 {
        let (nw, nh) = ((w as f32 * scale).round() as u32, (h as f32 * scale).round() as u32);
        // dois passos suaves ficam melhores que um salto grande
        if scale > 2.0 {
            let mid = img.resize_exact((w as f32 * scale.sqrt()) as u32, (h as f32 * scale.sqrt()) as u32, FilterType::Lanczos3);
            mid.resize_exact(nw, nh, FilterType::Lanczos3)
        } else {
            img.resize_exact(nw, nh, FilterType::Lanczos3)
        }
    } else {
        img
    };
    let sigma = 0.8 + strength.min(100) as f32 / 100.0 * 1.4;
    out = out.unsharpen(sigma, 2);
    let (ow, oh) = out.dimensions();
    let stem: String = src.file_stem().and_then(|s| s.to_str()).unwrap_or("imagem").chars().take(40).collect();
    let alpha = out.color().has_alpha();
    let dest = library_dir().join(format!("{}_HD_{:x}.{}", stem.replace(|c: char| !c.is_alphanumeric() && c != '-' && c != '_', "_"), stamp(), if alpha { "png" } else { "jpg" }));
    if alpha {
        out.save(&dest).map_err(|e| e.to_string())?;
    } else {
        let mut f = std::fs::File::create(&dest).map_err(|e| e.to_string())?;
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut f, 95)
            .encode_image(&out.to_rgb8())
            .map_err(|e| e.to_string())?;
    }
    Ok((dest, (ow, oh)))
}

pub fn spawn_enhance(ctx: Ctx, id: String, strength: u32) {
    std::thread::Builder::new()
        .name("hysperwal-enhance".into())
        .spawn(move || {
            let (src, title) = {
                let c = ctx.config.lock().unwrap();
                match c.items.iter().find(|i| i.id == id && matches!(i.kind, MediaKind::Image)) {
                    Some(i) => (PathBuf::from(&i.source), i.title.clone()),
                    None => {
                        drop(c);
                        toast(&ctx, "Só imagens estáticas podem ser melhoradas.", true);
                        return;
                    }
                }
            };
            match enhance_image(&src, strength) {
                Ok((dest, (w, h))) => {
                    online::add_item(&ctx, &format!("hd_{:x}", stamp()), &format!("{title} (HD)"), MediaKind::Image, &dest, "local");
                    (ctx.emit)(Emit::State);
                    toast(&ctx, &format!("Pronto: {w}×{h} salvo na galeria"), false);
                }
                Err(e) => toast(&ctx, &e, true),
            }
        })
        .ok();
}
