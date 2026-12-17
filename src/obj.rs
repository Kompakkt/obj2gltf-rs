use std::collections::HashMap;

use crate::Options;
use crate::error::{Error, Result};
use crate::io::{FileProvider, file_name, file_stem, is_outside, join_path, parent_dir};
use crate::mtl::{GltfMaterial, load_mtl, parse_float};
use crate::texture::Texture;

#[derive(Debug, Clone, Default)]
pub struct Primitive {
    pub material: Option<String>,
    pub indices: Vec<u32>,
    pub positions: Vec<f32>,
    pub normals: Vec<f32>,
    pub uvs: Vec<f32>,
}

#[derive(Debug, Clone, Default)]
pub struct Mesh {
    pub name: Option<String>,
    pub primitives: Vec<Primitive>,
}

#[derive(Debug, Clone, Default)]
pub struct Node {
    pub name: Option<String>,
    pub meshes: Vec<Mesh>,
}

#[derive(Debug)]
pub struct ObjData<'a> {
    pub nodes: Vec<Node>,
    pub materials: Vec<GltfMaterial>,
    pub textures: Vec<Texture<'a>>,
    pub name: String,
}

#[derive(Debug, Clone, Copy)]
struct AxisTransform {
    m: [[f64; 3]; 3],
}

fn axis_transform(input: crate::Axis, output: crate::Axis) -> Option<AxisTransform> {
    use crate::Axis::*;
    // Cesium 1.86.1 builds these from sin/cos of PI/2, so the diagonal terms
    // are 6.123233995736766e-17 rather than exact zero. Matching those values
    // keeps converted normals byte-identical to obj2gltf.
    const C: f64 = 6.123233995736766e-17;
    let m = match (input, output) {
        (X, X) | (Y, Y) | (Z, Z) => return None,
        (X, Y) => [[C, -1.0, 0.0], [1.0, C, 0.0], [0.0, 0.0, 1.0]],
        (X, Z) => [[C, 0.0, -1.0], [0.0, 1.0, 0.0], [1.0, 0.0, C]],
        (Y, X) => [[C, 1.0, 0.0], [-1.0, C, 0.0], [0.0, 0.0, 1.0]],
        (Y, Z) => [[1.0, 0.0, 0.0], [0.0, C, -1.0], [0.0, 1.0, C]],
        (Z, X) => [[C, 0.0, 1.0], [0.0, 1.0, 0.0], [-1.0, 0.0, C]],
        (Z, Y) => [[1.0, 0.0, 0.0], [0.0, C, 1.0], [0.0, -1.0, C]],
    };
    Some(AxisTransform { m })
}

fn transform_point(m: Option<AxisTransform>, x: f64, y: f64, z: f64) -> (f64, f64, f64) {
    match m {
        None => (x, y, z),
        Some(AxisTransform { m }) => (
            m[0][0] * x + m[0][1] * y + m[0][2] * z,
            m[1][0] * x + m[1][1] * y + m[1][2] * z,
            m[2][0] * x + m[2][1] * y + m[2][2] * z,
        ),
    }
}

#[derive(Debug, Clone, Copy)]
struct FaceVertex {
    position: usize,
    uv: Option<usize>,
    normal: Option<usize>,
}

type VertexKey = (usize, Option<usize>, Option<usize>);

struct ObjParser {
    nodes: Vec<Node>,
    current_node: usize,
    current_mesh: usize,
    current_primitive: usize,
    active_material: Option<String>,
    global_positions: Vec<f32>,
    global_normals: Vec<f32>,
    global_uvs: Vec<f32>,
    vertex_cache: HashMap<VertexKey, u32>,
    vertex_cache_count: usize,
    vertex_count: usize,
    axis: Option<AxisTransform>,
    sanitize_winding: bool,
    line_buffer: String,
    mtl_paths: Vec<String>,
    uses_materials: bool,
}

