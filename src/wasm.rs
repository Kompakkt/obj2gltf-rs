use std::sync::atomic::{AtomicUsize, Ordering};

use crate::io::BundleView;
use crate::{Axis, Options, OverridingTextures};

const MAGIC: &[u8; 4] = b"O2GB";
const VERSION: u32 = 1;
/// Bumped whenever the exported function set or result framing changes.
const ABI_VERSION: u32 = 1;
const FLAG_BINARY: u32 = 1 << 0;
const FLAG_CHECK_TRANSPARENCY: u32 = 1 << 1;
const FLAG_DOUBLE_SIDED: u32 = 1 << 2;
const FLAG_SECURE: u32 = 1 << 3;
const FLAG_PACK_OCCLUSION: u32 = 1 << 4;
const FLAG_METALLIC_ROUGHNESS: u32 = 1 << 5;
const FLAG_SPECULAR_GLOSSINESS: u32 = 1 << 6;
const FLAG_UNLIT: u32 = 1 << 7;
const FLAG_WINDING_SANITIZATION: u32 = 1 << 8;

static RESULT_LENGTH: AtomicUsize = AtomicUsize::new(0);

struct Reader<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }

    fn u32(&mut self) -> Result<u32, String> {
        let end = self.offset.checked_add(4).ok_or("bundle offset overflow")?;
        let slice = self.bytes.get(self.offset..end).ok_or("truncated bundle")?;
        self.offset = end;
        Ok(u32::from_le_bytes(slice.try_into().unwrap()))
    }

    fn u8(&mut self) -> Result<u8, String> {
        let value = *self.bytes.get(self.offset).ok_or("truncated bundle")?;
        self.offset += 1;
        Ok(value)
    }

    fn bytes(&mut self, length: usize) -> Result<&'a [u8], String> {
        let end = self
            .offset
            .checked_add(length)
            .ok_or("bundle offset overflow")?;
        let slice = self.bytes.get(self.offset..end).ok_or("truncated bundle")?;
        self.offset = end;
        Ok(slice)
    }

    fn string(&mut self) -> Result<String, String> {
        let length = self.u32()? as usize;
        let bytes = self.bytes(length)?;
        String::from_utf8(bytes.to_vec()).map_err(|e| format!("invalid UTF-8 in bundle: {e}"))
    }

    fn optional_string(&mut self) -> Result<Option<String>, String> {
        let length = self.u32()? as usize;
        if length == 0 {
            return Ok(None);
        }
        let bytes = self.bytes(length)?;
        Ok(Some(
            String::from_utf8(bytes.to_vec())
                .map_err(|e| format!("invalid UTF-8 in bundle: {e}"))?,
        ))
    }
}

fn parse_bundle(input: &[u8]) -> Result<(BundleView<'_>, String, Options), String> {
    let mut reader = Reader::new(input);
    if reader.bytes(4)? != MAGIC {
        return Err("invalid bundle magic".to_string());
    }
    let version = reader.u32()?;
    if version != VERSION {
        return Err(format!("unsupported bundle version {version}"));
    }
    let obj_path = reader.string()?;
    let file_count = reader.u32()? as usize;
    let mut bundle = BundleView::new();
    for _ in 0..file_count {
        let path = reader.string()?;
        let length = reader.u32()? as usize;
        let data = reader.bytes(length)?;
        bundle.insert(path, data);
    }

    let flags = reader.u32()?;
    let input_up_axis = match reader.u8()? {
        0 => Axis::X,
        1 => Axis::Y,
        2 => Axis::Z,
        other => return Err(format!("invalid input axis {other}")),
    };
    let output_up_axis = match reader.u8()? {
        0 => Axis::X,
        1 => Axis::Y,
        2 => Axis::Z,
        other => return Err(format!("invalid output axis {other}")),
    };

    let overrides = OverridingTextures {
        metallic_roughness_occlusion: reader.optional_string()?,
        specular_glossiness: reader.optional_string()?,
        occlusion: reader.optional_string()?,
        normal: reader.optional_string()?,
        base_color: reader.optional_string()?,
        emissive: reader.optional_string()?,
        alpha: reader.optional_string()?,
    };

    if flags & FLAG_BINARY == 0 {
        return Err("the WASM ABI currently supports GLB output only".to_string());
    }

    let options = Options {
        binary: true,
        check_transparency: flags & FLAG_CHECK_TRANSPARENCY != 0,
        double_sided_material: flags & FLAG_DOUBLE_SIDED != 0,
        secure: flags & FLAG_SECURE != 0,
        pack_occlusion: flags & FLAG_PACK_OCCLUSION != 0,
        metallic_roughness: flags & FLAG_METALLIC_ROUGHNESS != 0,
        specular_glossiness: flags & FLAG_SPECULAR_GLOSSINESS != 0,
        unlit: flags & FLAG_UNLIT != 0,
        triangle_winding_order_sanitization: flags & FLAG_WINDING_SANITIZATION != 0,
        input_up_axis,
        output_up_axis,
        overrides,
        generator: "obj2gltf-rs".to_string(),
        ..Options::default()
    };

    Ok((bundle, obj_path, options))
}

fn result_buffer(payload: &[u8], status: u8) -> Box<[u8]> {
    let mut result = Vec::with_capacity(5 + payload.len());
    result.push(status);
    result.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    result.extend_from_slice(payload);
    result.into_boxed_slice()
}

#[unsafe(no_mangle)]
pub extern "C" fn o2g_abi_version() -> u32 {
    ABI_VERSION
}

#[unsafe(no_mangle)]
pub extern "C" fn o2g_alloc(length: usize) -> *mut u8 {
    if length == 0 {
        return std::ptr::null_mut();
    }
    let mut buffer = Vec::<u8>::with_capacity(length);
    let pointer = buffer.as_mut_ptr();
    std::mem::forget(buffer);
    pointer
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn o2g_free(pointer: *mut u8, length: usize) {
    if !pointer.is_null() && length > 0 {
        unsafe { drop(Vec::from_raw_parts(pointer, 0, length)) };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn o2g_convert(pointer: *const u8, length: usize) -> *mut u8 {
    if pointer.is_null() {
        return leak_result(result_buffer(b"null input pointer", 1));
    }
    let input = unsafe { std::slice::from_raw_parts(pointer, length) };
    let result = match parse_bundle(input).and_then(|(bundle, obj_path, options)| {
        crate::convert(&bundle, &obj_path, &options)
            .map_err(|error| error.to_string())
            .and_then(|conversion| {
                conversion
                    .glb
                    .ok_or_else(|| "conversion produced no GLB".to_string())
            })
    }) {
        Ok(glb) => result_buffer(&glb, 0),
        Err(message) => result_buffer(message.as_bytes(), 1),
    };
    leak_result(result)
}

fn leak_result(buffer: Box<[u8]>) -> *mut u8 {
    let length = buffer.len();
    RESULT_LENGTH.store(length, Ordering::SeqCst);
    Box::into_raw(buffer) as *mut u8
}

#[unsafe(no_mangle)]
pub extern "C" fn o2g_result_len() -> usize {
    RESULT_LENGTH.load(Ordering::SeqCst)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn o2g_result_free(pointer: *mut u8, length: usize) {
    if !pointer.is_null() && length > 0 {
        unsafe {
            drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(
                pointer, length,
            )))
        };
    }
}
