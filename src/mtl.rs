use std::collections::HashMap;

use crate::Options;
use crate::error::Result;
use crate::io::{FileProvider, file_name, is_outside, join_path, parent_dir};
use crate::texture::{Texture, TextureStore};

#[derive(Debug, Clone)]
pub struct RawMaterial {
    pub name: String,
    pub ambient_color: [f64; 4],
    pub emissive_color: [f64; 4],
    pub diffuse_color: [f64; 4],
    pub specular_color: [f64; 4],
    pub specular_shininess: f64,
    pub alpha: f64,
    pub ambient_texture: Option<String>,
    pub emissive_texture: Option<String>,
    pub diffuse_texture: Option<String>,
    pub specular_texture: Option<String>,
    pub specular_shininess_texture: Option<String>,
    pub normal_texture: Option<String>,
    pub alpha_texture: Option<String>,
}

impl RawMaterial {
    pub fn new(name: String, options: &Options) -> Self {
        Self {
            name,
            ambient_color: [0.0, 0.0, 0.0, 1.0],
            emissive_color: [0.0, 0.0, 0.0, 1.0],
            diffuse_color: [0.5, 0.5, 0.5, 1.0],
            specular_color: [0.0, 0.0, 0.0, 1.0],
            specular_shininess: if options.metallic_roughness { 1.0 } else { 0.0 },
            alpha: 1.0,
            ambient_texture: None,
            emissive_texture: None,
            diffuse_texture: None,
            specular_texture: None,
            specular_shininess_texture: None,
            normal_texture: None,
            alpha_texture: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct PbrValues {
    pub base_color_texture: Option<usize>,
    pub metallic_roughness_texture: Option<usize>,
    pub base_color_factor: [f64; 4],
    pub metallic_factor: f64,
    pub roughness_factor: f64,
}

#[derive(Debug, Clone)]
pub struct SgValues {
    pub diffuse_texture: Option<usize>,
    pub specular_glossiness_texture: Option<usize>,
    pub diffuse_factor: [f64; 4],
    pub specular_factor: [f64; 3],
    pub glossiness_factor: f64,
}

#[derive(Debug, Clone)]
pub enum MaterialKind {
    MetallicRoughness(PbrValues),
    SpecularGlossiness(SgValues),
}

#[derive(Debug, Clone)]
pub struct GltfMaterial {
    pub name: String,
    pub kind: MaterialKind,
    pub emissive_texture: Option<usize>,
    pub normal_texture: Option<usize>,
    pub occlusion_texture: Option<usize>,
    pub emissive_factor: [f64; 3],
    pub alpha_mode: &'static str,
    pub double_sided: bool,
}

impl GltfMaterial {
    pub fn texture_ids_mut(&mut self) -> Vec<&mut Option<usize>> {
        let mut ids = vec![
            &mut self.emissive_texture,
            &mut self.normal_texture,
            &mut self.occlusion_texture,
        ];
        match &mut self.kind {
            MaterialKind::MetallicRoughness(pbr) => {
                ids.push(&mut pbr.base_color_texture);
                ids.push(&mut pbr.metallic_roughness_texture);
            }
            MaterialKind::SpecularGlossiness(sg) => {
                ids.push(&mut sg.diffuse_texture);
                ids.push(&mut sg.specular_glossiness_texture);
            }
        }
        ids
    }

    pub fn remove_textures(&mut self) {
        for id in self.texture_ids_mut() {
            *id = None;
        }
    }

    pub fn remap_texture_ids(&mut self, offset: usize) {
        for value in self.texture_ids_mut().into_iter().flatten() {
            *value += offset;
        }
    }
}

/// Load and parse one MTL file. Textures are loaded into a fresh store so
/// that textures from different MTL files stay distinct, matching obj2gltf.
pub fn load_mtl<'a>(
    provider: &'a dyn FileProvider,
    mtl_path: &str,
    options: &Options,
    warnings: &mut Vec<String>,
) -> Result<(Vec<GltfMaterial>, Vec<Texture<'a>>)> {
    let Some(bytes) = provider.read(mtl_path) else {
        return Ok((Vec::new(), Vec::new()));
    };
    let text = String::from_utf8_lossy(&bytes);
    let text = text.trim_start_matches('\u{feff}');
    let mtl_dir = parent_dir(mtl_path);
    let mut materials: Vec<RawMaterial> = Vec::new();
    let mut current: Option<RawMaterial> = None;

    for (index, raw_line) in text.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let line_no = index + 1;

        if starts_with_ci(line, "newmtl") {
            if let Some(material) = current.take() {
                materials.push(material);
            }
            let name = slice_after(line, 7).trim().to_string();
            current = Some(RawMaterial::new(name, options));
            continue;
        }

        let Some(material) = current.as_mut() else {
            continue;
        };

        if let Some(rest) = keyword_rest_ci(line, "Ka ") {
            material.ambient_color = parse_color(rest);
        } else if let Some(rest) = keyword_rest_ci(line, "Ke ") {
            material.emissive_color = parse_color(rest);
        } else if let Some(rest) = keyword_rest_ci(line, "Kd ") {
            material.diffuse_color = parse_color(rest);
        } else if let Some(rest) = keyword_rest_ci(line, "Ks ") {
            material.specular_color = parse_color(rest);
        } else if let Some(rest) = keyword_rest_ci(line, "Ns ") {
            material.specular_shininess = parse_float(rest.trim());
        } else if let Some(rest) = keyword_rest_ci(line, "d ") {
            material.alpha = correct_alpha(parse_float(rest.trim()));
        } else if let Some(rest) = keyword_rest_ci(line, "Tr ") {
            material.alpha = correct_alpha(1.0 - parse_float(rest.trim()));
        } else if let Some(rest) = keyword_rest_ci(line, "map_Ka ") {
            material.ambient_texture = Some(normalize_texture_path(rest.trim(), mtl_dir));
        } else if let Some(rest) = keyword_rest_ci(line, "map_Ke ") {
            material.emissive_texture = Some(normalize_texture_path(rest.trim(), mtl_dir));
        } else if let Some(rest) = keyword_rest_ci(line, "map_Kd ") {
            material.diffuse_texture = Some(normalize_texture_path(rest.trim(), mtl_dir));
        } else if let Some(rest) = keyword_rest_ci(line, "map_Ks ") {
            material.specular_texture = Some(normalize_texture_path(rest.trim(), mtl_dir));
        } else if let Some(rest) = keyword_rest_ci(line, "map_Ns ") {
            material.specular_shininess_texture =
                Some(normalize_texture_path(rest.trim(), mtl_dir));
        } else if let Some(rest) = keyword_rest_ci(line, "map_Bump ") {
            material.normal_texture = Some(normalize_texture_path(rest.trim(), mtl_dir));
        } else if let Some(rest) = keyword_rest_ci(line, "map_d ") {
            material.alpha_texture = Some(normalize_texture_path(rest.trim(), mtl_dir));
        } else {
            let _ = line_no;
        }
    }
    if let Some(material) = current.take() {
        materials.push(material);
    }

    if materials.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }

    apply_overrides(&mut materials, options);

    let mut store = TextureStore::new();
    let mut resolved = Vec::with_capacity(materials.len());
    for mut material in materials {
        resolved.push(resolve_material_textures(
            &mut material,
            provider,
            mtl_dir,
            options,
            &mut store,
            warnings,
        ));
    }

    let converted = resolved
        .iter()
        .map(|material| convert_material(material, options, &mut store, warnings))
        .collect();
    store.clear_pixels();

    Ok((converted, store.into_vec()))
}

fn apply_overrides(materials: &mut [RawMaterial], options: &Options) {
    let override_specular = options
        .overrides
        .metallic_roughness_occlusion
        .clone()
        .or_else(|| options.overrides.specular_glossiness.clone());
    let override_ambient = options
        .overrides
        .metallic_roughness_occlusion
        .clone()
        .or_else(|| options.overrides.occlusion.clone());

    for material in materials {
        if let Some(path) = &override_specular {
            material.specular_texture = Some(path.clone());
            material.specular_shininess_texture = Some(path.clone());
        }
        if let Some(path) = &override_ambient {
            material.ambient_texture = Some(path.clone());
        }
        if let Some(path) = &options.overrides.normal {
            material.normal_texture = Some(path.clone());
        }
        if let Some(path) = &options.overrides.base_color {
            material.diffuse_texture = Some(path.clone());
        }
        if let Some(path) = &options.overrides.emissive {
            material.emissive_texture = Some(path.clone());
        }
        if let Some(path) = &options.overrides.alpha {
            material.alpha_texture = Some(path.clone());
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct SlotOptions {
    decode: bool,
    check_transparency: bool,
    keep_source: bool,
}

#[derive(Debug, Clone)]
struct ResolvedMaterial {
    name: String,
    emissive_color: [f64; 4],
    diffuse_color: [f64; 4],
    specular_color: [f64; 4],
    specular_shininess: f64,
    alpha: f64,
    ambient_texture: Option<usize>,
    emissive_texture: Option<usize>,
    diffuse_texture: Option<usize>,
    specular_texture: Option<usize>,
    specular_shininess_texture: Option<usize>,
    normal_texture: Option<usize>,
    alpha_texture: Option<usize>,
}

fn resolve_material_textures<'a>(
    material: &mut RawMaterial,
    provider: &'a dyn FileProvider,
    mtl_dir: &str,
    options: &Options,
    store: &mut TextureStore<'a>,
    warnings: &mut Vec<String>,
) -> ResolvedMaterial {
    if material.diffuse_texture == material.ambient_texture {
        material.ambient_texture = None;
    }

    let override_specular = options.overrides.metallic_roughness_occlusion.is_some()
        || options.overrides.specular_glossiness.is_some();
    let override_ambient = options.overrides.metallic_roughness_occlusion.is_some()
        || options.overrides.occlusion.is_some();

    let has_alpha_texture = material.alpha_texture.is_some();
    let diffuse_options = if has_alpha_texture {
        SlotOptions {
            decode: true,
            check_transparency: false,
            keep_source: true,
        }
    } else {
        SlotOptions {
            decode: false,
            check_transparency: options.check_transparency,
            keep_source: true,
        }
    };

    let slot_options = [
        (material.diffuse_texture.clone(), Some(diffuse_options)),
        (
            material.ambient_texture.clone(),
            if override_ambient {
                None
            } else {
                Some(SlotOptions {
                    decode: options.pack_occlusion,
                    check_transparency: false,
                    keep_source: true,
                })
            },
        ),
        (
            material.emissive_texture.clone(),
            Some(SlotOptions {
                decode: false,
                check_transparency: false,
                keep_source: true,
            }),
        ),
        (
            material.specular_texture.clone(),
            if override_specular {
                None
            } else {
                Some(SlotOptions {
                    decode: true,
                    check_transparency: false,
                    keep_source: true,
                })
            },
        ),
        (
            material.specular_shininess_texture.clone(),
            if override_specular {
                None
            } else {
                Some(SlotOptions {
                    decode: true,
                    check_transparency: false,
                    keep_source: true,
                })
            },
        ),
        (
            material.normal_texture.clone(),
            Some(SlotOptions {
                decode: false,
                check_transparency: false,
                keep_source: true,
            }),
        ),
        (
            material.alpha_texture.clone(),
            Some(SlotOptions {
                decode: true,
                check_transparency: false,
                keep_source: true,
            }),
        ),
    ];

    let mut shared: HashMap<String, SlotOptions> = HashMap::new();
    for (path, slot) in &slot_options {
        let (Some(path), Some(slot)) = (path.as_ref(), slot.as_ref()) else {
            continue;
        };
        shared
            .entry(path.clone())
            .and_modify(|entry| {
                entry.check_transparency |= slot.check_transparency;
                entry.decode |= slot.decode;
                entry.keep_source = entry.keep_source || !slot.decode || !slot.check_transparency;
            })
            .or_insert(SlotOptions {
                decode: slot.decode,
                check_transparency: slot.check_transparency,
                keep_source: !slot.decode || !slot.check_transparency,
            });
    }

    macro_rules! resolve_slot {
        ($field:ident) => {{
            if let Some(path) = material.$field.as_deref() {
                let opts = shared.get(path).copied().unwrap_or(SlotOptions {
                    decode: false,
                    check_transparency: false,
                    keep_source: true,
                });
                load_texture_id(
                    provider,
                    Some(path),
                    mtl_dir,
                    opts,
                    options.secure,
                    store,
                    warnings,
                )
            } else {
                None
            }
        }};
    }

    let ambient_texture = resolve_slot!(ambient_texture);
    let diffuse_texture = resolve_slot!(diffuse_texture);
    let emissive_texture = resolve_slot!(emissive_texture);
    let specular_texture = resolve_slot!(specular_texture);
    let specular_shininess_texture = resolve_slot!(specular_shininess_texture);
    let normal_texture = resolve_slot!(normal_texture);
    let alpha_texture = resolve_slot!(alpha_texture);

    ResolvedMaterial {
        name: material.name.clone(),
        emissive_color: material.emissive_color,
        diffuse_color: material.diffuse_color,
        specular_color: material.specular_color,
        specular_shininess: material.specular_shininess,
        alpha: material.alpha,
        ambient_texture,
        emissive_texture,
        diffuse_texture,
        specular_texture,
        specular_shininess_texture,
        normal_texture,
        alpha_texture,
    }
}

fn load_texture_id<'a>(
    provider: &'a dyn FileProvider,
    path: Option<&str>,
    mtl_dir: &str,
    opts: SlotOptions,
    secure: bool,
    store: &mut TextureStore<'a>,
    warnings: &mut Vec<String>,
) -> Option<usize> {
    let path = path?;
    let shallow = join_path(mtl_dir, file_name(path));

    if secure && is_outside(path, mtl_dir) {
        warnings.push(
            "Texture file is outside of the mtl directory and the secure flag is true. Attempting to read the texture file from within the obj directory instead.".to_string(),
        );
        if let Some(id) = store.load(
            provider,
            &shallow,
            opts.decode,
            opts.check_transparency,
            opts.keep_source,
        ) {
            return Some(id);
        }
        warnings.push(format!(
            "Could not read texture file at {shallow}. This texture will be ignored"
        ));
        return None;
    }

    if let Some(id) = store.load(
        provider,
        path,
        opts.decode,
        opts.check_transparency,
        opts.keep_source,
    ) {
        return Some(id);
    }
    warnings.push(format!("Could not read texture file at {path}. Attempting to read the texture file from within the obj directory instead."));
    if let Some(id) = store.load(
        provider,
        &shallow,
        opts.decode,
        opts.check_transparency,
        opts.keep_source,
    ) {
        return Some(id);
    }
    warnings.push(format!(
        "Could not read texture file at {shallow}. This texture will be ignored"
    ));
    None
}

/// A converted material with default values, used when a primitive has no
/// matching material in the loaded MTL files.
pub fn default_material(options: &Options, warnings: &mut Vec<String>) -> GltfMaterial {
    let raw = RawMaterial::new(String::new(), options);
    let resolved = ResolvedMaterial {
        name: raw.name.clone(),
        emissive_color: raw.emissive_color,
        diffuse_color: raw.diffuse_color,
        specular_color: raw.specular_color,
        specular_shininess: raw.specular_shininess,
        alpha: raw.alpha,
        ambient_texture: None,
        emissive_texture: None,
        diffuse_texture: None,
        specular_texture: None,
        specular_shininess_texture: None,
        normal_texture: None,
        alpha_texture: None,
    };
    convert_material(&resolved, options, &mut TextureStore::new(), warnings)
}

fn convert_material<'a>(
    raw: &ResolvedMaterial,
    options: &Options,
    store: &mut TextureStore<'a>,
    warnings: &mut Vec<String>,
) -> GltfMaterial {
    let mut raw = raw.clone();
    if options.specular_glossiness {
        create_specular_glossiness_material(&raw, options, store, warnings)
    } else {
        if !options.metallic_roughness {
            convert_traditional_to_metallic_roughness(&mut raw);
        }
        create_metallic_roughness_material(&raw, options, store, warnings)
    }
}