pub fn load_obj<'a>(
    provider: &'a dyn FileProvider,
    obj_path: &str,
    options: &Options,
    warnings: &mut Vec<String>,
) -> Result<ObjData<'a>> {
    let bytes = provider
        .read(obj_path)
        .ok_or_else(|| Error::MissingFile(obj_path.to_string()))?;
    let text = String::from_utf8_lossy(&bytes);
    let text = text.trim_start_matches('\u{feff}');

    let mut parser = ObjParser {
        nodes: Vec::new(),
        current_node: 0,
        current_mesh: 0,
        current_primitive: 0,
        active_material: None,
        global_positions: Vec::new(),
        global_normals: Vec::new(),
        global_uvs: Vec::new(),
        vertex_cache: HashMap::new(),
        vertex_cache_count: 0,
        vertex_count: 0,
        axis: axis_transform(options.input_up_axis, options.output_up_axis),
        sanitize_winding: options.triangle_winding_order_sanitization,
        line_buffer: String::new(),
        mtl_paths: Vec::new(),
        uses_materials: false,
    };

    parser.add_node(None);

    for (index, raw_line) in text.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        parser.parse_line(line, index + 1)?;
    }

    let obj_dir = parent_dir(obj_path);
    finish_loading(
        parser.nodes,
        parser.mtl_paths,
        obj_path,
        obj_dir,
        parser.uses_materials,
        provider,
        options,
        warnings,
    )
}

impl ObjParser {
    fn add_node(&mut self, name: Option<String>) {
        self.nodes.push(Node {
            name: normalize_name(name),
            meshes: Vec::new(),
        });
        self.current_node = self.nodes.len() - 1;
        self.add_mesh(None);
    }

    fn add_mesh(&mut self, name: Option<String>) {
        let node = &mut self.nodes[self.current_node];
        node.meshes.push(Mesh {
            name: normalize_name(name),
            primitives: Vec::new(),
        });
        self.current_mesh = node.meshes.len() - 1;
        self.add_primitive();
    }

    fn add_primitive(&mut self) {
        let mesh = &mut self.nodes[self.current_node].meshes[self.current_mesh];
        mesh.primitives.push(Primitive {
            material: self.active_material.clone(),
            ..Primitive::default()
        });
        self.current_primitive = mesh.primitives.len() - 1;
        self.vertex_cache.clear();
        self.vertex_cache_count = 0;
        self.vertex_count = 0;
    }

    fn reuse_primitive(&mut self, match_attributes: Option<(bool, bool)>) {
        let primitives = &self.nodes[self.current_node].meshes[self.current_mesh].primitives;
        for (index, primitive) in primitives.iter().enumerate() {
            if primitive.material == self.active_material
                && match_attributes.is_none_or(|(has_uvs, has_normals)| {
                    self.primitive_matches(primitive, has_uvs, has_normals)
                })
            {
                self.current_primitive = index;
                self.vertex_cache.clear();
                self.vertex_cache_count = 0;
                self.vertex_count = primitive.positions.len() / 3;
                return;
            }
        }
        self.add_primitive();
    }

    fn current_primitive(&self) -> &Primitive {
        &self.nodes[self.current_node].meshes[self.current_mesh].primitives[self.current_primitive]
    }

    fn primitive_matches(&self, primitive: &Primitive, has_uvs: bool, has_normals: bool) -> bool {
        (!primitive.uvs.is_empty()) == has_uvs && (!primitive.normals.is_empty()) == has_normals
    }

    fn check_primitive(&mut self, has_uvs: bool, has_normals: bool) {
        let primitive = self.current_primitive();
        if primitive.indices.is_empty() {
            return;
        }
        if self.primitive_matches(primitive, has_uvs, has_normals) {
            return;
        }
        self.reuse_primitive(Some((has_uvs, has_normals)));
    }

    fn use_material(&mut self, name: Option<String>) {
        self.active_material = normalize_name(name);
        self.uses_materials = true;
        self.reuse_primitive(None);
    }

