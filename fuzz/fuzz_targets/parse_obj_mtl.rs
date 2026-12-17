#![no_main]

use libfuzzer_sys::fuzz_target;
use obj2gltf_rs::io::BundleProvider;
use obj2gltf_rs::{Options, convert};

fuzz_target!(|data: &[u8]| {
    let Some((&mode, payload)) = data.split_first() else {
        return;
    };
    let split = payload.len() / 3;
    let (obj_bytes, rest) = payload.split_at(split);
    let split = rest.len() / 2;
    let (mtl_bytes, texture_bytes) = rest.split_at(split);

    let texture_name = if mode & 1 == 0 { "tex.png" } else { "tex.jpg" };
    let mut obj = b"mtllib model.mtl\nusemtl fuzz\n".to_vec();
    obj.extend_from_slice(obj_bytes);
    let mut mtl = format!("newmtl fuzz\nmap_Kd {texture_name}\n").into_bytes();
    mtl.extend_from_slice(mtl_bytes);

    let mut bundle = BundleProvider::new();
    bundle.insert("model.obj", obj);
    bundle.insert("model.mtl", mtl);
    bundle.insert(texture_name, texture_bytes.to_vec());

    let mut options = Options {
        binary: true,
        ..Options::default()
    };
    match mode % 6 {
        0 => {}
        1 => options.check_transparency = true,
        2 => options.double_sided_material = true,
        3 => options.metallic_roughness = true,
        4 => options.specular_glossiness = true,
        5 => options.pack_occlusion = true,
        _ => unreachable!(),
    }
    let _ = convert(&bundle, "model.obj", &options);
});
