// Seedable mutation smoke test for the OBJ/MTL parsers.
// For coverage-guided fuzzing, use fuzz/fuzz_targets/parse_obj_mtl.rs.

use std::panic::{AssertUnwindSafe, catch_unwind};

use obj2gltf_rs::io::BundleProvider;
use obj2gltf_rs::{Options, convert};

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    fn next(&mut self) -> u64 {
        let mut value = self.0;
        value ^= value << 13;
        value ^= value >> 7;
        value ^= value << 17;
        self.0 = value;
        value
    }

    fn below(&mut self, upper: usize) -> usize {
        (self.next() % upper as u64) as usize
    }

    fn byte(&mut self) -> u8 {
        self.next() as u8
    }
}

fn mutate(data: &[u8], rng: &mut Rng) -> Vec<u8> {
    let mut out = data.to_vec();
    let operations = 1 + rng.below(6);
    for _ in 0..operations {
        match rng.below(6) {
            0 if !out.is_empty() => {
                let index = rng.below(out.len());
                out[index] ^= 1 << rng.below(8);
            }
            1 if !out.is_empty() => {
                let index = rng.below(out.len());
                out[index] = rng.byte();
            }
            2 => {
                let index = rng.below(out.len() + 1);
                out.insert(index, rng.byte());
            }
            3 if out.len() > 1 => {
                let index = rng.below(out.len());
                out.remove(index);
            }
            4 if out.len() > 2 => {
                let length = rng.below(out.len());
                out.truncate(length);
            }
            _ => {
                let index = rng.below(out.len() + 1);
                let tokens: &[&[u8]] = &[
                    b"f ",
                    b"v ",
                    b"vn ",
                    b"vt ",
                    b"usemtl ",
                    b"mtllib ",
                    b"\\\n",
                    b"not-a-command\n",
                    b"999999999999999999999 ",
                    b"-0 ",
                    b"1e999 ",
                    b"nan ",
                    b"\0",
                ];
                let token = tokens[rng.below(tokens.len())];
                out.splice(index..index, token.iter().copied());
            }
        }
    }
    out
}

fn random_number(rng: &mut Rng) -> String {
    match rng.below(8) {
        0 => "nan".to_string(),
        1 => "inf".to_string(),
        2 => "-1e999".to_string(),
        3 => "-0".to_string(),
        _ => format!("{:.3}", (rng.next() as i64 % 20000) as f64 / 100.0 - 100.0),
    }
}

fn random_index(rng: &mut Rng) -> String {
    match rng.below(8) {
        0 => "0".to_string(),
        1 => "-999".to_string(),
        2 => "999999".to_string(),
        3 => "abc".to_string(),
        _ => format!("{}", rng.below(40) as i64 - 8),
    }
}

fn random_obj(rng: &mut Rng) -> Vec<u8> {
    let mut out = String::from("mtllib model.mtl\n");
    for _ in 0..1 + rng.below(24) {
        match rng.below(10) {
            0 => out.push_str(&format!(
                "v {} {} {}\n",
                random_number(rng),
                random_number(rng),
                random_number(rng)
            )),
            1 => out.push_str(&format!(
                "vt {} {}\n",
                random_number(rng),
                random_number(rng)
            )),
            2 => out.push_str(&format!(
                "vn {} {} {}\n",
                random_number(rng),
                random_number(rng),
                random_number(rng)
            )),
            3 => {
                out.push('f');
                for _ in 0..3 + rng.below(5) {
                    out.push(' ');
                    match rng.below(4) {
                        0 => out.push_str(&random_index(rng)),
                        1 => out.push_str(&format!("{}/{}", random_index(rng), random_index(rng))),
                        2 => out.push_str(&format!(
                            "{}/{}/{}",
                            random_index(rng),
                            random_index(rng),
                            random_index(rng)
                        )),
                        _ => out.push_str(&format!("{}//{}", random_index(rng), random_index(rng))),
                    }
                }
                out.push('\n');
            }
            4 => out.push_str("usemtl fuzz\n"),
            5 => out.push_str("o Object\n"),
            6 => out.push_str("g Group\n"),
            7 => out.push_str("s 1\n"),
            8 => out.push_str("# comment\n"),
            _ => out.push_str("not-a-command\n"),
        }
    }
    out.into_bytes()
}

fn options_for(index: usize) -> Options {
    let mut options = Options {
        binary: !index.is_multiple_of(7),
        ..Options::default()
    };
    match index % 6 {
        0 => {}
        1 => options.check_transparency = true,
        2 => options.double_sided_material = true,
        3 => options.metallic_roughness = true,
        4 => options.specular_glossiness = true,
        5 => options.pack_occlusion = true,
        _ => unreachable!(),
    }
    options
}

#[test]
fn parser_mutations_do_not_panic() {
    let basic_obj = include_bytes!("fixtures/blender-basic/blender-basic.obj");
    let basic_mtl = include_bytes!("fixtures/blender-basic/blender-basic.mtl");
    let textured_obj = include_bytes!("fixtures/blender-textured/blender-textured.obj");
    let textured_mtl = include_bytes!("fixtures/blender-textured/blender-textured.mtl");
    let checker_png = include_bytes!("fixtures/blender-textured/textures/checker.png");
    let normal_png = include_bytes!("fixtures/blender-textured/textures/normal.png");

    let mut rng = Rng::new(0x9e37_79b9_7f4a_7c15);
    for iteration in 0..5000 {
        let options = options_for(iteration);
        let result = if iteration % 3 == 0 {
            let obj = random_obj(&mut rng);
            let mtl = mutate(
                if iteration % 2 == 0 {
                    basic_mtl
                } else {
                    textured_mtl
                },
                &mut rng,
            );
            let mut bundle = BundleProvider::new();
            bundle.insert("model.obj", obj);
            bundle.insert("model.mtl", mtl);
            catch_unwind(AssertUnwindSafe(|| {
                let _ = convert(&bundle, "model.obj", &options);
            }))
        } else {
            let textured = iteration % 2 == 0;
            let mut bundle = BundleProvider::new();
            if textured {
                bundle.insert("blender-textured.obj", mutate(textured_obj, &mut rng));
                bundle.insert("blender-textured.mtl", mutate(textured_mtl, &mut rng));
                bundle.insert("textures/checker.png", checker_png.to_vec());
                bundle.insert("textures/normal.png", normal_png.to_vec());
                catch_unwind(AssertUnwindSafe(|| {
                    let _ = convert(&bundle, "blender-textured.obj", &options);
                }))
            } else {
                bundle.insert("blender-basic.obj", mutate(basic_obj, &mut rng));
                bundle.insert("blender-basic.mtl", mutate(basic_mtl, &mut rng));
                catch_unwind(AssertUnwindSafe(|| {
                    let _ = convert(&bundle, "blender-basic.obj", &options);
                }))
            }
        };
        assert!(result.is_ok(), "panic in fuzz iteration {iteration}");
    }
}