    fn parse_line(&mut self, line: &str, line_no: usize) -> Result<()> {
        if line.starts_with('#') {
            return Ok(());
        }

        if let Some(name) = command_rest(line, 'o') {
            self.add_node(Some(name.to_string()));
        } else if let Some(name) = command_rest(line, 'g') {
            self.add_mesh(Some(name.to_string()));
        } else if starts_with_ci(line, "usemtl") {
            let name = slice_after(line, 7).trim().to_string();
            self.use_material(Some(name));
        } else if starts_with_ci(line, "mtllib") {
            let rest = slice_after(line, 7).trim();
            self.mtl_paths.extend(get_mtl_paths(rest));
        } else if let Some(rest) = command_rest(line, 'v') {
            let values = parse_floats(rest, 3);
            if values.len() >= 3 {
                let (x, y, z) = transform_point(self.axis, values[0], values[1], values[2]);
                self.global_positions.push(x as f32);
                self.global_positions.push(y as f32);
                self.global_positions.push(z as f32);
            }
        } else if let Some(rest) = command_rest_starting(line, "vt") {
            let values = parse_floats(rest, 2);
            if values.len() >= 2 {
                self.global_uvs.push(values[0] as f32);
                self.global_uvs.push((1.0 - values[1]) as f32);
            }
        } else if let Some(rest) = command_rest_starting(line, "vn") {
            let values = parse_floats(rest, 3);
            if values.len() >= 3 {
                let mut nx = values[0];
                let mut ny = values[1];
                let mut nz = values[2];
                let length = (nx * nx + ny * ny + nz * nz).sqrt();
                if length == 0.0 {
                    nx = 0.0;
                    ny = 0.0;
                    nz = 1.0;
                } else {
                    nx /= length;
                    ny /= length;
                    nz /= length;
                }
                let (nx, ny, nz) = transform_point(self.axis, nx, ny, nz);
                self.global_normals.push(nx as f32);
                self.global_normals.push(ny as f32);
                self.global_normals.push(nz as f32);
            }
        } else {
            if let Some(stripped) = line.strip_suffix('\\') {
                self.line_buffer.push_str(stripped);
                return Ok(());
            }
            self.line_buffer.push_str(line);
            if self.line_buffer.starts_with("f ") {
                self.add_face(&self.line_buffer.clone(), line_no)?;
            }
            self.line_buffer.clear();
        }
        Ok(())
    }

    fn add_face(&mut self, line: &str, line_no: usize) -> Result<()> {
        let tokens: Vec<&str> = line[2..].split_whitespace().collect();
        let mut vertices: Vec<FaceVertex> = Vec::with_capacity(tokens.len());
        for token in tokens {
            let mut parts = token.split('/');
            let Some(position_text) = parts.next() else {
                continue;
            };
            let Ok(position_raw) = position_text.parse::<i64>() else {
                continue;
            };
            let Some(position) = correct_index(position_raw, self.global_positions.len() / 3)
            else {
                continue;
            };
            let uv = parts
                .next()
                .filter(|value| !value.is_empty())
                .and_then(|value| value.parse::<i64>().ok())
                .and_then(|value| correct_index(value, self.global_uvs.len() / 2));
            let normal = parts
                .next()
                .filter(|value| !value.is_empty())
                .and_then(|value| value.parse::<i64>().ok())
                .and_then(|value| correct_index(value, self.global_normals.len() / 3));
            vertices.push(FaceVertex {
                position,
                uv,
                normal,
            });
        }
        if vertices.len() < 3 {
            return Ok(());
        }

        let has_uvs = vertices[0].uv.is_some();
        let has_normals = vertices[0].normal.is_some();
        self.check_primitive(has_uvs, has_normals);

        if vertices.len() == 3 {
            let winding_correct = !self.sanitize_winding
                || self.check_winding_correct(
                    vertices[0].position,
                    vertices[1].position,
                    vertices[2].position,
                    vertices[0].normal,
                );
            let mut indices = [0u32; 3];
            for (i, vertex) in vertices.iter().enumerate() {
                indices[i] = self.add_vertex(*vertex, line_no)?;
            }
            self.push_triangle(indices[0], indices[1], indices[2], winding_correct);
        } else {
            let mut vertex_indices = Vec::with_capacity(vertices.len());
            let mut points = Vec::with_capacity(vertices.len());
            for vertex in &vertices {
                let index = self.add_vertex(*vertex, line_no)?;
                vertex_indices.push(index);
                let p = vertex.position * 3;
                points.push([
                    self.global_positions[p] as f64,
                    self.global_positions[p + 1] as f64,
                    self.global_positions[p + 2] as f64,
                ]);
            }
            if let Some((triangulation, winding_correct)) = triangulate_polygon(&points) {
                for triangle in triangulation.as_chunks::<3>().0 {
                    self.push_triangle(
                        vertex_indices[triangle[0]],
                        vertex_indices[triangle[1]],
                        vertex_indices[triangle[2]],
                        winding_correct,
                    );
                }
            }
        }
        Ok(())
    }

