//! Pixel encoding helpers: straight sRGB 8-bit ⇄ premultiplied linear, PNG and JPEG.

use crate::FormatError;
use onepaint_color::{linear_to_srgb, srgb_to_linear};

fn q8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round_ties_even() as u8
}

/// Premultiplied linear → straight sRGB 8-bit (happypaint `pixelsToCanvas`).
pub fn premul_linear_to_srgb8(p: [f32; 4]) -> [u8; 4] {
    let a = p[3].clamp(0.0, 1.0);
    if a <= 0.0 {
        return [0, 0, 0, 0];
    }
    [q8(linear_to_srgb(p[0] / a)), q8(linear_to_srgb(p[1] / a)), q8(linear_to_srgb(p[2] / a)), q8(a)]
}

/// Straight sRGB 8-bit → premultiplied linear.
pub fn srgb8_to_premul_linear(c: [u8; 4]) -> [f32; 4] {
    let a = c[3] as f32 / 255.0;
    let l = |v: u8| srgb_to_linear(v as f32 / 255.0) * a;
    [l(c[0]), l(c[1]), l(c[2]), a]
}

/// Decode any PNG to straight RGBA8.
pub fn decode_png_rgba8(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), FormatError> {
    let err = |e: png::DecodingError| FormatError::Image(e.to_string());
    let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
    dec.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = dec.read_info().map_err(err)?;
    let mut buf = vec![0; reader.output_buffer_size().ok_or_else(|| FormatError::Image("png too large".into()))?];
    let info = reader.next_frame(&mut buf).map_err(err)?;
    let (w, h) = (info.width, info.height);
    let px = &buf[..info.buffer_size()];
    let n = (w * h) as usize;
    let out = match info.color_type {
        png::ColorType::Rgba => px.to_vec(),
        png::ColorType::Rgb => px.as_chunks::<3>().0.iter().flat_map(|c| [c[0], c[1], c[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => px.as_chunks::<2>().0.iter().flat_map(|c| [c[0], c[0], c[0], c[1]]).collect(),
        png::ColorType::Grayscale => px.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::Indexed => return Err(FormatError::Image("unexpanded palette png".into())),
    };
    if out.len() != n * 4 {
        return Err(FormatError::Image("png size mismatch".into()));
    }
    Ok((w, h, out))
}

pub fn encode_png_rgba8(w: u32, h: u32, rgba: &[u8]) -> Result<Vec<u8>, FormatError> {
    let err = |e: png::EncodingError| FormatError::Image(e.to_string());
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Fast);
        enc.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
        let mut wr = enc.write_header().map_err(err)?;
        wr.write_image_data(rgba).map_err(err)?;
    }
    Ok(out)
}

/// Encode straight RGB8 as JPEG.
pub fn encode_jpeg_rgb8(w: u16, h: u16, rgb: &[u8], quality: u8) -> Result<Vec<u8>, FormatError> {
    let mut out = Vec::new();
    jpeg_encoder::Encoder::new(&mut out, quality)
        .encode(rgb, w, h, jpeg_encoder::ColorType::Rgb)
        .map_err(|e| FormatError::Image(e.to_string()))?;
    Ok(out)
}

/// A flattened premultiplied-linear canvas as straight sRGB RGBA8.
pub fn flatten_to_srgb8(px: &[f32]) -> Vec<u8> {
    flatten_to_srgb8_in(px, onepaint_color::Space::Linear)
}

/// [`flatten_to_srgb8`] for pixels in a document `space` (spec 50).
pub fn flatten_to_srgb8_in(px: &[f32], space: onepaint_color::Space) -> Vec<u8> {
    px.as_chunks::<4>().0.iter().flat_map(|p| space.to_srgb8([p[0], p[1], p[2], p[3]])).collect()
}

/// Downscaled thumbnail fitted inside `max_w × max_h` (never upscaled), over white, as JPEG q80.
pub fn thumbnail_jpeg(px: &[f32], w: u32, h: u32, max_w: u32, max_h: u32) -> Result<Vec<u8>, FormatError> {
    thumbnail_jpeg_in(px, w, h, max_w, max_h, onepaint_color::Space::Linear)
}

/// [`thumbnail_jpeg`] for pixels in a document `space` (spec 50).
pub fn thumbnail_jpeg_in(px: &[f32], w: u32, h: u32, max_w: u32, max_h: u32, space: onepaint_color::Space) -> Result<Vec<u8>, FormatError> {
    thumbnail(w, h, max_w, max_h, space, |i| [px[i], px[i + 1], px[i + 2], px[i + 3]])
}

/// Linear Display P3 → linear sRGB.
const P3_TO_SRGB: [[f32; 3]; 3] =
    [[1.224_940_1, -0.224_940_4, 0.0], [-0.042_056_9, 1.042_057_1, 0.0], [-0.019_637_6, -0.078_636_1, 1.098_273_5]];

/// [`thumbnail_jpeg`] of a picture already in straight 8-bit RGBA (Display P3 if `p3`).
pub fn thumbnail_of_rgba8(rgba: &[u8], w: u32, h: u32, max_w: u32, max_h: u32, p3: bool) -> Result<Vec<u8>, FormatError> {
    if rgba.len() != w as usize * h as usize * 4 || rgba.is_empty() {
        return Err(FormatError::Image("thumbnail size mismatch".into()));
    }
    let linear: [f32; 256] = std::array::from_fn(|v| srgb_to_linear(v as f32 / 255.0));
    thumbnail(w, h, max_w, max_h, onepaint_color::Space::Linear, |i| {
        let a = rgba[i + 3] as f32 / 255.0;
        let c = [0, 1, 2].map(|k| linear[rgba[i + k] as usize] * a);
        let [r, g, b] = if p3 { P3_TO_SRGB.map(|m| m[0] * c[0] + m[1] * c[1] + m[2] * c[2]) } else { c };
        [r, g, b, a]
    })
}

/// `at(i)`: the premultiplied pixel whose four values start at `i`.
fn thumbnail(
    w: u32,
    h: u32,
    max_w: u32,
    max_h: u32,
    space: onepaint_color::Space,
    at: impl Fn(usize) -> [f32; 4],
) -> Result<Vec<u8>, FormatError> {
    let scale = (max_w as f64 / w as f64).min(max_h as f64 / h as f64).min(1.0);
    let (tw, th) = (((w as f64 * scale).round() as u32).max(1), ((h as f64 * scale).round() as u32).max(1));
    let mut rgb = Vec::with_capacity((tw * th * 3) as usize);
    for y in 0..th {
        for x in 0..tw {
            // Box filter over the source footprint.
            let (x0, x1) = ((x as f64 / scale) as u32, (((x + 1) as f64 / scale) as u32).clamp(x + 1, w));
            let (y0, y1) = ((y as f64 / scale) as u32, (((y + 1) as f64 / scale) as u32).clamp(y + 1, h));
            let (x0, y0) = (x0.min(w - 1), y0.min(h - 1));
            let mut acc = [0.0f32; 4];
            let mut n = 0.0;
            for sy in y0..y1.max(y0 + 1) {
                for sx in x0..x1.max(x0 + 1) {
                    for (sum, v) in acc.iter_mut().zip(at((sy as usize * w as usize + sx as usize) * 4)) {
                        *sum += v;
                    }
                    n += 1.0;
                }
            }
            let p = acc.map(|v| v / n);
            let over = [p[0] + 1.0 - p[3], p[1] + 1.0 - p[3], p[2] + 1.0 - p[3], 1.0];
            let s = space.to_srgb8(over);
            rgb.extend_from_slice(&s[..3]);
        }
    }
    encode_jpeg_rgb8(tw as u16, th as u16, &rgb, 80)
}

/// A decoded raster image: straight-alpha sRGB RGBA8, row-major.
#[derive(Clone, Debug, PartialEq)]
pub struct DecodedImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Decode PNG, JPEG, WebP, BMP, GIF or TIFF (format sniffed from the bytes).
/// An embedded RGB ICC profile is converted to sRGB (as browsers do).
pub fn decode_image(bytes: &[u8]) -> Result<DecodedImage, FormatError> {
    use image::ImageDecoder;
    let err = |e: image::ImageError| FormatError::Image(e.to_string());
    let reader =
        image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().map_err(|e| FormatError::Image(e.to_string()))?;
    let mut dec = reader.into_decoder().map_err(err)?;
    let icc = dec.icc_profile().ok().flatten();
    let img = image::DynamicImage::from_decoder(dec).map_err(err)?;
    let mut rgba = img.to_rgba8().into_raw();
    if let Some(p) = icc {
        onepaint_color::icc::rgba8_to_srgb(&p, &mut rgba);
    }
    Ok(DecodedImage { width: img.width(), height: img.height(), rgba })
}

/// Scale down (never up) to fit `max` on the longer side, with high-quality
/// filtering (an imported pattern tile, `utils/pattern-import.ts`).
pub fn fit_image(img: DecodedImage, max: u32) -> DecodedImage {
    let k = (max as f64 / img.width.max(img.height).max(1) as f64).min(1.0);
    if k >= 1.0 {
        return img;
    }
    let (w, h) = (((img.width as f64 * k).round() as u32).max(1), ((img.height as f64 * k).round() as u32).max(1));
    let Some(src) = image::RgbaImage::from_raw(img.width, img.height, img.rgba.clone()) else { return img };
    let out = image::imageops::resize(&src, w, h, image::imageops::FilterType::CatmullRom);
    DecodedImage { width: w, height: h, rgba: out.into_raw() }
}

/// Place a decoded image into a new surface with its top-left at (x, y),
/// converting to premultiplied linear light.
pub fn image_to_surface(img: &DecodedImage, x: i32, y: i32) -> onepaint_raster::Surface {
    image_to_surface_in(img, x, y, onepaint_color::Space::Linear)
}

/// [`image_to_surface`] for a document in `space` (spec 50).
pub fn image_to_surface_in(img: &DecodedImage, x: i32, y: i32, space: onepaint_color::Space) -> onepaint_raster::Surface {
    let mut s = onepaint_raster::Surface::new();
    let mut data = Vec::with_capacity(img.rgba.len());
    for p in img.rgba.as_chunks::<4>().0.iter() {
        data.extend_from_slice(&space.from_srgb8([p[0], p[1], p[2], p[3]]));
    }
    s.write_rect(onepaint_raster::Rect::new(x, y, img.width as i32, img.height as i32), &data);
    s
}

/// Animated GIF from RGBA8 frames: infinite loop, `round(100/fps)` cs per frame.
pub fn encode_gif(width: u32, height: u32, frames: &[Vec<u8>], fps: f64) -> Result<Vec<u8>, FormatError> {
    use image::codecs::gif::{GifEncoder, Repeat};
    let cs = (100.0 / fps.max(1.0)).round().max(1.0) as u32;
    let mut out = Vec::new();
    {
        let mut enc = GifEncoder::new_with_speed(&mut out, 10);
        enc.set_repeat(Repeat::Infinite).map_err(|e| FormatError::Image(e.to_string()))?;
        for f in frames {
            let buf = image::RgbaImage::from_raw(width, height, f.clone()).ok_or_else(|| FormatError::Image("frame size".into()))?;
            let frame = image::Frame::from_parts(buf, 0, 0, image::Delay::from_numer_denom_ms(cs * 10, 1));
            enc.encode_frame(frame).map_err(|e| FormatError::Image(e.to_string()))?;
        }
    }
    Ok(out)
}