fn create_metallic_roughness_material<'a>(
    raw: &ResolvedMaterial,
    options: &Options,
    store: &mut TextureStore<'a>,
    warnings: &mut Vec<String>,
) -> GltfMaterial {
    let emissive_texture = raw.emissive_texture;
    let normal_texture = raw.normal_texture;
    let mut occlusion_texture = raw.ambient_texture;
    let base_color_texture = raw.diffuse_texture;
    let alpha_texture = raw.alpha_texture;
    let metallic_texture = raw.specular_texture;
    let roughness_texture = raw.specular_shininess_texture;

    let metallic_roughness_texture = create_metallic_roughness_texture(
        store,
        metallic_texture,
        roughness_texture,
        occlusion_texture,
        options,
        warnings,
    );
    let base_color_texture =
        create_diffuse_alpha_texture(store, base_color_texture, alpha_texture, warnings);

    if options.pack_occlusion {
        occlusion_texture = metallic_roughness_texture;
    }

    let mut emissive_factor = [
        raw.emissive_color[0],
        raw.emissive_color[1],
        raw.emissive_color[2],
    ];
    let mut base_color_factor = raw.diffuse_color;
    let mut metallic_factor = raw.specular_color[0];
    let mut roughness_factor = raw.specular_shininess;

    if emissive_texture.is_some() {
        emissive_factor = [1.0, 1.0, 1.0];
    }
    if base_color_texture.is_some() {
        base_color_factor = [1.0, 1.0, 1.0, 1.0];
    }
    if metallic_texture.is_some() {
        metallic_factor = 1.0;
    }
    if roughness_texture.is_some() {
        roughness_factor = 1.0;
    }

    let mut transparent = alpha_texture.is_some();
    if !transparent {
        base_color_factor[3] = raw.alpha;
        transparent = raw.alpha < 1.0;
    }
    if let Some(id) = base_color_texture {
        transparent = transparent || store.get(id).transparent;
    }

    let double_sided = transparent || options.double_sided_material;
    let alpha_mode = if transparent { "BLEND" } else { "OPAQUE" };

    GltfMaterial {
        name: raw.name.clone(),
        kind: MaterialKind::MetallicRoughness(PbrValues {
            base_color_texture,
            metallic_roughness_texture,
            base_color_factor,
            metallic_factor,
            roughness_factor,
        }),
        emissive_texture,
        normal_texture,
        occlusion_texture,
        emissive_factor,
        alpha_mode,
        double_sided,
    }
}