    fn push_triangle(&mut self, a: u32, b: u32, c: u32, winding_correct: bool) {
        let primitive = &mut self.nodes[self.current_node].meshes[self.current_mesh].primitives
            [self.current_primitive];
        if winding_correct {
            primitive.indices.extend_from_slice(&[a, b, c]);
        } else {
            primitive.indices.extend_from_slice(&[a, c, b]);
        }
    }

    fn add_vertex(&mut self, vertex: FaceVertex, line_no: usize) -> Result<u32> {
        let key = (vertex.position, vertex.uv, vertex.normal);
        if let Some(index) = self.vertex_cache.get(&key) {
            return Ok(*index);
        }

        if vertex.position * 3 + 2 >= self.global_positions.len() {
            return Err(Error::Parse {
                line: line_no,
                message: format!("position index {} is out of bounds", vertex.position + 1),
            });
        }
        if let Some(normal) = vertex.normal
            && normal * 3 + 2 >= self.global_normals.len()
        {
            return Err(Error::Parse {
                line: line_no,
                message: format!("normal index {} is out of bounds", normal + 1),
            });
        }
        if let Some(uv) = vertex.uv
            && uv * 2 + 1 >= self.global_uvs.len()
        {
            return Err(Error::Parse {
                line: line_no,
                message: format!("texture coordinate index {} is out of bounds", uv + 1),
            });
        }

        let index = self.vertex_count as u32;
        self.vertex_count += 1;
        self.vertex_cache.insert(key, index);

        let p = vertex.position * 3;
        let position = [
            self.global_positions[p],
            self.global_positions[p + 1],
            self.global_positions[p + 2],
        ];
        let normal = vertex.normal.map(|n| {
            let n = n * 3;
            [
                self.global_normals[n],
                self.global_normals[n + 1],
                self.global_normals[n + 2],
            ]
        });
        let uv = vertex.uv.map(|u| {
            let u = u * 2;
            (self.global_uvs[u], self.global_uvs[u + 1])
        });

        let primitive = &mut self.nodes[self.current_node].meshes[self.current_mesh].primitives
            [self.current_primitive];
        primitive.positions.extend_from_slice(&position);
        if let Some(normal) = normal {
            primitive.normals.extend_from_slice(&normal);
        }
        if let Some((u, v)) = uv {
            primitive.uvs.push(u);
            primitive.uvs.push(v);
        }

        self.vertex_cache_count += 1;
        if self.vertex_cache_count > 1_000_000 {
            self.vertex_cache.clear();
            self.vertex_cache_count = 0;
        }
        Ok(index)
    }

    fn check_winding_correct(
        &self,
        p1: usize,
        p2: usize,
        p3: usize,
        normal_index: Option<usize>,
    ) -> bool {
        let Some(normal_index) = normal_index else {
            return true;
        };
        let n = normal_index * 3;
        if n + 2 >= self.global_normals.len() {
            return true;
        }
        let normal = [
            self.global_normals[n] as f64,
            self.global_normals[n + 1] as f64,
            self.global_normals[n + 2] as f64,
        ];
        let a = self.position_at(p1);
        let b = self.position_at(p2);
        let c = self.position_at(p3);
        let ba = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let ca = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let cross = [
            ba[1] * ca[2] - ba[2] * ca[1],
            ba[2] * ca[0] - ba[0] * ca[2],
            ba[0] * ca[1] - ba[1] * ca[0],
        ];
        normal[0] * cross[0] + normal[1] * cross[1] + normal[2] * cross[2] >= 0.0
    }

