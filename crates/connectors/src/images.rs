//! An image a model's API would refuse is made smaller before it is sent, never refused.
//!
//! The limits are the model's (`ImageCaps`, read in each provider's documentation): the longest
//! side, the pixels, the bytes of one image, and a stricter side once a request holds many.
//! A type the APIs do not take is turned into one they do. Only the copy sent changes: the
//! log keeps the original, byte for byte (docs/STORAGE.md §3.6).

use std::io::Cursor;
use std::sync::Arc;

use alpaa_core::{ImageCaps, Img};
use image::{DynamicImage, ImageFormat, ImageReader, imageops::FilterType};

use crate::agent::wire::Item;

/// The media type of what the bytes are, whatever was declared (an API refuses a type that
/// does not match the bytes), when every API here takes it as it is. A GIF goes as a PNG of
/// its first frame: one API takes no animated GIF, and the other reads only the first frame.
fn mime_of(format: ImageFormat) -> Option<&'static str> {
    match format {
        ImageFormat::Jpeg => Some("image/jpeg"),
        ImageFormat::Png => Some("image/png"),
        ImageFormat::WebP => Some("image/webp"),
        _ => None,
    }
}

/// The quality of a recompressed copy (docs/MEMORY.md §2.5), then lower ones if it is still
/// too heavy, before the sides shrink.
const QUALITIES: [u8; 3] = [85, 70, 55];

/// A request's images fit to `caps`, off the async threads (decoding a large image takes a
/// while). Each is looked at again before every request: a call that comes to hold many
/// images holds every one to the stricter side.
pub(crate) async fn fit_items(mut items: Vec<Item>, caps: ImageCaps) -> Vec<Item> {
    // Images only: a PDF is no image to the rule of many images.
    let count: usize = items
        .iter_mut()
        .map(|i| i.imgs_mut().filter(|m| m.mime != alpaa_core::PDF).count())
        .sum();
    if count == 0 {
        return items;
    }
    // The items move into the blocking task; a copy stays here in case it panics (images are
    // shared bytes, so the copy costs the outputs' JSON, and only on a call with images).
    let kept = items.clone();
    tokio::task::spawn_blocking(move || {
        for item in &mut items {
            for img in item.imgs_mut() {
                let fitted = fit(img, &caps, count);
                *img = fitted;
            }
        }
        items
    })
    .await
    // The task panicked: the images go as they were, and the provider says why if it must.
    .unwrap_or(kept)
}

/// Images handed as they are (to a CLI that sends them to its API, `count` in its request), fit
/// to `caps` off the async threads.
pub(crate) async fn fit_list(imgs: Vec<Img>, caps: ImageCaps, count: usize) -> Vec<Img> {
    if imgs.is_empty() {
        return imgs;
    }
    // A copy stays here in case the task panics (shared bytes: the media types are copied).
    let kept = imgs.clone();
    tokio::task::spawn_blocking(move || imgs.iter().map(|i| fit(i, &caps, count)).collect())
        .await
        .unwrap_or(kept)
}

/// `img`, fit to `caps` in a request holding `count` images: itself when it fits, or when it
/// cannot be read (the provider says why; nothing is lost by trying). Giving it back as it is
/// clones an `Img`: its bytes are shared (`Arc`), only the media type is copied.
pub(crate) fn fit(img: &Img, caps: &ImageCaps, count: usize) -> Img {
    // A PDF goes as it is: the model's PDF bytes bound it before (`Caps::pdf_bytes`).
    if img.mime == alpaa_core::PDF {
        return img.clone();
    }
    let side = if caps.many > 0 && count > caps.many {
        caps.side.min(caps.many_side)
    } else {
        caps.side
    };
    let Ok(reader) = ImageReader::new(Cursor::new(&img.data[..])).with_guessed_format() else {
        return img.clone();
    };
    let mime = reader.format().and_then(mime_of);
    let Ok((w, h)) = reader.into_dimensions() else {
        return img.clone();
    };
    let within = w.max(h) <= side && u64::from(w) * u64::from(h) <= caps.pixels;
    if let Some(mime) = mime
        && within
        && img.data.len() <= caps.bytes
    {
        // The same bytes under the type they really are: shared, never copied.
        return Img {
            mime: mime.to_string(),
            data: Arc::clone(&img.data),
        };
    }
    // Lossless sources (a PNG, a screenshot, a type converted) stay lossless when that fits; a
    // photo goes to JPEG.
    let lossless = !matches!(mime, Some("image/jpeg" | "image/webp"));
    shrink(img, side, caps, lossless).unwrap_or_else(|| img.clone())
}