fn create_specular_glossiness_material<'a>(
    raw: &ResolvedMaterial,
    options: &Options,
    store: &mut TextureStore<'a>,
    warnings: &mut Vec<String>,
) -> GltfMaterial {
    let emissive_texture = raw.emissive_texture;
    let normal_texture = raw.normal_texture;
    let occlusion_texture = raw.ambient_texture;
    let diffuse_texture = raw.diffuse_texture;
    let alpha_texture = raw.alpha_texture;
    let specular_texture = raw.specular_texture;
    let glossiness_texture = raw.specular_shininess_texture;

    let specular_glossiness_texture = create_specular_glossiness_texture(
        store,
        specular_texture,
        glossiness_texture,
        options,
        warnings,
    );
    let diffuse_texture =
        create_diffuse_alpha_texture(store, diffuse_texture, alpha_texture, warnings);

    let mut emissive_factor = [
        raw.emissive_color[0],
        raw.emissive_color[1],
        raw.emissive_color[2],
    ];
    let mut diffuse_factor = raw.diffuse_color;
    let mut specular_factor = [
        raw.specular_color[0],
        raw.specular_color[1],
        raw.specular_color[2],
    ];
    let mut glossiness_factor = raw.specular_shininess;

    if emissive_texture.is_some() {
        emissive_factor = [1.0, 1.0, 1.0];
    }
    if diffuse_texture.is_some() {
        diffuse_factor = [1.0, 1.0, 1.0, 1.0];
    }
    if specular_texture.is_some() {
        specular_factor = [1.0, 1.0, 1.0];
    }
    if glossiness_texture.is_some() {
        glossiness_factor = 1.0;
    }

    let mut transparent = alpha_texture.is_some();
    if !transparent {
        diffuse_factor[3] = raw.alpha;
        transparent = raw.alpha < 1.0;
    }
    if let Some(id) = diffuse_texture {
        transparent = transparent || store.get(id).transparent;
    }

    let double_sided = transparent || options.double_sided_material;
    let alpha_mode = if transparent { "BLEND" } else { "OPAQUE" };

    GltfMaterial {
        name: raw.name.clone(),
        kind: MaterialKind::SpecularGlossiness(SgValues {
            diffuse_texture,
            specular_glossiness_texture,
            diffuse_factor,
            specular_factor,
            glossiness_factor,
        }),
        emissive_texture,
        normal_texture,
        occlusion_texture,
        emissive_factor,
        alpha_mode,
        double_sided,
    }
}

