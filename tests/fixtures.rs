mod common;

use std::path::Path;

use common::{accessor_bytes, compare_glb, decode_image, image_bytes, normalize, parse_glb};
use obj2gltf_rs::io::{BundleProvider, FsProvider};
use obj2gltf_rs::{Axis, Error, Options, convert};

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
        case("blender-basic", Options::default()),
        case("blender-triangulated", Options::default()),
        case("blender-no-attrs", Options::default()),
        case(
            "blender-axis",
            Options {
                input_up_axis: Axis::Z,
                output_up_axis: Axis::Y,
                ..Options::default()
            },
        ),
        case("blender-textured", Options::default()),
        case("blender-jpeg", Options::default()),
        case("blender-alpha", Options::default()),
        case(
            "blender-transparency-check",
            Options {
                check_transparency: true,
                ..Options::default()
            },
        ),
        case("blender-multimat", Options::default()),
        case("blender-objects", Options::default()),
        case("blender-groups", Options::default()),
        case("blender-ngons", Options::default()),
        case("blender-names", Options::default()),
        case("blender-smooth", Options::default()),
        case("blender-malformed-truncated-face", Options::default()),
        case("blender-malformed-missing-mtl", Options::default()),
        case("blender-malformed-missing-texture", Options::default()),
        case("blender-malformed-zero-area", Options::default()),
        case("blender-malformed-duplicate-names", Options::default()),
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

#[test]
fn blender_corrupt_textures_pass_through_like_obj2gltf() {
    let options = Options {
        binary: true,
        ..Options::default()
    };
    for name in [
        "blender-malformed-corrupt-png",
        "blender-malformed-corrupt-jpeg",
    ] {
        let obj = format!("tests/fixtures/{name}/{name}.obj");
        let reference = std::fs::read(format!("tests/fixtures/{name}/reference.glb")).unwrap();
        let conversion = convert(&FsProvider, &obj, &options)
            .unwrap_or_else(|e| panic!("{name}: conversion failed: {e}"));
        let glb = conversion.glb.unwrap_or_else(|| panic!("{name}: no GLB"));
        let (reference_json, reference_bin) = parse_glb(&reference);
        let (our_json, our_bin) = parse_glb(&glb);

        let accessors = our_json["accessors"].as_array().unwrap().len();
        assert_eq!(
            accessors,
            reference_json["accessors"].as_array().unwrap().len(),
            "{name}: accessor count differs"
        );
        for index in 0..accessors {
            assert_eq!(
                normalize(&our_json["accessors"][index]),
                normalize(&reference_json["accessors"][index]),
                "{name}: accessor {index} metadata differs"
            );
            assert_eq!(
                accessor_bytes(&our_json, &our_bin, index),
                accessor_bytes(&reference_json, &reference_bin, index),
                "{name}: accessor {index} data differs"
            );
        }

        let mut our_compare = our_json.clone();
        let mut reference_compare = reference_json.clone();
        for value in [&mut our_compare, &mut reference_compare] {
            let object = value.as_object_mut().unwrap();
            object.remove("buffers");
            object.remove("bufferViews");
        }
        assert_eq!(
            normalize(&our_compare),
            normalize(&reference_compare),
            "{name}: JSON differs"
        );

        let images = our_json["images"].as_array().unwrap().len();
        assert_eq!(
            images,
            reference_json["images"].as_array().unwrap().len(),
            "{name}: image count differs"
        );
        for index in 0..images {
            assert_eq!(
                our_json["images"][index]["name"], reference_json["images"][index]["name"],
                "{name}: image {index} name differs"
            );
            assert_eq!(
                our_json["images"][index]["mimeType"], reference_json["images"][index]["mimeType"],
                "{name}: image {index} mime type differs"
            );
            assert_eq!(
                image_bytes(&our_json, &our_bin, index),
                image_bytes(&reference_json, &reference_bin, index),
                "{name}: image {index} raw bytes differ"
            );
        }
    }
}

#[test]
fn blender_out_of_range_position_index_is_an_error() {
    let options = Options {
        binary: true,
        ..Options::default()
    };
    let error = convert(
        &FsProvider,
        "tests/fixtures/blender-malformed-out-of-range/blender-malformed-out-of-range.obj",
        &options,
    )
    .expect_err("out-of-range position index should fail conversion like obj2gltf");
    assert!(
        matches!(error, Error::Parse { .. }),
        "unexpected error: {error}"
    );
    assert!(
        error.to_string().contains("position index"),
        "unexpected error: {error}"
    );
}

#[test]
fn blender_large_u32_parity_when_generated() {
    let reference_path = Path::new("tests/fixtures/blender-large-u32/reference.glb");
    if !reference_path.exists() {
        eprintln!("skipping: run generate_corpus.py --include-large first");
        return;
    }
    let options = Options {
        binary: true,
        ..Options::default()
    };
    let reference = std::fs::read(reference_path).unwrap();
    let conversion = convert(
        &FsProvider,
        "tests/fixtures/blender-large-u32/blender-large-u32.obj",
        &options,
    )
    .unwrap();
    let glb = conversion.glb.unwrap();
    let (json, _) = parse_glb(&glb);
    let indices = json["meshes"][0]["primitives"][0]["indices"]
        .as_u64()
        .unwrap() as usize;
    assert_eq!(json["accessors"][indices]["componentType"], 5125);
    compare_glb(&reference, &glb, true).unwrap();
}