/// The largest size within `side` and `pixels`, the image's shape kept.
fn bounds(w: u32, h: u32, side: u32, pixels: u64) -> (u32, u32) {
    let mut scale = (f64::from(side) / f64::from(w.max(h))).min(1.0);
    let area = f64::from(w) * f64::from(h) * scale * scale;
    if area > pixels as f64 {
        scale *= (pixels as f64 / area).sqrt();
    }
    let fit = |d: u32| ((f64::from(d) * scale).floor() as u32).max(1);
    (fit(w), fit(h))
}

fn shrink(img: &Img, side: u32, caps: &ImageCaps, lossless: bool) -> Option<Img> {
    let decoded = image::load_from_memory(&img.data).ok()?;
    let (w, h) = bounds(decoded.width(), decoded.height(), side, caps.pixels);
    let mut pic = if (w, h) == (decoded.width(), decoded.height()) {
        decoded
    } else {
        decoded.resize_exact(w, h, FilterType::Lanczos3)
    };
    if lossless && let Some(png) = encode_png(&pic).filter(|b| b.len() <= caps.bytes) {
        return Some(made("image/png", png));
    }
    loop {
        for q in QUALITIES {
            if let Some(jpeg) = encode_jpeg(&pic, q).filter(|b| b.len() <= caps.bytes) {
                return Some(made("image/jpeg", jpeg));
            }
        }
        if pic.width() <= 1 && pic.height() <= 1 {
            return None;
        }
        let (w, h) = ((pic.width() * 3 / 4).max(1), (pic.height() * 3 / 4).max(1));
        pic = pic.resize_exact(w, h, FilterType::Lanczos3);
    }
}

fn made(mime: &str, bytes: Vec<u8>) -> Img {
    Img {
        mime: mime.to_string(),
        data: Arc::from(bytes),
    }
}

fn encode_png(pic: &DynamicImage) -> Option<Vec<u8>> {
    let mut out = Cursor::new(Vec::new());
    pic.write_to(&mut out, ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

fn encode_jpeg(pic: &DynamicImage, quality: u8) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality)
        .encode_image(&on_white(pic))
        .ok()?;
    Some(out)
}