fn convert_traditional_to_metallic_roughness(material: &mut ResolvedMaterial) {
    let luminance = |color: [f64; 4]| color[0] * 0.2125 + color[1] * 0.7154 + color[2] * 0.0721;
    let specular_intensity = luminance(material.specular_color);

    let mut roughness_factor = material.specular_shininess;
    roughness_factor /= 1000.0;
    roughness_factor = 1.0 - roughness_factor;
    roughness_factor = roughness_factor.clamp(0.0, 1.0);
    if specular_intensity < 0.1 {
        roughness_factor *= 1.0 - specular_intensity;
    }

    material.specular_color = [0.0, 0.0, 0.0, 1.0];
    material.specular_shininess = roughness_factor;
}

fn create_metallic_roughness_texture<'a>(
    store: &mut TextureStore<'a>,
    metallic_texture: Option<usize>,
    roughness_texture: Option<usize>,
    occlusion_texture: Option<usize>,
    options: &Options,
    warnings: &mut Vec<String>,
) -> Option<usize> {
    if options.overrides.metallic_roughness_occlusion.is_some() {
        return metallic_texture;
    }

    let pack_metallic = metallic_texture.is_some();
    let pack_roughness = roughness_texture.is_some();
    let pack_occlusion = occlusion_texture.is_some() && options.pack_occlusion;

    if !pack_metallic && !pack_roughness {
        return None;
    }
    if let Some(id) = metallic_texture
        && store.get(id).pixels.is_none()
    {
        warnings.push(format!(
                "Could not get decoded texture data for {}. The material will be created without a metallicRoughness texture.",
                store.get(id).path.as_deref().unwrap_or(&store.get(id).name)
            ));
        return None;
    }
    if let Some(id) = roughness_texture
        && store.get(id).pixels.is_none()
    {
        warnings.push(format!(
                "Could not get decoded texture data for {}. The material will be created without a metallicRoughness texture.",
                store.get(id).path.as_deref().unwrap_or(&store.get(id).name)
            ));
        return None;
    }
    if pack_occlusion
        && let Some(id) = occlusion_texture
        && store.get(id).pixels.is_none()
    {
        warnings.push(format!(
                    "Could not get decoded texture data for {}. The occlusion texture will not be packed in the metallicRoughness texture.",
                    store.get(id).path.as_deref().unwrap_or(&store.get(id).name)
                ));
        return None;
    }

    let mut packed = Vec::new();
    if let Some(id) = metallic_texture {
        packed.push(id);
    }
    if let Some(id) = roughness_texture {
        packed.push(id);
    }
    if pack_occlusion && let Some(id) = occlusion_texture {
        packed.push(id);
    }
    if packed.is_empty() {
        return None;
    }

    let (width, height) = minimum_dimensions(store, &packed);
    if width == 0 || height == 0 {
        return None;
    }
    let length = width * height;
    let mut pixels = vec![0xFFu8; length * 4];
    let mut scratch = vec![0u8; length];

    if let Some(id) = metallic_texture {
        let channel = get_texture_channel(store.get(id), 0, width, height, &mut scratch);
        write_channel(&mut pixels, channel, 2);
    }
    if let Some(id) = roughness_texture {
        let channel = get_texture_channel(store.get(id), 0, width, height, &mut scratch);
        write_channel(&mut pixels, channel, 1);
    }
    if pack_occlusion && let Some(id) = occlusion_texture {
        let channel = get_texture_channel(store.get(id), 0, width, height, &mut scratch);
        write_channel(&mut pixels, channel, 0);
    }

    let name = packed
        .iter()
        .map(|&id| store.get(id).name.clone())
        .collect::<Vec<_>>()
        .join("_");
    add_generated_texture(store, name, width, height, pixels, false, warnings)
}

