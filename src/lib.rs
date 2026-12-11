pub mod error;
pub mod glb;
pub mod gltf;
pub mod io;
pub mod mtl;
pub mod obj;
pub mod texture;

pub use error::{Error, Result};
pub use io::{BundleProvider, FileProvider};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Axis {
    X,
    #[default]
    Y,
    Z,
}

impl Axis {
    pub fn parse(value: &str) -> Result<Self> {
        match value.to_ascii_uppercase().as_str() {
            "X" => Ok(Axis::X),
            "Y" => Ok(Axis::Y),
            "Z" => Ok(Axis::Z),
            _ => Err(Error::InvalidOption(format!(
                "up axis must be X, Y, or Z, got '{value}'"
            ))),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct OverridingTextures {
    pub metallic_roughness_occlusion: Option<String>,
    pub specular_glossiness: Option<String>,
    pub occlusion: Option<String>,
    pub normal: Option<String>,
    pub base_color: Option<String>,
    pub emissive: Option<String>,
    pub alpha: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Options {
    pub binary: bool,
    pub separate: bool,
    pub separate_textures: bool,
    pub check_transparency: bool,
    pub double_sided_material: bool,
    pub secure: bool,
    pub pack_occlusion: bool,
    pub metallic_roughness: bool,
    pub specular_glossiness: bool,
    pub unlit: bool,
    pub overrides: OverridingTextures,
    pub input_up_axis: Axis,
    pub output_up_axis: Axis,
    pub triangle_winding_order_sanitization: bool,
    pub generator: String,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            binary: false,
            separate: false,
            separate_textures: false,
            check_transparency: false,
            double_sided_material: false,
            secure: false,
            pack_occlusion: false,
            metallic_roughness: false,
            specular_glossiness: false,
            unlit: false,
            overrides: OverridingTextures::default(),
            input_up_axis: Axis::Y,
            output_up_axis: Axis::Y,
            triangle_winding_order_sanitization: false,
            generator: "obj2gltf-rs".to_string(),
        }
    }
}

impl Options {
    /// Validate and normalize options the same way obj2gltf does.
    pub fn normalize(&mut self) -> Result<()> {
        let modes = [
            self.metallic_roughness,
            self.specular_glossiness,
            self.unlit,
        ]
        .into_iter()
        .filter(|v| *v)
        .count();
        if modes > 1 {
            return Err(Error::InvalidOption(
                "Only one material type may be set from [metallicRoughness, specularGlossiness, unlit].".to_string(),
            ));
        }
        if self.overrides.metallic_roughness_occlusion.is_some()
            && self.overrides.specular_glossiness.is_some()
        {
            return Err(Error::InvalidOption(
                "metallicRoughnessOcclusionTexture and specularGlossinessTexture cannot both be defined.".to_string(),
            ));
        }
        if self.overrides.metallic_roughness_occlusion.is_some() {
            self.metallic_roughness = true;
            self.specular_glossiness = false;
            self.pack_occlusion = true;
        }
        if self.overrides.specular_glossiness.is_some() {
            self.metallic_roughness = false;
            self.specular_glossiness = true;
        }
        self.separate_textures = self.separate_textures || self.separate;
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct Resource {
    pub name: String,
    pub data: Vec<u8>,
}

#[derive(Debug, Default)]
pub struct Conversion {
    pub glb: Option<Vec<u8>>,
    pub gltf: Option<String>,
    pub buffers: Vec<Resource>,
    pub images: Vec<Resource>,
    pub warnings: Vec<String>,
}

/// Convert an OBJ file to glTF or GLB.
pub fn convert(
    provider: &dyn FileProvider,
    obj_path: &str,
    options: &Options,
) -> Result<Conversion> {
    let mut options = options.clone();
    options.normalize()?;
    let mut warnings = Vec::new();
    let obj = obj::load_obj(provider, obj_path, &options, &mut warnings)?;
    gltf::create_and_write(obj, &options, &mut warnings)
}

#[cfg(target_arch = "wasm32")]
mod wasm;
