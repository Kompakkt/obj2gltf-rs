use std::path::{Path, PathBuf};
use std::process::ExitCode;

use obj2gltf_rs::{Axis, Options};

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let mut input = None;
    let mut output = None;
    let mut binary = false;
    let mut options = Options::default();
    let mut index = 0;
    let values: Vec<String> = std::env::args().skip(1).collect();

    while index < values.len() {
        let arg = &values[index];
        match arg.as_str() {
            "-h" | "--help" => {
                print_help();
                return Ok(());
            }
            "-i" | "--input" => {
                index += 1;
                input = values.get(index).cloned();
            }
            "-o" | "--output" => {
                index += 1;
                output = values.get(index).cloned();
            }
            "-b" | "--binary" => binary = true,
            "--separate" => options.separate = true,
            "--separateTextures" | "--separate-textures" => options.separate_textures = true,
            "--checkTransparency" | "--check-transparency" => options.check_transparency = true,
            "--doubleSidedMaterial" | "--double-sided-material" => {
                options.double_sided_material = true
            }
            "--secure" => options.secure = true,
            "--packOcclusion" | "--pack-occlusion" => options.pack_occlusion = true,
            "--metallicRoughness" | "--metallic-roughness" => options.metallic_roughness = true,
            "--specularGlossiness" | "--specular-glossiness" => options.specular_glossiness = true,
            "--unlit" => options.unlit = true,
            "--triangleWindingOrderSanitization" | "--triangle-winding-order-sanitization" => {
                options.triangle_winding_order_sanitization = true
            }
            "--inputUpAxis" | "--input-up-axis" => {
                index += 1;
                let value = values.get(index).ok_or("missing value for inputUpAxis")?;
                options.input_up_axis = Axis::parse(value).map_err(|e| e.to_string())?;
            }
            "--outputUpAxis" | "--output-up-axis" => {
                index += 1;
                let value = values.get(index).ok_or("missing value for outputUpAxis")?;
                options.output_up_axis = Axis::parse(value).map_err(|e| e.to_string())?;
            }
            "--metallicRoughnessOcclusionTexture" | "--metallic-roughness-occlusion-texture" => {
                index += 1;
                options.overrides.metallic_roughness_occlusion = values.get(index).cloned();
            }
            "--specularGlossinessTexture" | "--specular-glossiness-texture" => {
                index += 1;
                options.overrides.specular_glossiness = values.get(index).cloned();
            }
            "--occlusionTexture" | "--occlusion-texture" => {
                index += 1;
                options.overrides.occlusion = values.get(index).cloned();
            }
            "--normalTexture" | "--normal-texture" => {
                index += 1;
                options.overrides.normal = values.get(index).cloned();
            }
            "--baseColorTexture" | "--base-color-texture" => {
                index += 1;
                options.overrides.base_color = values.get(index).cloned();
            }
            "--emissiveTexture" | "--emissive-texture" => {
                index += 1;
                options.overrides.emissive = values.get(index).cloned();
            }
            "--alphaTexture" | "--alpha-texture" => {
                index += 1;
                options.overrides.alpha = values.get(index).cloned();
            }
            _ => {
                if arg.starts_with('-') {
                    return Err(format!("unknown option: {arg}"));
                }
                if input.is_none() {
                    input = Some(arg.clone());
                } else if output.is_none() {
                    output = Some(arg.clone());
                } else {
                    return Err(format!("unexpected argument: {arg}"));
                }
            }
        }
        index += 1;
    }

    let input = input.ok_or("input OBJ path is required")?;
    let input =
        std::fs::canonicalize(&input).map_err(|e| format!("cannot read input '{input}': {e}"))?;
    let output_path = output.map(PathBuf::from).unwrap_or_else(|| {
        let mut path = input.clone();
        path.set_extension(if binary { "glb" } else { "gltf" });
        path
    });
    if output_path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("glb"))
    {
        binary = true;
    }
    options.binary = binary;

    let provider = obj2gltf_rs::io::FsProvider;
    let input_string = input.to_string_lossy().into_owned();
    let conversion =
        obj2gltf_rs::convert(&provider, &input_string, &options).map_err(|e| e.to_string())?;

    for warning in &conversion.warnings {
        eprintln!("warning: {warning}");
    }

    let output_dir = output_path.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(output_dir).map_err(|e| e.to_string())?;

    if let Some(glb) = &conversion.glb {
        std::fs::write(&output_path, glb).map_err(|e| e.to_string())?;
    } else if let Some(gltf) = &conversion.gltf {
        std::fs::write(&output_path, gltf).map_err(|e| e.to_string())?;
    }

    for resource in conversion.buffers.iter().chain(conversion.images.iter()) {
        std::fs::write(output_dir.join(&resource.name), &resource.data)
            .map_err(|e| format!("cannot write {}: {e}", resource.name))?;
    }

    println!("wrote {}", output_path.display());
    Ok(())
}

fn print_help() {
    println!(
        "obj2gltf-rs - convert OBJ to glTF 2.0\n\n\
         Usage: obj2gltf-rs -i <input.obj> [-o <output.glb|output.gltf>] [options]\n\n\
         Options:\n\
           -b, --binary                         write GLB\n\
               --separate                       write separate buffers and textures\n\
               --separateTextures               write separate textures\n\
               --checkTransparency              scan textures for transparency\n\
               --doubleSidedMaterial            force double-sided materials\n\
               --secure                         disallow reads outside the OBJ directory\n\
               --packOcclusion                  pack occlusion into metallicRoughness\n\
               --metallicRoughness              treat MTL values as metallic-roughness\n\
               --specularGlossiness             output KHR_materials_pbrSpecularGlossiness\n\
               --unlit                          output KHR_materials_unlit\n\
               --inputUpAxis <X|Y|Z>            default Y\n\
               --outputUpAxis <X|Y|Z>           default Y\n\
               --triangleWindingOrderSanitization\n\
               --baseColorTexture <path>\n\
               --normalTexture <path>\n\
               --emissiveTexture <path>\n\
               --alphaTexture <path>\n\
               --occlusionTexture <path>\n\
               --metallicRoughnessOcclusionTexture <path>\n\
               --specularGlossinessTexture <path>"
    );
}