fn create_specular_glossiness_texture<'a>(
    store: &mut TextureStore<'a>,
    specular_texture: Option<usize>,
    glossiness_texture: Option<usize>,
    options: &Options,
    warnings: &mut Vec<String>,
) -> Option<usize> {
    if options.overrides.specular_glossiness.is_some() {
        return specular_texture;
    }

    let pack_specular = specular_texture.is_some();
    let pack_glossiness = glossiness_texture.is_some();
    if !pack_specular && !pack_glossiness {
        return None;
    }
    if let Some(id) = specular_texture
        && store.get(id).pixels.is_none()
    {
        warnings.push(format!(
                "Could not get decoded texture data for {}. The material will be created without a specularGlossiness texture.",
                store.get(id).path.as_deref().unwrap_or(&store.get(id).name)
            ));
        return None;
    }
    if let Some(id) = glossiness_texture
        && store.get(id).pixels.is_none()
    {
        warnings.push(format!(
                "Could not get decoded texture data for {}. The material will be created without a specularGlossiness texture.",
                store.get(id).path.as_deref().unwrap_or(&store.get(id).name)
            ));
        return None;
    }

    let mut packed = Vec::new();
    if let Some(id) = specular_texture {
        packed.push(id);
    }
    if let Some(id) = glossiness_texture {
        packed.push(id);
    }
    let (width, height) = minimum_dimensions(store, &packed);
    if width == 0 || height == 0 {
        return None;
    }
    let length = width * height;
    let mut pixels = vec![0xFFu8; length * 4];
    let mut scratch = vec![0u8; length];

    if let Some(id) = specular_texture {
        for channel_index in 0..3 {
            let channel =
                get_texture_channel(store.get(id), channel_index, width, height, &mut scratch);
            write_channel(&mut pixels, channel, channel_index);
        }
    }
    if let Some(id) = glossiness_texture {
        let channel = get_texture_channel(store.get(id), 0, width, height, &mut scratch);
        write_channel(&mut pixels, channel, 3);
    }

    let name = packed
        .iter()
        .map(|&id| store.get(id).name.clone())
        .collect::<Vec<_>>()
        .join("_");
    // Glossiness lives in the alpha channel. obj2gltf drops it by encoding
    // RGB here; preserve it so KHR_materials_pbrSpecularGlossiness is correct.
    add_generated_texture(store, name, width, height, pixels, true, warnings)
}

