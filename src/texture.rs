use std::borrow::Cow;
use std::collections::HashMap;
use std::io::Cursor;

use crate::error::{Error, Result};
use crate::io::{FileProvider, extension, file_stem};

#[derive(Debug, Clone)]
pub struct Texture<'a> {
    pub name: String,
    /// Lowercase extension including the dot, e.g. ".png".
    pub extension: String,
    pub path: Option<String>,
    /// Original encoded bytes, retained for pass-through embedding.
    pub source: Option<Cow<'a, [u8]>>,
    /// Decoded RGBA8 pixels, when decoding was requested.
    pub pixels: Option<Vec<u8>>,
    pub width: usize,
    pub height: usize,
    pub transparent: bool,
}

impl<'a> Texture<'a> {
    pub fn new(
        name: String,
        extension: String,
        path: Option<String>,
        source: Cow<'a, [u8]>,
    ) -> Self {
        Self {
            name,
            extension,
            path,
            source: Some(source),
            pixels: None,
            width: 0,
            height: 0,
            transparent: false,
        }
    }

    pub fn generated(
        name: String,
        width: usize,
        height: usize,
        pixels: Vec<u8>,
        transparent: bool,
    ) -> Self {
        Self {
            name,
            extension: ".png".to_string(),
            path: None,
            source: None,
            pixels: Some(pixels),
            width,
            height,
            transparent,
        }
    }

    pub fn ensure_source(&mut self) -> Result<()> {
        if self.source.is_none()
            && let Some(pixels) = &self.pixels
            && self.extension == ".png"
        {
            self.source = Some(Cow::Owned(encode_png(
                pixels,
                self.width,
                self.height,
                self.transparent,
            )?));
        }
        if self.source.is_none() {
            return Err(Error::Image(format!(
                "texture '{}' has no encoded source and no PNG pixels",
                self.name
            )));
        }
        Ok(())
    }
}

#[derive(Debug, Default)]
pub struct TextureStore<'a> {
    textures: Vec<Texture<'a>>,
    by_path: HashMap<String, usize>,
}

impl<'a> TextureStore<'a> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.textures.len()
    }

    pub fn is_empty(&self) -> bool {
        self.textures.is_empty()
    }

    pub fn get(&self, id: usize) -> &Texture<'a> {
        &self.textures[id]
    }

    pub fn get_mut(&mut self, id: usize) -> &mut Texture<'a> {
        &mut self.textures[id]
    }

    pub fn into_vec(self) -> Vec<Texture<'a>> {
        self.textures
    }

    pub fn as_slice(&self) -> &[Texture<'a>] {
        &self.textures
    }

    pub fn add(&mut self, texture: Texture<'a>) -> usize {
        let id = self.textures.len();
        self.textures.push(texture);
        id
    }

    /// Load a texture from `path`, reusing an earlier load of the same path.
    ///
    /// The first load wins, matching obj2gltf's per-MTL texture cache.
    pub fn load(
        &mut self,
        provider: &'a dyn FileProvider,
        path: &str,
        decode: bool,
        check_transparency: bool,
        keep_source: bool,
    ) -> Option<usize> {
        let key = path.to_string();
        if let Some(id) = self.by_path.get(&key) {
            return Some(*id);
        }

        let source = provider.read(path)?;
        let ext = extension(path);
        let name = file_stem(path).to_string();
        let mut texture = Texture::new(name, ext.clone(), Some(key.clone()), source);

        match ext.as_str() {
            ".png" => {
                decode_png_texture(&mut texture, decode, check_transparency, keep_source).ok()?;
            }
            ".jpg" | ".jpeg" => {
                decode_jpeg_texture(&mut texture, decode, keep_source).ok()?;
            }
            _ => {}
        }
        let id = self.textures.len();
        self.textures.push(texture);
        self.by_path.insert(key, id);
        Some(id)
    }

    pub fn get_by_path(&self, path: &str) -> Option<usize> {
        self.by_path.get(path).copied()
    }

    /// Release decoded pixel buffers once every material has been converted.
    pub fn clear_pixels(&mut self) {
        for texture in &mut self.textures {
            texture.pixels = None;
        }
    }
}

fn decode_png_texture(
    texture: &mut Texture<'_>,
    decode: bool,
    check_transparency: bool,
    keep_source: bool,
) -> std::result::Result<(), String> {
    if !decode && !check_transparency {
        return Ok(());
    }
    let source = texture.source.as_ref().ok_or("missing PNG source")?;
    let mut decoder = png::Decoder::new(Cursor::new(source.as_ref()));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let original_color = reader.info().color_type;

    // obj2gltf only scans for transparency on original RGBA PNGs.
    let check_alpha = check_transparency && original_color == png::ColorType::Rgba;
    if !decode && !check_alpha {
        return Ok(());
    }

    let buf_size = reader.output_buffer_size().ok_or("PNG output too large")?;
    let mut buf = vec![0u8; buf_size];
    let info = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
    let data = &buf[..info.buffer_size()];
    let rgba = to_rgba(
        data,
        info.color_type,
        info.width as usize,
        info.height as usize,
    )?;

    if check_alpha {
        texture.transparent = rgba.as_chunks::<4>().0.iter().any(|p| p[3] < 255);
    }
    if decode {
        texture.width = info.width as usize;
        texture.height = info.height as usize;
        texture.pixels = Some(rgba);
        if !keep_source {
            texture.source = None;
        }
    }
    Ok(())
}