/// The image without alpha, what was transparent on white: JPEG has no alpha, and dropping it
/// would turn transparent pixels black.
fn on_white(pic: &DynamicImage) -> image::RgbImage {
    if !pic.color().has_alpha() {
        return pic.to_rgb8();
    }
    let rgba = pic.to_rgba8();
    image::RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let [r, g, b, a] = rgba.get_pixel(x, y).0;
        let mix = |c: u8| ((u16::from(c) * u16::from(a) + 255 * (255 - u16::from(a))) / 255) as u8;
        image::Rgb([mix(r), mix(g), mix(b)])
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};

    fn png(w: u32, h: u32) -> Img {
        // Noise, so it does not compress to nothing.
        let pic = RgbImage::from_fn(w, h, |x, y| {
            let v = (x.wrapping_mul(31) ^ y.wrapping_mul(17)).wrapping_mul(2_654_435_761) >> 24;
            Rgb([v as u8, (v >> 1) as u8, (v >> 2) as u8])
        });
        made(
            "image/png",
            encode_png(&DynamicImage::ImageRgb8(pic)).unwrap(),
        )
    }

    fn dims(img: &Img) -> (u32, u32) {
        image::load_from_memory(&img.data)
            .unwrap()
            .into_rgb8()
            .dimensions()
    }

    const CAPS: ImageCaps = ImageCaps {
        side: 800,
        pixels: 400_000,
        bytes: 5_000_000,
        many: 2,
        many_side: 300,
    };

    #[test]
    fn an_image_that_fits_goes_as_it_is() {
        let img = png(400, 300);
        let out = fit(&img, &CAPS, 1);
        assert!(Arc::ptr_eq(&out.data, &img.data));
    }

    #[test]
    fn a_side_too_long_is_brought_down_its_shape_kept() {
        let img = png(1600, 400);
        let before = img.data.clone();
        let out = fit(&img, &CAPS, 1);
        assert_eq!(dims(&out), (800, 200));
        assert_eq!(out.mime, "image/png", "a screenshot stays lossless");
        assert_eq!(img.data, before, "the original is untouched");
    }

    #[test]
    fn too_many_pixels_shrink_both_sides() {
        let out = fit(&png(800, 800), &CAPS, 1);
        let (w, h) = dims(&out);
        assert!(u64::from(w) * u64::from(h) <= 400_000, "{w}x{h}");
        assert_eq!(w, h);
    }

    #[test]
    fn many_images_hold_every_side_to_the_stricter_limit() {
        assert_eq!(dims(&fit(&png(600, 300), &CAPS, 2)), (600, 300));
        assert_eq!(dims(&fit(&png(600, 300), &CAPS, 3)), (300, 150));
    }

    #[test]
    fn an_image_too_heavy_is_recompressed_then_shrunk() {
        let img = png(700, 500);
        let caps = ImageCaps {
            bytes: 60_000,
            ..CAPS
        };
        assert!(img.data.len() > caps.bytes);
        let out = fit(&img, &caps, 1);
        assert!(out.data.len() <= caps.bytes, "{} bytes", out.data.len());
        assert_eq!(out.mime, "image/jpeg");
    }

    #[test]
    fn a_type_the_apis_lack_is_converted_and_one_unread_is_left() {
        let bmp = {
            let mut out = Cursor::new(Vec::new());
            DynamicImage::ImageRgb8(RgbImage::new(20, 10))
                .write_to(&mut out, ImageFormat::Bmp)
                .unwrap();
            made("image/bmp", out.into_inner())
        };
        let out = fit(&bmp, &CAPS, 1);
        assert_eq!(out.mime, "image/png");
        assert_eq!(dims(&out), (20, 10));
        let junk = made("image/png", b"not an image".to_vec());
        assert_eq!(fit(&junk, &CAPS, 1), junk);
    }

    #[test]
    fn the_type_said_is_the_bytes_and_a_photo_stays_a_jpeg() {
        let photo = {
            let pic = DynamicImage::ImageRgb8(RgbImage::from_fn(1200, 300, |x, _| {
                Rgb([(x % 251) as u8, 90, 160])
            }));
            made("image/png", encode_jpeg(&pic, 85).unwrap())
        };
        let as_is = fit(&photo, &CAPS, 1);
        assert_eq!(
            as_is.mime, "image/jpeg",
            "declared PNG, the bytes are a JPEG"
        );
        let caps = ImageCaps { side: 4000, ..CAPS };
        let smaller = fit(&photo, &ImageCaps { side: 600, ..caps }, 1);
        assert_eq!(
            smaller.mime, "image/jpeg",
            "a photo made smaller stays a JPEG"
        );
        assert_eq!(dims(&smaller), (600, 150));
    }

    #[test]
    fn transparent_pixels_turn_white_in_a_jpeg() {
        let clear = DynamicImage::ImageRgba8(image::RgbaImage::new(4, 4));
        assert_eq!(on_white(&clear).get_pixel(0, 0).0, [255, 255, 255]);
    }

    #[test]
    fn bounds_keep_the_shape_within_both_limits() {
        assert_eq!(bounds(8000, 2000, 4000, u64::MAX), (4000, 1000));
        assert_eq!(bounds(100, 100, 4000, 2500), (50, 50));
        assert_eq!(bounds(10, 1, 1, u64::MAX), (1, 1));
    }
}
