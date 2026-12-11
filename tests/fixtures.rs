mod common;

use std::path::Path;

use common::{compare_glb, decode_image, image_bytes, parse_glb};
use obj2gltf_rs::io::{BundleProvider, FsProvider};
use obj2gltf_rs::{Axis, Options, convert};

struct Case {
    name: &'static str,
    obj: &'static str,
    options: Options,
    compare_image_pixels: bool,
}

fn case(name: &'static str, options: Options) -> Case {
    let obj = match name {
        "secure" => "tests/fixtures/secure/model/model.obj",
        _ => Box::leak(format!("tests/fixtures/{name}/{name}.obj").into_boxed_str()),
    };
    Case {
        name,
        obj,
        options,
        compare_image_pixels: true,
    }
}

fn cases() -> Vec<Case> {
    let mut cases = vec![
        case("quad", Options::default()),
        case("negative", Options::default()),
        case("groups", Options::default()),
        case("missing", Options::default()),
        case("alpha", Options::default()),
        case("jpeg", Options::default()),
        case("continuation", Options::default()),
        case(
            "transparency",
            Options {
                check_transparency: true,
                ..Options::default()
            },
        ),
        case(
            "doublesided",
            Options {
                double_sided_material: true,
                ..Options::default()
            },
        ),
        case(
            "secure",
            Options {
                secure: true,
                ..Options::default()
            },
        ),
        case("multimtl", Options::default()),
        case("names", Options::default()),
        case("splitmat", Options::default()),
        case("negvt", Options::default()),
        case("concave", Options::default()),
        case(
            "pack",
            Options {
                pack_occlusion: true,
                ..Options::default()
            },
        ),
        case(
            "mr",
            Options {
                metallic_roughness: true,
                ..Options::default()
            },
        ),
        case(
            "axis",
            Options {
                input_up_axis: Axis::Z,
                output_up_axis: Axis::Y,
                ..Options::default()
            },
        ),
        Case {
            name: "override",
            obj: "tests/fixtures/override/override.obj",
            options: Options {
                overrides: obj2gltf_rs::OverridingTextures {
                    base_color: Some("tests/fixtures/override/override.png".to_string()),
                    ..Default::default()
                },
                ..Options::default()
            },
            compare_image_pixels: true,
        },
        Case {
            name: "sg",
            obj: "tests/fixtures/sg/sg.obj",
            options: Options {
                specular_glossiness: true,
                ..Options::default()
            },
            compare_image_pixels: false,
        },
    ];
    for case in &mut cases {
        case.options.binary = true;
    }
    cases
}

#[test]
fn fixture_parity_with_obj2gltf() {
    for case in cases() {
        let reference_path = Path::new("tests/fixtures")
            .join(case.name)
            .join("reference.glb");
        let reference = std::fs::read(&reference_path)
            .unwrap_or_else(|e| panic!("{}: cannot read reference: {e}", case.name));
        let conversion = convert(&FsProvider, case.obj, &case.options)
            .unwrap_or_else(|e| panic!("{}: conversion failed: {e}", case.name));
        let glb = conversion
            .glb
            .unwrap_or_else(|| panic!("{}: no GLB", case.name));
        compare_glb(&reference, &glb, case.compare_image_pixels)
            .unwrap_or_else(|e| panic!("{}: {e}", case.name));
    }
}

#[test]
fn specular_glossiness_preserves_glossiness_alpha() {
    let options = Options {
        binary: true,
        specular_glossiness: true,
        ..Options::default()
    };
    let conversion = convert(&FsProvider, "tests/fixtures/sg/sg.obj", &options).unwrap();
    let (json, bin) = parse_glb(&conversion.glb.unwrap());
    let image = &json["images"][1];
    assert_eq!(image["name"], "spec_spec");
    let (width, height, pixels) = decode_image(&image_bytes(&json, &bin, 1), "image/png");
    assert_eq!((width, height), (4, 4));
    // The source spec.png has red values 0, 50, 100, 150 and the same value in
    // its alpha channel. obj2gltf writes RGB and loses glossiness; we keep it.
    let alpha: Vec<u8> = pixels.as_chunks::<4>().0.iter().map(|p| p[3]).collect();
    assert_eq!(
        alpha,
        vec![
            0, 50, 100, 150, 0, 50, 100, 150, 0, 50, 100, 150, 0, 50, 100, 150
        ]
    );
}

#[test]
fn bundle_provider_matches_filesystem_provider() {
    let mut bundle = BundleProvider::new();
    for entry in std::fs::read_dir("tests/fixtures/quad").unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().into_string().unwrap();
        if name.ends_with(".obj") {
            continue;
        }
        bundle.insert(format!("quad/{name}"), std::fs::read(entry.path()).unwrap());
    }
    bundle.insert(
        "quad/quad.obj",
        std::fs::read("tests/fixtures/quad/quad.obj").unwrap(),
    );

    let options = Options {
        binary: true,
        ..Options::default()
    };
    let via_bundle = convert(&bundle, "quad/quad.obj", &options).unwrap();
    let via_fs = convert(&FsProvider, "tests/fixtures/quad/quad.obj", &options).unwrap();
    assert_eq!(via_bundle.glb, via_fs.glb);

    let reference = std::fs::read("tests/fixtures/quad/reference.glb").unwrap();
    compare_glb(&reference, &via_bundle.glb.unwrap(), true).unwrap();
}