fn create_diffuse_alpha_texture<'a>(
    store: &mut TextureStore<'a>,
    diffuse_texture: Option<usize>,
    alpha_texture: Option<usize>,
    warnings: &mut Vec<String>,
) -> Option<usize> {
    let diffuse_texture = diffuse_texture?;
    let Some(alpha_texture) = alpha_texture else {
        return Some(diffuse_texture);
    };
    if diffuse_texture == alpha_texture {
        return Some(diffuse_texture);
    }
    if store.get(diffuse_texture).pixels.is_none() || store.get(alpha_texture).pixels.is_none() {
        warnings.push(format!(
            "Could not get decoded texture data for {} or {}. The material will be created without an alpha texture.",
            store.get(diffuse_texture).path.as_deref().unwrap_or(&store.get(diffuse_texture).name),
            store.get(alpha_texture).path.as_deref().unwrap_or(&store.get(alpha_texture).name)
        ));
        return Some(diffuse_texture);
    }

    let packed = [diffuse_texture, alpha_texture];
    let (width, height) = minimum_dimensions(store, &packed);
    if width == 0 || height == 0 {
        return Some(diffuse_texture);
    }
    let length = width * height;
    let mut pixels = vec![0xFFu8; length * 4];
    let mut scratch = vec![0u8; length];

    for channel_index in 0..3 {
        let channel = get_texture_channel(
            store.get(diffuse_texture),
            channel_index,
            width,
            height,
            &mut scratch,
        );
        write_channel(&mut pixels, channel, channel_index);
    }

    let mut alpha_channel =
        get_texture_channel(store.get(alpha_texture), 3, width, height, &mut scratch);
    if is_channel_single_color(alpha_channel) {
        alpha_channel =
            get_texture_channel(store.get(alpha_texture), 0, width, height, &mut scratch);
    }
    write_channel(&mut pixels, alpha_channel, 3);

    let name = store.get(diffuse_texture).name.clone();
    add_generated_texture(store, name, width, height, pixels, true, warnings)
}

fn add_generated_texture<'a>(
    store: &mut TextureStore<'a>,
    name: String,
    width: usize,
    height: usize,
    pixels: Vec<u8>,
    transparent: bool,
    warnings: &mut Vec<String>,
) -> Option<usize> {
    let mut texture = Texture::generated(name, width, height, pixels, transparent);
    if let Err(error) = texture.ensure_source() {
        warnings.push(format!("Could not encode generated texture: {error}"));
        return None;
    }
    texture.pixels = None;
    Some(store.add(texture))
}

fn minimum_dimensions(store: &TextureStore<'_>, ids: &[usize]) -> (usize, usize) {
    let mut width = usize::MAX;
    let mut height = usize::MAX;
    for &id in ids {
        width = width.min(store.get(id).width);
        height = height.min(store.get(id).height);
    }
    (width, height)
}