    fn position_at(&self, index: usize) -> [f64; 3] {
        let i = index * 3;
        [
            self.global_positions[i] as f64,
            self.global_positions[i + 1] as f64,
            self.global_positions[i + 2] as f64,
        ]
    }
}

#[allow(clippy::too_many_arguments)]
fn finish_loading<'a>(
    nodes: Vec<Node>,
    mut mtl_paths: Vec<String>,
    obj_path: &str,
    obj_dir: &str,
    uses_materials: bool,
    provider: &'a dyn FileProvider,
    options: &Options,
    warnings: &mut Vec<String>,
) -> Result<ObjData<'a>> {
    let mut nodes = clean_nodes(nodes);
    if nodes.is_empty() {
        return Err(Error::Other(format!(
            "{obj_path} does not have any geometry data"
        )));
    }

    // Duplicate MTL references are removed before path normalization, as in obj2gltf.
    let mut seen = std::collections::HashSet::new();
    mtl_paths.retain(|path| seen.insert(path.clone()));

    let mut materials = Vec::new();
    let mut textures = Vec::new();
    for mtl_path in mtl_paths {
        let mtl_path = join_path(obj_dir, &mtl_path.replace('\\', "/"));
        let shallow_path = join_path(obj_dir, file_name(&mtl_path));

        let load_from = if options.secure && is_outside(&mtl_path, obj_dir) {
            warnings.push("The material file is outside of the obj directory and the secure flag is true. Attempting to read the material file from within the obj directory instead.".to_string());
            if provider.read(&shallow_path).is_some() {
                Some(shallow_path.clone())
            } else {
                warnings.push(format!(
                    "Could not read material file at {shallow_path}. Using default material instead."
                ));
                None
            }
        } else if provider.read(&mtl_path).is_some() {
            Some(mtl_path.clone())
        } else {
            warnings.push(format!(
                "Could not read material file at {mtl_path}. Attempting to read the material file from within the obj directory instead."
            ));
            if provider.read(&shallow_path).is_some() {
                Some(shallow_path.clone())
            } else {
                warnings.push(format!(
                    "Could not read material file at {shallow_path}. Using default material instead."
                ));
                None
            }
        };

        if let Some(path) = load_from {
            let (mut loaded, mut loaded_textures) = load_mtl(provider, &path, options, warnings)?;
            let offset = textures.len();
            for material in &mut loaded {
                material.remap_texture_ids(offset);
            }
            textures.append(&mut loaded_textures);
            materials.append(&mut loaded);
        }
    }

    if !materials.is_empty() && !uses_materials {
        let default_material = materials[0].name.clone();
        for node in &mut nodes {
            for mesh in &mut node.meshes {
                for primitive in &mut mesh.primitives {
                    if primitive.material.is_none() {
                        primitive.material = Some(default_material.clone());
                    }
                }
            }
        }
    }

    if let Some(unnamed) = materials.iter().find(|material| material.name.is_empty()) {
        let unnamed = unnamed.name.clone();
        for node in &mut nodes {
            for mesh in &mut node.meshes {
                for primitive in &mut mesh.primitives {
                    if primitive.material.is_none() {
                        primitive.material = Some(unnamed.clone());
                    }
                }
            }
        }
    }

    Ok(ObjData {
        nodes,
        materials,
        textures,
        name: file_stem(obj_path).to_string(),
    })
}

fn clean_nodes(nodes: Vec<Node>) -> Vec<Node> {
    let mut final_nodes = Vec::new();
    for mut node in nodes {
        let mut meshes = Vec::new();
        for mut mesh in node.meshes.drain(..) {
            mesh.primitives.retain(|primitive| {
                !primitive.indices.is_empty() && !primitive.positions.is_empty()
            });
            if !mesh.primitives.is_empty() {
                meshes.push(mesh);
            }
        }
        if meshes.is_empty() {
            continue;
        }
        let meshes_have_names = meshes.iter().any(|mesh| mesh.name.is_some());
        if node.name.is_none() && meshes_have_names {
            for mesh in meshes {
                final_nodes.push(Node {
                    name: mesh.name.clone(),
                    meshes: vec![mesh],
                });
            }
        } else {
            node.meshes = meshes;
            final_nodes.push(node);
        }
    }

    let mut used_names: HashMap<String, usize> = HashMap::new();
    for node in &mut final_nodes {
        set_default_name(&mut node.name, "Node", &mut used_names);
    }
    for node in &mut final_nodes {
        let default_name = format!("{}-Mesh", node.name.as_deref().unwrap_or("Node"));
        for mesh in &mut node.meshes {
            set_default_name(&mut mesh.name, &default_name, &mut used_names);
        }
    }
    final_nodes
}

