use std::collections::HashMap;

use base64::Engine;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::Options;
use crate::error::{Error, Result};
use crate::mtl::{GltfMaterial, MaterialKind, default_material};
use crate::obj::{Mesh, Node, ObjData, Primitive};
use crate::texture::{Texture, mime_type};

const ARRAY_BUFFER: u32 = 34962;
const ELEMENT_ARRAY_BUFFER: u32 = 34963;
const FLOAT: u32 = 5126;
const UNSIGNED_SHORT: u32 = 5123;
const UNSIGNED_INT: u32 = 5125;
const TRIANGLES: u32 = 4;
const REPEAT: u32 = 10497;
const BUFFER_MAX_BYTE_LENGTH: usize = 2_147_479_552;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Asset {
    generator: String,
    version: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Accessor {
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    component_type: u32,
    count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    min: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max: Option<Vec<f64>>,
    #[serde(rename = "type")]
    type_: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    buffer_view: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    byte_offset: Option<usize>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Buffer {
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    byte_length: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    uri: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct BufferView {
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    buffer: usize,
    byte_length: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    byte_offset: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    byte_stride: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    target: Option<u32>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Image {
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mime_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    buffer_view: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    uri: Option<String>,
}

#[derive(Debug, Serialize, Clone, Copy)]
struct TextureInfo {
    index: usize,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct PbrMetallicRoughness {
    #[serde(skip_serializing_if = "Option::is_none")]
    base_color_texture: Option<TextureInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    metallic_roughness_texture: Option<TextureInfo>,
    base_color_factor: [f64; 4],
    metallic_factor: f64,
    roughness_factor: f64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SpecularGlossiness {
    #[serde(skip_serializing_if = "Option::is_none")]
    diffuse_texture: Option<TextureInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    specular_glossiness_texture: Option<TextureInfo>,
    diffuse_factor: [f64; 4],
    specular_factor: [f64; 3],
    glossiness_factor: f64,
}

#[derive(Debug, Serialize, Default)]
struct MaterialExtensions {
    #[serde(
        rename = "KHR_materials_pbrSpecularGlossiness",
        skip_serializing_if = "Option::is_none"
    )]
    specular_glossiness: Option<SpecularGlossiness>,
    #[serde(
        rename = "KHR_materials_unlit",
        skip_serializing_if = "Option::is_none"
    )]
    unlit: Option<Unlit>,
}

#[derive(Debug, Serialize, Default)]
struct Unlit {}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Material {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pbr_metallic_roughness: Option<PbrMetallicRoughness>,
    #[serde(skip_serializing_if = "Option::is_none")]
    extensions: Option<MaterialExtensions>,
    #[serde(skip_serializing_if = "Option::is_none")]
    emissive_texture: Option<TextureInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    normal_texture: Option<TextureInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    occlusion_texture: Option<TextureInfo>,
    emissive_factor: [f64; 3],
    alpha_mode: String,
    double_sided: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct GltfPrimitive {
    attributes: Map<String, Value>,
    indices: usize,
    material: usize,
    mode: u32,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct GltfMesh {
    name: String,
    primitives: Vec<GltfPrimitive>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct GltfNode {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    mesh: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    children: Option<Vec<usize>>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Sampler {
    wrap_s: u32,
    wrap_t: u32,
}

#[derive(Debug, Serialize)]
struct Scene {
    nodes: Vec<usize>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct GltfTexture {
    name: String,
    sampler: usize,
    source: usize,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Gltf {
    accessors: Vec<Accessor>,
    asset: Asset,
    buffers: Vec<Buffer>,
    buffer_views: Vec<BufferView>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    extensions_used: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    extensions_required: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    images: Vec<Image>,
    materials: Vec<Material>,
    meshes: Vec<GltfMesh>,
    nodes: Vec<GltfNode>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    samplers: Vec<Sampler>,
    scene: usize,
    scenes: Vec<Scene>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    textures: Vec<GltfTexture>,
}

#[derive(Default)]
struct BufferState {
    positions: Vec<(usize, Vec<u8>)>,
    normals: Vec<(usize, Vec<u8>)>,
    uvs: Vec<(usize, Vec<u8>)>,
    indices: Vec<(usize, Vec<u8>)>,
}

#[derive(Default)]
struct BufferOutput {
    binary: Vec<u8>,
    sources: Vec<Vec<u8>>,
}

struct WriterState<'a> {
    gltf: Gltf,
    textures: Vec<Texture>,
    image_texture_ids: Vec<usize>,
    texture_index_by_id: HashMap<usize, usize>,
    options: &'a Options,
}

pub fn create_and_write(
    obj: ObjData,
    options: &Options,
    warnings: &mut Vec<String>,
) -> Result<crate::Conversion> {
    let ObjData {
        mut nodes,
        materials,
        textures,
        name,
    } = obj;

    let materials = split_incompatible_materials(&mut nodes, &materials, options, warnings);

    let mut writer = WriterState {
        gltf: Gltf {
            accessors: Vec::new(),
            asset: Asset {
                generator: options.generator.clone(),
                version: "2.0".to_string(),
            },
            buffers: Vec::new(),
            buffer_views: Vec::new(),
            extensions_used: Vec::new(),
            extensions_required: Vec::new(),
            images: Vec::new(),
            materials: Vec::new(),
            meshes: Vec::new(),
            nodes: Vec::new(),
            samplers: Vec::new(),
            scene: 0,
            scenes: vec![Scene { nodes: Vec::new() }],
            textures: Vec::new(),
        },
        textures,
        image_texture_ids: Vec::new(),
        texture_index_by_id: HashMap::new(),
        options,
    };

    let uint32_indices = requires_uint32_indices(&nodes);
    let mut buffer_state = BufferState::default();

    for node in nodes {
        if node.meshes.len() == 1 {
            let mesh = node.meshes.into_iter().next().unwrap();
            let mesh_index =
                writer.add_mesh(&materials, &mut buffer_state, uint32_indices, mesh)?;
            writer.add_node(node.name, Some(mesh_index), None);
        } else {
            let parent = writer.add_node(node.name, None, None);
            for mesh in node.meshes {
                let mesh_name = mesh.name.clone();
                let mesh_index =
                    writer.add_mesh(&materials, &mut buffer_state, uint32_indices, mesh)?;
                writer.add_node(mesh_name, Some(mesh_index), Some(parent));
            }
        }
    }

    if !writer.gltf.images.is_empty() {
        writer.gltf.samplers.push(Sampler {
            wrap_s: REPEAT,
            wrap_t: REPEAT,
        });
    }

    let buffer_output = add_buffers(&mut writer.gltf, buffer_state, &name, options.separate);

    if options.specular_glossiness {
        writer
            .gltf
            .extensions_used
            .push("KHR_materials_pbrSpecularGlossiness".to_string());
        writer
            .gltf
            .extensions_required
            .push("KHR_materials_pbrSpecularGlossiness".to_string());
    }
    if options.unlit {
        writer
            .gltf
            .extensions_used
            .push("KHR_materials_unlit".to_string());
        writer
            .gltf
            .extensions_required
            .push("KHR_materials_unlit".to_string());
    }

    let mut buffer_output = buffer_output;
    // Generate any PNGs that are only available as decoded pixels.
    for texture_id in writer.image_texture_ids.clone() {
        writer.textures[texture_id].ensure_source()?;
    }

    let mut resources_buffers = Vec::new();
    let mut resources_images = Vec::new();

    if options.separate_textures {
        for (index, &texture_id) in writer.image_texture_ids.iter().enumerate() {
            let texture = &writer.textures[texture_id];
            let source = texture
                .source
                .as_ref()
                .ok_or_else(|| Error::Image(format!("texture '{}' has no source", texture.name)))?;
            let file_name = format!("{}{}", texture.name, texture.extension);
            writer.gltf.images[index].uri = Some(file_name.clone());
            resources_images.push(crate::Resource {
                name: file_name,
                data: source.clone(),
            });
        }
    } else {
        let mut binary = buffer_output.binary;
        let mut byte_offset = binary.len();
        for (index, &texture_id) in writer.image_texture_ids.iter().enumerate() {
            let texture = &writer.textures[texture_id];
            let source = texture
                .source
                .as_ref()
                .ok_or_else(|| Error::Image(format!("texture '{}' has no source", texture.name)))?;
            let buffer_view = writer.gltf.buffer_views.len();
            writer.gltf.images[index].buffer_view = Some(buffer_view);
            writer.gltf.images[index].mime_type = Some(mime_type(&texture.extension).to_string());
            writer.gltf.buffer_views.push(BufferView {
                name: None,
                buffer: 0,
                byte_length: source.len(),
                byte_offset: Some(byte_offset),
                byte_stride: None,
                target: None,
            });
            byte_offset += source.len();
            binary.extend_from_slice(source);
        }
        pad_to_4(&mut binary);
        if let Some(buffer) = writer.gltf.buffers.first_mut() {
            buffer.byte_length = binary.len();
        }
        if buffer_output.sources.is_empty() {
            buffer_output.sources.push(Vec::new());
        }
        buffer_output.sources[0] = binary.clone();
        buffer_output.binary = binary;
    }

    if options.separate {
        for (index, buffer) in writer.gltf.buffers.iter_mut().enumerate() {
            let buffer_name = buffer
                .name
                .clone()
                .unwrap_or_else(|| format!("{name}_{index}"));
            let file_name = format!("{buffer_name}.bin");
            buffer.uri = Some(file_name.clone());
            let data = buffer_output
                .sources
                .get(index)
                .cloned()
                .unwrap_or_default();
            resources_buffers.push(crate::Resource {
                name: file_name,
                data,
            });
        }
    } else if !options.binary
        && let Some(buffer) = writer.gltf.buffers.first_mut()
    {
        let data = buffer_output.sources.first().cloned().unwrap_or_default();
        let encoded = base64::engine::general_purpose::STANDARD.encode(data);
        buffer.uri = Some(format!("data:application/octet-stream;base64,{encoded}"));
    }

    if options.binary {
        let binary = if writer
            .gltf
            .buffers
            .first()
            .is_some_and(|buffer| buffer.uri.is_some())
        {
            Vec::new()
        } else {
            buffer_output.binary.clone()
        };
        let json = serde_json::to_vec(&writer.gltf).map_err(|e| Error::Gltf(e.to_string()))?;
        let glb = crate::glb::write_glb(&json, &binary);
        Ok(crate::Conversion {
            glb: Some(glb),
            gltf: None,
            buffers: resources_buffers,
            images: resources_images,
            warnings: std::mem::take(warnings),
        })
    } else {
        let gltf =
            serde_json::to_string_pretty(&writer.gltf).map_err(|e| Error::Gltf(e.to_string()))?;
        Ok(crate::Conversion {
            glb: None,
            gltf: Some(gltf),
            buffers: resources_buffers,
            images: resources_images,
            warnings: std::mem::take(warnings),
        })
    }
}

impl WriterState<'_> {
    fn add_node(
        &mut self,
        name: Option<String>,
        mesh: Option<usize>,
        parent: Option<usize>,
    ) -> usize {
        let index = self.gltf.nodes.len();
        self.gltf.nodes.push(GltfNode {
            name: name.unwrap_or_else(|| "Node".to_string()),
            mesh,
            children: None,
        });
        if let Some(parent) = parent {
            self.gltf.nodes[parent]
                .children
                .get_or_insert_with(Vec::new)
                .push(index);
        } else {
            self.gltf.scenes[0].nodes.push(index);
        }
        index
    }

    fn add_mesh(
        &mut self,
        materials: &[GltfMaterial],
        buffer_state: &mut BufferState,
        uint32_indices: bool,
        mesh: Mesh,
    ) -> Result<usize> {
        let mesh_name = mesh.name.clone().unwrap_or_else(|| "Mesh".to_string());
        let mut primitives = Vec::with_capacity(mesh.primitives.len());
        for (index, primitive) in mesh.primitives.into_iter().enumerate() {
            primitives.push(self.add_primitive(
                materials,
                buffer_state,
                uint32_indices,
                &mesh_name,
                primitive,
                index,
            )?);
        }
        let mesh_index = self.gltf.meshes.len();
        self.gltf.meshes.push(GltfMesh {
            name: mesh_name,
            primitives,
        });
        Ok(mesh_index)
    }

    fn add_primitive(
        &mut self,
        materials: &[GltfMaterial],
        buffer_state: &mut BufferState,
        uint32_indices: bool,
        mesh_name: &str,
        primitive: Primitive,
        index: usize,
    ) -> Result<GltfPrimitive> {
        let mut attributes = Map::new();

        if !primitive.positions.is_empty() {
            let accessor = add_vertex_attribute(
                &mut self.gltf,
                &primitive.positions,
                3,
                format!("{mesh_name}_{index}_positions"),
            );
            attributes.insert("POSITION".to_string(), Value::from(accessor as u64));
            buffer_state
                .positions
                .push((accessor, f32_buffer(&primitive.positions)));
        }
        if !primitive.normals.is_empty() {
            let accessor = add_vertex_attribute(
                &mut self.gltf,
                &primitive.normals,
                3,
                format!("{mesh_name}_{index}_normals"),
            );
            attributes.insert("NORMAL".to_string(), Value::from(accessor as u64));
            buffer_state
                .normals
                .push((accessor, f32_buffer(&primitive.normals)));
        }
        if !primitive.uvs.is_empty() {
            let accessor = add_vertex_attribute(
                &mut self.gltf,
                &primitive.uvs,
                2,
                format!("{mesh_name}_{index}_texcoords"),
            );
            attributes.insert("TEXCOORD_0".to_string(), Value::from(accessor as u64));
            buffer_state
                .uvs
                .push((accessor, f32_buffer(&primitive.uvs)));
        }

        let index_accessor = add_index_array(
            &mut self.gltf,
            &primitive.indices,
            uint32_indices,
            format!("{mesh_name}_{index}_indices"),
        );
        let index_bytes = if uint32_indices {
            u32_buffer(&primitive.indices)
        } else {
            u16_buffer(&primitive.indices)
        };
        buffer_state.indices.push((index_accessor, index_bytes));

        let material_name = primitive
            .material
            .as_deref()
            .ok_or_else(|| Error::Gltf("primitive has no material".to_string()))?;
        let material = self.get_or_create_material(materials, material_name)?;

        Ok(GltfPrimitive {
            attributes,
            indices: index_accessor,
            material,
            mode: TRIANGLES,
        })
    }

    fn get_or_create_material(&mut self, materials: &[GltfMaterial], name: &str) -> Result<usize> {
        if let Some(index) = self
            .gltf
            .materials
            .iter()
            .position(|material| material.name == name)
        {
            return Ok(index);
        }
        let source = materials
            .iter()
            .find(|material| material.name == name)
            .ok_or_else(|| Error::Gltf(format!("material '{name}' not found")))?;
        let mut extensions = MaterialExtensions::default();
        let mut pbr = None;

        match &source.kind {
            MaterialKind::MetallicRoughness(values) => {
                pbr = Some(PbrMetallicRoughness {
                    base_color_texture: self.resolve_texture(values.base_color_texture),
                    metallic_roughness_texture: self
                        .resolve_texture(values.metallic_roughness_texture),
                    base_color_factor: values.base_color_factor,
                    metallic_factor: values.metallic_factor,
                    roughness_factor: values.roughness_factor,
                });
            }
            MaterialKind::SpecularGlossiness(values) => {
                extensions.specular_glossiness = Some(SpecularGlossiness {
                    diffuse_texture: self.resolve_texture(values.diffuse_texture),
                    specular_glossiness_texture: self
                        .resolve_texture(values.specular_glossiness_texture),
                    diffuse_factor: values.diffuse_factor,
                    specular_factor: values.specular_factor,
                    glossiness_factor: values.glossiness_factor,
                });
            }
        }

        let emissive_texture = self.resolve_texture(source.emissive_texture);
        let normal_texture = self.resolve_texture(source.normal_texture);
        let occlusion_texture = self.resolve_texture(source.occlusion_texture);

        if self.options.unlit {
            extensions.unlit = Some(Unlit {});
        }

        let extensions = if extensions.specular_glossiness.is_some() || extensions.unlit.is_some() {
            Some(extensions)
        } else {
            None
        };

        let index = self.gltf.materials.len();
        self.gltf.materials.push(Material {
            name: source.name.clone(),
            pbr_metallic_roughness: pbr,
            extensions,
            emissive_texture,
            normal_texture,
            occlusion_texture,
            emissive_factor: source.emissive_factor,
            alpha_mode: source.alpha_mode.to_string(),
            double_sided: source.double_sided,
        });
        Ok(index)
    }

    fn resolve_texture(&mut self, texture_id: Option<usize>) -> Option<TextureInfo> {
        let texture_id = texture_id?;
        if let Some(index) = self.texture_index_by_id.get(&texture_id) {
            return Some(TextureInfo { index: *index });
        }
        let texture_name = self.textures[texture_id].name.clone();
        let image_index = self.gltf.images.len();
        self.gltf.images.push(Image {
            name: Some(texture_name.clone()),
            mime_type: None,
            buffer_view: None,
            uri: None,
        });
        self.image_texture_ids.push(texture_id);
        let texture_index = self.gltf.textures.len();
        self.gltf.textures.push(GltfTexture {
            name: texture_name,
            sampler: 0,
            source: image_index,
        });
        self.texture_index_by_id.insert(texture_id, texture_index);
        Some(TextureInfo {
            index: texture_index,
        })
    }
}

fn split_incompatible_materials(
    nodes: &mut [Node],
    materials: &[GltfMaterial],
    options: &Options,
    warnings: &mut Vec<String>,
) -> Vec<GltfMaterial> {
    let mut split_materials = Vec::new();
    let mut primitive_info_by_material: HashMap<String, (bool, bool)> = HashMap::new();

    for node in nodes {
        for mesh in &mut node.meshes {
            for primitive in &mut mesh.primitives {
                let has_uvs = !primitive.uvs.is_empty();
                let has_normals = !primitive.normals.is_empty();
                let original_name = primitive
                    .material
                    .clone()
                    .unwrap_or_else(|| "default".to_string());
                let split_name = get_split_material_name(
                    &original_name,
                    (has_uvs, has_normals),
                    &primitive_info_by_material,
                );
                primitive.material = Some(split_name.clone());
                primitive_info_by_material.insert(split_name.clone(), (has_uvs, has_normals));

                if split_materials
                    .iter()
                    .any(|material: &GltfMaterial| material.name == split_name)
                {
                    continue;
                }

                let mut material = materials
                    .iter()
                    .find(|material| material.name == original_name)
                    .cloned()
                    .unwrap_or_else(|| default_material(options, warnings));
                if !has_uvs {
                    material.remove_textures();
                }
                material.name = split_name;
                split_materials.push(material);
            }
        }
    }

    split_materials
}

fn get_split_material_name(
    original: &str,
    info: (bool, bool),
    primitive_info_by_material: &HashMap<String, (bool, bool)>,
) -> String {
    let mut name = original.to_string();
    let mut suffix = 2;
    while let Some(existing) = primitive_info_by_material.get(&name) {
        if *existing == info {
            break;
        }
        name = format!("{original}-{suffix}");
        suffix += 1;
    }
    name
}

fn requires_uint32_indices(nodes: &[Node]) -> bool {
    nodes.iter().any(|node| {
        node.meshes.iter().any(|mesh| {
            mesh.primitives
                .iter()
                .any(|primitive| primitive.positions.len() / 3 > 65534)
        })
    })
}

fn add_vertex_attribute(gltf: &mut Gltf, values: &[f32], components: usize, name: String) -> usize {
    let count = values.len() / components;
    let mut min = vec![f64::INFINITY; components];
    let mut max = vec![f64::NEG_INFINITY; components];
    for i in 0..count {
        for j in 0..components {
            let value = values[i * components + j] as f64;
            if value < min[j] {
                min[j] = value;
            }
            if value > max[j] {
                max[j] = value;
            }
        }
    }
    let accessor = Accessor {
        name: Some(name),
        component_type: FLOAT,
        count,
        min: Some(min),
        max: Some(max),
        type_: if components == 3 { "VEC3" } else { "VEC2" }.to_string(),
        buffer_view: None,
        byte_offset: None,
    };
    let index = gltf.accessors.len();
    gltf.accessors.push(accessor);
    index
}

fn add_index_array(gltf: &mut Gltf, values: &[u32], uint32_indices: bool, name: String) -> usize {
    let count = values.len();
    let min = values.iter().copied().min().unwrap_or(0) as f64;
    let max = values.iter().copied().max().unwrap_or(0) as f64;
    let accessor = Accessor {
        name: Some(name),
        component_type: if uint32_indices {
            UNSIGNED_INT
        } else {
            UNSIGNED_SHORT
        },
        count,
        min: Some(vec![min]),
        max: Some(vec![max]),
        type_: "SCALAR".to_string(),
        buffer_view: None,
        byte_offset: None,
    };
    let index = gltf.accessors.len();
    gltf.accessors.push(accessor);
    index
}

fn add_buffers(
    gltf: &mut Gltf,
    buffer_state: BufferState,
    name: &str,
    separate: bool,
) -> BufferOutput {
    let total: usize = buffer_state
        .positions
        .iter()
        .chain(buffer_state.normals.iter())
        .chain(buffer_state.uvs.iter())
        .chain(buffer_state.indices.iter())
        .map(|(_, bytes)| bytes.len())
        .sum();

    if separate && total > BUFFER_MAX_BYTE_LENGTH {
        return add_separate_buffers(gltf, buffer_state, name);
    }
    add_combined_buffers(gltf, buffer_state, name)
}

fn add_combined_buffers(gltf: &mut Gltf, buffer_state: BufferState, name: &str) -> BufferOutput {
    let groups = [
        (buffer_state.positions, 12, ARRAY_BUFFER),
        (buffer_state.normals, 12, ARRAY_BUFFER),
        (buffer_state.uvs, 8, ARRAY_BUFFER),
        (buffer_state.indices, 0, ELEMENT_ARRAY_BUFFER),
    ];

    let mut binary = Vec::new();
    for (group, byte_stride, target) in groups {
        if group.is_empty() {
            continue;
        }
        let view_index = gltf.buffer_views.len();
        let byte_offset = gltf
            .buffer_views
            .last()
            .map_or(0, |view| view.byte_offset.unwrap_or(0) + view.byte_length);
        let byte_length = group.iter().map(|(_, bytes)| bytes.len()).sum();
        let mut accessor_offset = 0;
        for (accessor, bytes) in group {
            gltf.accessors[accessor].buffer_view = Some(view_index);
            gltf.accessors[accessor].byte_offset = Some(accessor_offset);
            accessor_offset += bytes.len();
            binary.extend_from_slice(&bytes);
        }
        gltf.buffer_views.push(BufferView {
            name: Some(format!("bufferView_{view_index}")),
            buffer: 0,
            byte_length,
            byte_offset: Some(byte_offset),
            byte_stride: (byte_stride != 0).then_some(byte_stride),
            target: Some(target),
        });
    }
    pad_to_4(&mut binary);
    gltf.buffers.push(Buffer {
        name: Some(name.to_string()),
        byte_length: binary.len(),
        uri: None,
    });
    BufferOutput {
        sources: vec![binary.clone()],
        binary,
    }
}

fn add_separate_buffers(gltf: &mut Gltf, buffer_state: BufferState, name: &str) -> BufferOutput {
    let groups = [
        (buffer_state.positions, 12, ARRAY_BUFFER),
        (buffer_state.normals, 12, ARRAY_BUFFER),
        (buffer_state.uvs, 8, ARRAY_BUFFER),
        (buffer_state.indices, 0, ELEMENT_ARRAY_BUFFER),
    ];

    let mut sources = Vec::new();
    for (group, byte_stride, target) in groups {
        for (accessor, bytes) in group {
            let buffer_index = gltf.buffers.len();
            let view_index = gltf.buffer_views.len();
            gltf.buffers.push(Buffer {
                name: Some(format!("{name}_{buffer_index}")),
                byte_length: bytes.len(),
                uri: None,
            });
            gltf.buffer_views.push(BufferView {
                name: None,
                buffer: buffer_index,
                byte_length: bytes.len(),
                byte_offset: Some(0),
                byte_stride: (byte_stride != 0).then_some(byte_stride),
                target: Some(target),
            });
            gltf.accessors[accessor].buffer_view = Some(view_index);
            gltf.accessors[accessor].byte_offset = Some(0);
            sources.push(bytes);
        }
    }
    BufferOutput {
        binary: Vec::new(),
        sources,
    }
}

fn f32_buffer(values: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(values.len() * 4);
    for value in values {
        out.extend_from_slice(&value.to_le_bytes());
    }
    out
}

fn u32_buffer(values: &[u32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(values.len() * 4);
    for value in values {
        out.extend_from_slice(&value.to_le_bytes());
    }
    out
}

fn u16_buffer(values: &[u32]) -> Vec<u8> {
    let mut out = Vec::with_capacity((values.len() + values.len() % 2) * 2);
    for value in values {
        out.extend_from_slice(&(*value as u16).to_le_bytes());
    }
    if values.len() % 2 == 1 {
        out.extend_from_slice(&0u16.to_le_bytes());
    }
    out
}

fn pad_to_4(data: &mut Vec<u8>) {
    while !data.len().is_multiple_of(4) {
        data.push(0);
    }
}