fn get_texture_channel<'a>(
    texture: &Texture,
    index: usize,
    target_width: usize,
    target_height: usize,
    scratch: &'a mut [u8],
) -> &'a [u8] {
    let pixels = texture.pixels.as_ref().expect("decoded texture");
    let source_width = texture.width;
    let source_height = texture.height;
    let source_length = source_width * source_height;
    let target_length = target_width * target_height;

    if source_length > target_length {
        let width_ratio = source_width as f64 / target_width as f64;
        let height_ratio = source_height as f64 / target_height as f64;
        for y in 0..target_height {
            for x in 0..target_width {
                let source_y = (y as f64 * height_ratio).round() as usize;
                let source_x = (x as f64 * width_ratio).round() as usize;
                let source_index = source_y * source_width + source_x;
                let target_index = y * target_width + x;
                scratch[target_index] = pixels[source_index * 4 + index];
            }
        }
        &scratch[..target_length]
    } else {
        for i in 0..source_length.min(scratch.len()) {
            scratch[i] = pixels[i * 4 + index];
        }
        &scratch[..target_length]
    }
}

fn write_channel(pixels: &mut [u8], channel: &[u8], index: usize) {
    for (i, &value) in channel.iter().enumerate() {
        pixels[i * 4 + index] = value;
    }
}

fn is_channel_single_color(channel: &[u8]) -> bool {
    channel
        .first()
        .is_some_and(|&first| channel.iter().all(|&value| value == first))
}

pub fn normalize_texture_path(texture_path: &str, mtl_dir: &str) -> String {
    let mut path = texture_path.trim().to_string();
    if path.len() >= 2 && path.starts_with('"') && path.ends_with('"') {
        path = path[1..path.len() - 1].to_string();
    }
    let options = [
        "-bm", "-t", "-s", "-o", "-blendu", "-blendv", "-boost", "-mm", "-texres", "-clamp",
        "-imfchan", "-type",
    ];
    if options.iter().any(|option| path.contains(option))
        && let Some(last) = path.split_whitespace().last()
    {
        path = last.to_string();
    }
    path = path.replace('\\', "/");
    join_path(mtl_dir, &path)
}

pub fn parse_float(value: &str) -> f64 {
    let value = value.trim();
    if let Ok(value) = value.parse::<f64>() {
        return value;
    }
    let mut end = 0;
    for (index, ch) in value.char_indices() {
        if ch.is_ascii_digit() || matches!(ch, '+' | '-' | '.' | 'e' | 'E') {
            end = index + ch.len_utf8();
        } else {
            break;
        }
    }
    value[..end].parse::<f64>().unwrap_or(f64::NAN)
}

fn parse_color(value: &str) -> [f64; 4] {
    let mut parts = value.split_whitespace();
    let r = parts.next().map(parse_float).unwrap_or(f64::NAN);
    let g = parts.next().map(parse_float).unwrap_or(f64::NAN);
    let b = parts.next().map(parse_float).unwrap_or(f64::NAN);
    [r, g, b, 1.0]
}

fn correct_alpha(alpha: f64) -> f64 {
    if alpha == 0.0 { 1.0 } else { alpha }
}

fn starts_with_ci(value: &str, prefix: &str) -> bool {
    value.len() >= prefix.len() && value[..prefix.len()].eq_ignore_ascii_case(prefix)
}

fn keyword_rest_ci<'a>(value: &'a str, keyword: &str) -> Option<&'a str> {
    if value.len() >= keyword.len() && value[..keyword.len()].eq_ignore_ascii_case(keyword) {
        Some(&value[keyword.len()..])
    } else {
        None
    }
}

fn slice_after(value: &str, index: usize) -> &str {
    if value.len() >= index {
        &value[index..]
    } else {
        ""
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_texture_options() {
        assert_eq!(
            normalize_texture_path("\"textures/a.png\"", "model"),
            "model/textures/a.png"
        );
        assert_eq!(
            normalize_texture_path("-s 1 1 1 textures/b.png", "model"),
            "model/textures/b.png"
        );
        assert_eq!(
            normalize_texture_path("textures/c.png", "model"),
            "model/textures/c.png"
        );
    }

    #[test]
    fn parses_numbers() {
        assert_eq!(parse_float("1.5abc"), 1.5);
        assert!(parse_float("abc").is_nan());
        assert_eq!(parse_float(" -2e3 "), -2000.0);
    }
}