fn set_default_name(
    name: &mut Option<String>,
    default_name: &str,
    used_names: &mut HashMap<String, usize>,
) {
    let mut value = name.clone().unwrap_or_else(|| default_name.to_string());
    if let Some(occurrences) = used_names.get_mut(&value) {
        let suffix = *occurrences;
        *occurrences += 1;
        value = format!("{value}_{suffix}");
    } else {
        used_names.insert(value.clone(), 1);
    }
    *name = Some(value);
}

fn correct_index(index: i64, count: usize) -> Option<usize> {
    if index > 0 {
        Some((index - 1) as usize)
    } else if index < 0 {
        let value = count as i64 + index;
        if value >= 0 {
            Some(value as usize)
        } else {
            None
        }
    } else {
        None
    }
}

fn triangulate_polygon(points: &[[f64; 3]]) -> Option<(Vec<usize>, bool)> {
    if points.len() < 3 {
        return None;
    }
    let projection = project_points_to_2d(points)?;

    let mut coords = Vec::with_capacity(points.len() * 2);
    for point in points {
        let v = [
            point[0] - projection.center[0],
            point[1] - projection.center[1],
            point[2] - projection.center[2],
        ];
        coords.push(dot(projection.axis1, v));
        coords.push(dot(projection.axis2, v));
    }
    if coords.iter().any(|value| !value.is_finite()) {
        return None;
    }

    let mut area = 0.0;
    for i in 0..points.len() {
        let j = (i + 1) % points.len();
        area += coords[i * 2] * coords[j * 2 + 1] - coords[j * 2] * coords[i * 2 + 1];
    }
    if !area.is_finite() || area == 0.0 {
        return None;
    }
    let mut distinct = Vec::with_capacity(points.len());
    for chunk in coords.as_chunks::<2>().0 {
        let point = (chunk[0], chunk[1]);
        if !distinct.contains(&point) {
            distinct.push(point);
        }
    }
    if distinct.len() < 3 {
        return None;
    }
    let winding_correct = area > 0.0;

    let Ok(indices) = earcutr::earcut(&coords, &[], 2) else {
        return None;
    };
    if indices.is_empty() {
        None
    } else {
        Some((indices, winding_correct))
    }
}

