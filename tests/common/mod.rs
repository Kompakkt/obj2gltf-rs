use std::io::Cursor;

use serde_json::Value;

pub fn parse_glb(bytes: &[u8]) -> (Value, Vec<u8>) {
    assert_eq!(&bytes[0..4], b"glTF");
    let version = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
    assert_eq!(version, 2);
    let total = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
    assert_eq!(total, bytes.len());
    let json_length = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    assert_eq!(&bytes[16..20], b"JSON");
    let json: Value = serde_json::from_slice(&bytes[20..20 + json_length]).unwrap();
    let offset = 20 + json_length;
    let bin_length = u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap()) as usize;
    assert_eq!(&bytes[offset + 4..offset + 8], b"BIN\0");
    let bin = bytes[offset + 8..offset + 8 + bin_length].to_vec();
    (json, bin)
}

pub fn normalize(value: &Value) -> Value {
    match value {
        Value::Number(number) => {
            if let Some(value) = number.as_f64()
                && value.fract() == 0.0
                && value.abs() < 9e15
            {
                return Value::from(value as i64);
            }
            value.clone()
        }
        Value::Array(values) => Value::Array(values.iter().map(normalize).collect()),
        Value::Object(map) => {
            let mut result = serde_json::Map::new();
            for (key, value) in map {
                if key == "generator" {
                    continue;
                }
                result.insert(key.clone(), normalize(value));
            }
            Value::Object(result)
        }
        other => other.clone(),
    }
}

pub fn accessor_bytes(json: &Value, bin: &[u8], index: usize) -> Vec<u8> {
    let accessor = &json["accessors"][index];
    let buffer_view = &json["bufferViews"][accessor["bufferView"].as_u64().unwrap() as usize];
    let start = buffer_view["byteOffset"].as_u64().unwrap_or(0) as usize
        + accessor["byteOffset"].as_u64().unwrap_or(0) as usize;
    let components = match accessor["type"].as_str().unwrap() {
        "SCALAR" => 1,
        "VEC2" => 2,
        "VEC3" => 3,
        "VEC4" => 4,
        other => panic!("unexpected accessor type {other}"),
    };
    let component_size = match accessor["componentType"].as_u64().unwrap() {
        5120 | 5121 => 1,
        5122 | 5123 => 2,
        5125 | 5126 => 4,
        other => panic!("unexpected component type {other}"),
    };
    let length = accessor["count"].as_u64().unwrap() as usize * components * component_size;
    bin[start..start + length].to_vec()
}

pub fn image_bytes(json: &Value, bin: &[u8], index: usize) -> Vec<u8> {
    let image = &json["images"][index];
    if let Some(buffer_view_index) = image["bufferView"].as_u64() {
        let buffer_view = &json["bufferViews"][buffer_view_index as usize];
        let start = buffer_view["byteOffset"].as_u64().unwrap_or(0) as usize;
        let length = buffer_view["byteLength"].as_u64().unwrap() as usize;
        return bin[start..start + length].to_vec();
    }
    let uri = image["uri"].as_str().unwrap();
    if let Some(data) = uri.strip_prefix("data:") {
        use base64::Engine;
        return base64::engine::general_purpose::STANDARD
            .decode(data.split_once(',').unwrap().1)
            .unwrap();
    }
    std::fs::read(uri).unwrap()
}