fn decode_jpeg_texture(
    texture: &mut Texture<'_>,
    decode: bool,
    keep_source: bool,
) -> std::result::Result<(), String> {
    if !decode {
        return Ok(());
    }
    let source = texture.source.as_ref().ok_or("missing JPEG source")?;
    let mut decoder = jpeg_decoder::Decoder::new(Cursor::new(source.as_ref()));
    let pixels = decoder.decode().map_err(|e| e.to_string())?;
    let info = decoder.info().ok_or("missing JPEG info")?;
    let width = info.width as usize;
    let height = info.height as usize;
    let rgba = match info.pixel_format {
        jpeg_decoder::PixelFormat::L8 => {
            let mut out = Vec::with_capacity(width * height * 4);
            for &v in &pixels {
                out.extend_from_slice(&[v, v, v, 255]);
            }
            out
        }
        jpeg_decoder::PixelFormat::RGB24 => {
            let mut out = Vec::with_capacity(width * height * 4);
            for p in pixels.as_chunks::<3>().0 {
                out.extend_from_slice(&[p[0], p[1], p[2], 255]);
            }
            out
        }
        jpeg_decoder::PixelFormat::CMYK32 => {
            let mut out = Vec::with_capacity(width * height * 4);
            for p in pixels.as_chunks::<4>().0 {
                let c = p[0] as f32 / 255.0;
                let m = p[1] as f32 / 255.0;
                let y = p[2] as f32 / 255.0;
                let k = p[3] as f32 / 255.0;
                let r = 255.0 * (1.0 - c) * (1.0 - k);
                let g = 255.0 * (1.0 - m) * (1.0 - k);
                let b = 255.0 * (1.0 - y) * (1.0 - k);
                out.extend_from_slice(&[r as u8, g as u8, b as u8, 255]);
            }
            out
        }
        other => return Err(format!("unsupported JPEG pixel format: {other:?}")),
    };
    texture.width = width;
    texture.height = height;
    texture.pixels = Some(rgba);
    if !keep_source {
        texture.source = None;
    }
    Ok(())
}

fn to_rgba(
    data: &[u8],
    color: png::ColorType,
    width: usize,
    height: usize,
) -> std::result::Result<Vec<u8>, String> {
    let count = width * height;
    match color {
        png::ColorType::Rgba => {
            if data.len() < count * 4 {
                return Err("short RGBA PNG data".into());
            }
            Ok(data[..count * 4].to_vec())
        }
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity(count * 4);
            for p in data.as_chunks::<3>().0.iter().take(count) {
                out.extend_from_slice(&[p[0], p[1], p[2], 255]);
            }
            Ok(out)
        }
        png::ColorType::GrayscaleAlpha => {
            let mut out = Vec::with_capacity(count * 4);
            for p in data.as_chunks::<2>().0.iter().take(count) {
                out.extend_from_slice(&[p[0], p[0], p[0], p[1]]);
            }
            Ok(out)
        }
        png::ColorType::Grayscale => {
            let mut out = Vec::with_capacity(count * 4);
            for &v in data.iter().take(count) {
                out.extend_from_slice(&[v, v, v, 255]);
            }
            Ok(out)
        }
        png::ColorType::Indexed => Err("indexed PNG was not expanded".into()),
    }
}

pub fn encode_png(
    pixels: &[u8],
    width: usize,
    height: usize,
    transparent: bool,
) -> Result<Vec<u8>> {
    if pixels.len() < width * height * 4 {
        return Err(Error::Image("RGB(A) pixel buffer is too short".into()));
    }
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width as u32, height as u32);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_color(if transparent {
            png::ColorType::Rgba
        } else {
            png::ColorType::Rgb
        });
        let mut writer = encoder
            .write_header()
            .map_err(|e| Error::Image(e.to_string()))?;
        if transparent {
            writer
                .write_image_data(&pixels[..width * height * 4])
                .map_err(|e| Error::Image(e.to_string()))?;
        } else {
            let mut rgb = Vec::with_capacity(width * height * 3);
            for p in pixels[..width * height * 4].as_chunks::<4>().0 {
                rgb.extend_from_slice(&[p[0], p[1], p[2]]);
            }
            writer
                .write_image_data(&rgb)
                .map_err(|e| Error::Image(e.to_string()))?;
        }
    }
    Ok(out)
}

pub fn mime_type(extension: &str) -> &'static str {
    match extension {
        ".png" => "image/png",
        ".jpg" | ".jpeg" => "image/jpeg",
        ".gif" => "image/gif",
        ".bmp" => "image/bmp",
        ".webp" => "image/webp",
        ".ktx2" => "image/ktx2",
        ".tga" => "image/x-tga",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_roundtrip_rgba() {
        let px = vec![
            255, 0, 0, 255, 0, 255, 0, 128, 0, 0, 255, 255, 10, 20, 30, 40,
        ];
        let png = encode_png(&px, 2, 2, true).unwrap();
        let mut texture = Texture::new("t".into(), ".png".into(), None, Cow::Owned(png));
        decode_png_texture(&mut texture, true, true, true).unwrap();
        assert_eq!(texture.width, 2);
        assert_eq!(texture.height, 2);
        assert!(texture.transparent);
        assert_eq!(texture.pixels.as_deref(), Some(px.as_slice()));
    }

    #[test]
    fn png_roundtrip_rgb() {
        let px = vec![
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 10, 20, 30, 255,
        ];
        let png = encode_png(&px, 2, 2, false).unwrap();
        let mut texture = Texture::new("t".into(), ".png".into(), None, Cow::Owned(png));
        decode_png_texture(&mut texture, true, false, true).unwrap();
        assert!(!texture.transparent);
        assert_eq!(texture.pixels.as_ref().unwrap()[3], 255);
    }
}
