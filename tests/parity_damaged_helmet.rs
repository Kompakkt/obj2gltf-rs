mod common;

use common::compare_glb;
use obj2gltf_rs::io::FsProvider;
use obj2gltf_rs::{Options, convert};

#[test]
fn damaged_helmet_matches_obj2gltf_reference() {
    let reference = std::fs::read("examples/damaged-helmet/DamagedHelmet-obj2gltf-export.glb")
        .expect("reference GLB is present");

    let options = Options {
        binary: true,
        ..Options::default()
    };
    let conversion = convert(
        &FsProvider,
        "examples/damaged-helmet/DamagedHelmet.obj",
        &options,
    )
    .expect("conversion succeeds");
    assert!(conversion.warnings.is_empty(), "{:?}", conversion.warnings);
    let our_glb = conversion.glb.expect("binary output");

    compare_glb(&reference, &our_glb, true).expect("DamagedHelmet parity");
}