struct Projection2D {
    center: [f64; 3],
    axis1: [f64; 3],
    axis2: [f64; 3],
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn magnitude(v: [f64; 3]) -> f64 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

fn normalize(v: [f64; 3]) -> [f64; 3] {
    let mag = magnitude(v);
    [v[0] / mag, v[1] / mag, v[2] / mag]
}

// Column-major 3x3 helpers matching Cesium.Matrix3, used for OBB projection.
fn matrix_multiply(left: &[f64; 9], right: &[f64; 9]) -> [f64; 9] {
    let mut result = [0.0; 9];
    for column in 0..3 {
        for row in 0..3 {
            result[column * 3 + row] = (0..3)
                .map(|k| left[k * 3 + row] * right[column * 3 + k])
                .sum();
        }
    }
    result
}

fn matrix_transpose(matrix: &[f64; 9]) -> [f64; 9] {
    let mut result = [0.0; 9];
    for column in 0..3 {
        for row in 0..3 {
            result[column * 3 + row] = matrix[row * 3 + column];
        }
    }
    result
}

fn off_diagonal_frobenius_norm(matrix: &[f64; 9]) -> f64 {
    let row_val = [1usize, 0, 0];
    let col_val = [2usize, 2, 1];
    let mut norm = 0.0;
    for i in 0..3 {
        let temp = matrix[col_val[i] * 3 + row_val[i]];
        norm += 2.0 * temp * temp;
    }
    norm.sqrt()
}

fn frobenius_norm(matrix: &[f64; 9]) -> f64 {
    matrix.iter().map(|value| value * value).sum::<f64>().sqrt()
}

fn shur_decomposition(matrix: &[f64; 9]) -> [f64; 9] {
    const EPSILON15: f64 = 1.0e-15;
    let row_val = [1usize, 0, 0];
    let col_val = [2usize, 2, 1];
    let mut max_diagonal = 0.0;
    let mut rot_axis = 1usize;
    for i in 0..3 {
        let temp = matrix[col_val[i] * 3 + row_val[i]].abs();
        if temp > max_diagonal {
            rot_axis = i;
            max_diagonal = temp;
        }
    }
    let mut c = 1.0;
    let mut s = 0.0;
    let p = row_val[rot_axis];
    let q = col_val[rot_axis];
    if matrix[q * 3 + p].abs() > EPSILON15 {
        let qq = matrix[q * 3 + q];
        let pp = matrix[p * 3 + p];
        let qp = matrix[q * 3 + p];
        let tau = (qq - pp) / 2.0 / qp;
        let t = if tau < 0.0 {
            -1.0 / (-tau + (1.0 + tau * tau).sqrt())
        } else {
            1.0 / (tau + (1.0 + tau * tau).sqrt())
        };
        c = 1.0 / (1.0 + t * t).sqrt();
        s = t * c;
    }
    let mut result = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    result[p * 3 + p] = c;
    result[q * 3 + q] = c;
    result[q * 3 + p] = s;
    result[p * 3 + q] = -s;
    result
}

fn compute_eigen_decomposition(matrix: &[f64; 9]) -> [f64; 9] {
    const EPSILON20: f64 = 1.0e-20;
    let mut unitary = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    let mut diagonal = *matrix;
    let epsilon = EPSILON20 * frobenius_norm(&diagonal);
    let mut count = 0;
    let mut sweep = 0;
    while sweep < 10 && off_diagonal_frobenius_norm(&diagonal) > epsilon {
        let j = shur_decomposition(&diagonal);
        let j_transpose = matrix_transpose(&j);
        diagonal = matrix_multiply(&diagonal, &j);
        diagonal = matrix_multiply(&j_transpose, &diagonal);
        unitary = matrix_multiply(&unitary, &j);
        count += 1;
        if count > 2 {
            sweep += 1;
            count = 0;
        }
    }
    unitary
}

fn project_points_to_2d(points: &[[f64; 3]]) -> Option<Projection2D> {
    if points
        .iter()
        .any(|point| point.iter().any(|value| !value.is_finite()))
    {
        return None;
    }
    let inv_length = 1.0 / points.len() as f64;
    let mut mean = [0.0; 3];
    for point in points {
        mean[0] += point[0];
        mean[1] += point[1];
        mean[2] += point[2];
    }
    mean[0] *= inv_length;
    mean[1] *= inv_length;
    mean[2] *= inv_length;

    let (mut exx, mut exy, mut exz, mut eyy, mut eyz, mut ezz) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    for point in points {
        let x = point[0] - mean[0];
        let y = point[1] - mean[1];
        let z = point[2] - mean[2];
        exx += x * x;
        exy += x * y;
        exz += x * z;
        eyy += y * y;
        eyz += y * z;
        ezz += z * z;
    }
    exx *= inv_length;
    exy *= inv_length;
    exz *= inv_length;
    eyy *= inv_length;
    eyz *= inv_length;
    ezz *= inv_length;

    let covariance = [exx, exy, exz, exy, eyy, eyz, exz, eyz, ezz];
    if covariance.iter().any(|value| !value.is_finite()) {
        return None;
    }
    let unitary = compute_eigen_decomposition(&covariance);

    let e1 = [unitary[0], unitary[1], unitary[2]];
    let e2 = [unitary[3], unitary[4], unitary[5]];
    let e3 = [unitary[6], unitary[7], unitary[8]];
    let (mut u1, mut u2, mut u3) = (-f64::MAX, -f64::MAX, -f64::MAX);
    let (mut l1, mut l2, mut l3) = (f64::MAX, f64::MAX, f64::MAX);
    for point in points {
        let p = *point;
        u1 = u1.max(dot(e1, p));
        u2 = u2.max(dot(e2, p));
        u3 = u3.max(dot(e3, p));
        l1 = l1.min(dot(e1, p));
        l2 = l2.min(dot(e2, p));
        l3 = l3.min(dot(e3, p));
    }
    let s1 = 0.5 * (l1 + u1);
    let s2 = 0.5 * (l2 + u2);
    let s3 = 0.5 * (l3 + u3);
    let center = [
        e1[0] * s1 + e2[0] * s2 + e3[0] * s3,
        e1[1] * s1 + e2[1] * s2 + e3[1] * s3,
        e1[2] * s1 + e2[2] * s2 + e3[2] * s3,
    ];
    let scale = [0.5 * (u1 - l1), 0.5 * (u2 - l2), 0.5 * (u3 - l3)];
    let x_axis = [e1[0] * scale[0], e1[1] * scale[0], e1[2] * scale[0]];
    let y_axis = [e2[0] * scale[1], e2[1] * scale[1], e2[2] * scale[1]];
    let z_axis = [e3[0] * scale[2], e3[1] * scale[2], e3[2] * scale[2]];

    let x_mag = magnitude(x_axis);
    let y_mag = magnitude(y_axis);
    let z_mag = magnitude(z_axis);
    if !x_mag.is_finite() || !y_mag.is_finite() || !z_mag.is_finite() {
        return None;
    }
    if (x_mag == 0.0 && (y_mag == 0.0 || z_mag == 0.0)) || (y_mag == 0.0 && z_mag == 0.0) {
        return None;
    }
    let min = x_mag.min(y_mag).min(z_mag);
    let mut axis1 = None;
    let mut axis2 = None;
    if min == y_mag || min == z_mag {
        axis1 = Some(x_axis);
    }
    if min == x_mag {
        axis1 = Some(y_axis);
    } else if min == z_mag {
        axis2 = Some(y_axis);
    }
    if min == x_mag || min == y_mag {
        axis2 = Some(z_axis);
    }
    Some(Projection2D {
        center,
        axis1: normalize(axis1?),
        axis2: normalize(axis2?),
    })
}

fn get_mtl_paths(line: &str) -> Vec<String> {
    let mut line = line.trim().to_string();
    if line.len() >= 2 && line.starts_with('"') && line.ends_with('"') {
        line = line[1..line.len() - 1].to_string();
    }
    let parts: Vec<&str> = line.split(' ').collect();
    let mut paths = Vec::new();
    let mut start = 0;
    for (index, part) in parts.iter().enumerate() {
        if !has_extension(part, ".mtl") {
            continue;
        }
        paths.push(parts[start..=index].join(" "));
        start = index + 1;
    }
    paths
}

fn has_extension(path: &str, extension: &str) -> bool {
    file_name(path)
        .rfind('.')
        .is_some_and(|index| file_name(path)[index..] == *extension)
}

fn command_rest(line: &str, command: char) -> Option<&str> {
    let mut chars = line.chars();
    if chars.next()? != command {
        return None;
    }
    let rest = chars.as_str();
    rest.chars()
        .next()
        .is_some_and(|c| c.is_whitespace())
        .then(|| rest.trim_start())
}

fn command_rest_starting<'a>(line: &'a str, command: &str) -> Option<&'a str> {
    if !line.starts_with(command) {
        return None;
    }
    let rest = &line[command.len()..];
    rest.chars()
        .next()
        .is_some_and(|c| c.is_whitespace())
        .then(|| rest.trim_start())
}

fn parse_floats(value: &str, count: usize) -> Vec<f64> {
    value
        .split_whitespace()
        .take(count)
        .map(parse_float)
        .collect()
}

fn normalize_name(name: Option<String>) -> Option<String> {
    match name {
        Some(name) if name.is_empty() => None,
        other => other,
    }
}

fn starts_with_ci(value: &str, prefix: &str) -> bool {
    value
        .get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
}

fn slice_after(value: &str, index: usize) -> &str {
    value.get(index..).unwrap_or("")
}
