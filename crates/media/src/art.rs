use super::{Info, Kind};
use ab_glyph::{Font, FontRef, PxScale, ScaleFont, point};
use anyhow::{Context, Result, ensure};
use image::{DynamicImage, ImageDecoder, ImageReader, Rgb, RgbImage, Rgba, RgbaImage};
use resvg::{tiny_skia, usvg};
use std::{fs, path::Path, sync::OnceLock};

fn decoder(path: &Path) -> Result<impl ImageDecoder> {
    let mut reader = ImageReader::open(path)?.with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(256 << 20);
    limits.max_image_width = Some(65_535);
    limits.max_image_height = Some(65_535);
    reader.limits(limits);
    Ok(reader.into_decoder()?)
}

pub(crate) fn info(path: &Path, kind: Kind) -> Result<Info> {
    let (width, height) = if kind == Kind::Svg {
        let size = svg_tree(path)?.size().to_int_size();
        (size.width(), size.height())
    } else {
        let mut decoder = decoder(path)?;
        let (w, h) = decoder.dimensions();
        if decoder.orientation()?.to_exif() >= 5 {
            (h, w)
        } else {
            (w, h)
        }
    };
    Ok(Info {
        width,
        height,
        duration: 0.0,
    })
}

pub(crate) fn raster(path: &Path) -> Result<DynamicImage> {
    let mut decoder = decoder(path)?;
    ensure!(
        decoder.total_bytes() <= 256 << 20,
        "Image exceeds the decode budget"
    );
    let orientation = decoder.orientation()?;
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);
    Ok(image)
}

fn svg_tree(path: &Path) -> Result<usvg::Tree> {
    ensure!(fs::metadata(path)?.len() <= 16 << 20, "SVG too large");
    let data = fs::read(path)?;
    let mut options = usvg::Options::default();
    // SVG assets must not grant the renderer access to unrelated files.
    options.image_href_resolver.resolve_string = Box::new(|_, _| None);
    if data.windows(5).any(|w| w == b"<text") {
        static FONTS: OnceLock<std::sync::Arc<usvg::fontdb::Database>> = OnceLock::new();
        options.fontdb = FONTS
            .get_or_init(|| {
                let mut db = usvg::fontdb::Database::new();
                #[cfg(windows)]
                if let Some(dir) = std::env::var_os("WINDIR") {
                    for name in ["arial.ttf", "msyh.ttc"] {
                        if let Ok(font) = fs::read(Path::new(&dir).join("Fonts").join(name)) {
                            db.load_font_data(font);
                        }
                    }
                    db.set_sans_serif_family("Arial");
                }
                #[cfg(target_os = "macos")]
                if let Ok(font) = fs::read("/System/Library/Fonts/Supplemental/Arial.ttf") {
                    db.load_font_data(font);
                    db.set_sans_serif_family("Arial");
                }
                std::sync::Arc::new(db)
            })
            .clone();
        options.font_family = "Arial".into();
    }
    Ok(usvg::Tree::from_data(&data, &options)?)
}

pub(crate) fn vector(path: &Path, max: u32) -> Result<DynamicImage> {
    let tree = svg_tree(path)?;
    let size = tree.size();
    let scale = max as f32 / size.width().max(size.height());
    let dim = |n: f32| (n * scale).ceil().clamp(1.0, max as f32) as u32;
    let (w, h) = (dim(size.width()), dim(size.height()));
    let mut pixels = tiny_skia::Pixmap::new(w, h).context("Bad SVG dimensions")?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixels.as_mut(),
    );
    let rgba = RgbaImage::from_fn(w, h, |x, y| {
        let pixel = pixels.pixels()[(y * w + x) as usize].demultiply();
        Rgba([pixel.red(), pixel.green(), pixel.blue(), pixel.alpha()])
    });
    Ok(DynamicImage::ImageRgba8(rgba))
}

pub(crate) fn sample(path: &Path, max: u32) -> Result<DynamicImage> {
    ensure!(fs::metadata(path)?.len() <= 64 << 20, "Font too large");
    let data = fs::read(path)?;
    let face = FontRef::try_from_slice(&data)?;
    let text = if face.glyph_id('字').0 != 0 {
        "字形 Aa"
    } else {
        "Aa Gg"
    };
    let base = face.as_scaled(PxScale::from(100.0));
    let width = text
        .chars()
        .map(|c| base.h_advance(base.glyph_id(c)))
        .sum::<f32>();
    let side = max as f32;
    let scale = (side * 0.80 / width.max(1.0)).min(side * 0.42 / 100.0);
    let font = face.as_scaled(PxScale::from(100.0 * scale));
    let height = (max * 2 / 3).max(1);
    let mut img = RgbImage::from_pixel(max, height, Rgb([35, 37, 42]));
    let mut at = point(
        (side - width * scale) / 2.0,
        (height as f32 - font.height()) / 2.0 + font.ascent(),
    );
    for c in text.chars() {
        let mut glyph = font.scaled_glyph(c);
        glyph.position = at;
        at.x += font.h_advance(glyph.id);
        if let Some(outline) = font.outline_glyph(glyph) {
            let bounds = outline.px_bounds();
            outline.draw(|x, y, alpha| {
                let x = x as i32 + bounds.min.x as i32;
                let y = y as i32 + bounds.min.y as i32;
                if let Some(pixel) = img.get_pixel_mut_checked(x as u32, y as u32) {
                    for c in &mut pixel.0 {
                        *c = (*c as f32 + (240.0 - *c as f32) * alpha) as u8;
                    }
                }
            });
        }
    }
    Ok(DynamicImage::ImageRgb8(img))
}

// Measure representative colour before flattening transparent pixels for the JPEG cache.
pub(crate) fn finish(image: DynamicImage) -> (RgbImage, String) {
    let rgba = image.into_rgba8();
    let mut bins = [[0u64; 4]; 512];
    let rgb = RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let [r, g, b, a] = rgba.get_pixel(x, y).0;
        let key = (usize::from(r >> 5) << 6) | (usize::from(g >> 5) << 3) | usize::from(b >> 5);
        let bin = &mut bins[key];
        let matte = if ((x / 12) + (y / 12)) % 2 == 0 {
            74u16
        } else {
            60u16
        };
        let mut channels = [r, g, b];
        for (i, c) in channels.iter_mut().enumerate() {
            bin[i] += u64::from(*c) * u64::from(a);
            *c = ((u16::from(*c) * u16::from(a) + matte * u16::from(255 - a)) / 255) as u8;
        }
        bin[3] += u64::from(a);
        Rgb(channels)
    });
    let [r, g, b, n] = bins
        .into_iter()
        .max_by_key(|bin| bin[3])
        .unwrap_or_default();
    let color = if n == 0 {
        String::new()
    } else {
        format!("#{:02x}{:02x}{:02x}", r / n, g / n, b / n)
    };
    (rgb, color)
}