pub fn decode_image(bytes: &[u8], mime: &str) -> (usize, usize, Vec<u8>) {
    if mime == "image/png" {
        let mut decoder = png::Decoder::new(Cursor::new(bytes));
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder.read_info().unwrap();
        let mut buffer = vec![0u8; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut buffer).unwrap();
        let data = &buffer[..info.buffer_size()];
        let width = info.width as usize;
        let height = info.height as usize;
        let count = width * height;
        let rgba = match info.color_type {
            png::ColorType::Rgba => data[..count * 4].to_vec(),
            png::ColorType::Rgb => data
                .as_chunks::<3>()
                .0
                .iter()
                .take(count)
                .flat_map(|p| [p[0], p[1], p[2], 255])
                .collect(),
            png::ColorType::GrayscaleAlpha => data
                .as_chunks::<2>()
                .0
                .iter()
                .take(count)
                .flat_map(|p| [p[0], p[0], p[0], p[1]])
                .collect(),
            png::ColorType::Grayscale => data
                .iter()
                .take(count)
                .flat_map(|&v| [v, v, v, 255])
                .collect(),
            other => panic!("unexpected PNG color type {other:?}"),
        };
        (width, height, rgba)
    } else if mime == "image/jpeg" {
        let mut decoder = jpeg_decoder::Decoder::new(Cursor::new(bytes));
        let pixels = decoder.decode().unwrap();
        let info = decoder.info().unwrap();
        let width = info.width as usize;
        let height = info.height as usize;
        let rgba = match info.pixel_format {
            jpeg_decoder::PixelFormat::RGB24 => pixels
                .as_chunks::<3>()
                .0
                .iter()
                .flat_map(|p| [p[0], p[1], p[2], 255])
                .collect(),
            jpeg_decoder::PixelFormat::L8 => pixels.iter().flat_map(|&v| [v, v, v, 255]).collect(),
            other => panic!("unexpected JPEG pixel format {other:?}"),
        };
        (width, height, rgba)
    } else {
        panic!("unexpected image mime type {mime}")
    }
}

/// Compare two GLBs. Generated PNGs may have different compressed bytes, so
/// buffer offsets and lengths are excluded from the JSON comparison and image
/// pixels are compared after decoding.
pub fn compare_glb(
    reference: &[u8],
    ours: &[u8],
    compare_image_pixels: bool,
) -> Result<(), String> {
    let (reference_json, reference_bin) = parse_glb(reference);
    let (our_json, our_bin) = parse_glb(ours);

    let our_accessors = our_json["accessors"].as_array().unwrap().len();
    let reference_accessors = reference_json["accessors"].as_array().unwrap().len();
    if our_accessors != reference_accessors {
        return Err(format!(
            "accessor count {our_accessors} != {reference_accessors}"
        ));
    }
    for index in 0..our_accessors {
        if normalize(&our_json["accessors"][index])
            != normalize(&reference_json["accessors"][index])
        {
            return Err(format!("accessor {index} metadata differs"));
        }
        if accessor_bytes(&our_json, &our_bin, index)
            != accessor_bytes(&reference_json, &reference_bin, index)
        {
            return Err(format!("accessor {index} data differs"));
        }
    }

    let mut our_compare = our_json.clone();
    let mut reference_compare = reference_json.clone();
    our_compare.as_object_mut().unwrap().remove("buffers");
    our_compare.as_object_mut().unwrap().remove("bufferViews");
    reference_compare.as_object_mut().unwrap().remove("buffers");
    reference_compare
        .as_object_mut()
        .unwrap()
        .remove("bufferViews");
    if normalize(&our_compare) != normalize(&reference_compare) {
        return Err(format!(
            "JSON differs\nours: {}\nreference: {}",
            serde_json::to_string_pretty(&normalize(&our_compare)).unwrap(),
            serde_json::to_string_pretty(&normalize(&reference_compare)).unwrap()
        ));
    }

    let images = our_json["images"].as_array().map_or(0, Vec::len);
    let reference_images = reference_json["images"].as_array().map_or(0, Vec::len);
    if images != reference_images {
        return Err(format!("image count {images} != {reference_images}"));
    }
    for index in 0..images {
        let our_image = &our_json["images"][index];
        let reference_image = &reference_json["images"][index];
        if our_image["name"] != reference_image["name"] {
            return Err(format!("image {index} name differs"));
        }
        if our_image["mimeType"] != reference_image["mimeType"] {
            return Err(format!("image {index} mime type differs"));
        }
        let Some(mime) = our_image["mimeType"].as_str() else {
            continue;
        };
        let ours = decode_image(&image_bytes(&our_json, &our_bin, index), mime);
        let reference = decode_image(&image_bytes(&reference_json, &reference_bin, index), mime);
        if ours.0 != reference.0 || ours.1 != reference.1 {
            return Err(format!(
                "image {index} dimensions {}x{} != {}x{}",
                ours.0, ours.1, reference.0, reference.1
            ));
        }
        if compare_image_pixels && ours.2 != reference.2 {
            return Err(format!("image {index} pixels differ"));
        }
    }
    Ok(())
}
