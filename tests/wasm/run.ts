import { readdir } from "node:fs/promises";
import { join, basename } from "node:path";
import { encodeBundle, loadConverter } from "./loader";

const repo = process.cwd();
const modelDir = join(repo, "examples/damaged-helmet");
const wasmPath = join(repo, "target/wasm32-unknown-unknown/release/obj2gltf_rs.wasm");
const nativePath = join(process.env.JCODE_SCRATCH_DIR ?? "/tmp", "wasm-native.glb");

const converter = await loadConverter(wasmPath);

const files = new Map<string, Uint8Array>();
for (const name of await readdir(modelDir)) {
  if (!/\.(obj|mtl|png|jpe?g)$/i.test(name)) continue;
  files.set(name, await Bun.file(join(modelDir, name)).bytes());
}

const bundle = encodeBundle("DamagedHelmet.obj", files);

const beforeMemory = process.memoryUsage().rss;
const start = performance.now();
const glb = converter.convert(bundle);
const elapsed = performance.now() - start;
const afterMemory = process.memoryUsage().rss;

// Produce a native reference with the same converter core.
const native = Bun.spawn([
  join(repo, "target/debug/obj2gltf-rs"),
  "-i", join(modelDir, "DamagedHelmet.obj"),
  "-b", "-o", nativePath,
], { stdout: "ignore", stderr: "inherit" });
const nativeExit = await native.exited;
if (nativeExit !== 0) throw new Error(`native converter exited with ${nativeExit}`);
const nativeGlb = await Bun.file(nativePath).bytes();

let identical = nativeGlb.length === glb.length;
if (identical) {
  for (let i = 0; i < glb.length; i++) {
    if (glb[i] !== nativeGlb[i]) {
      identical = false;
      break;
    }
  }
}

console.log(JSON.stringify({
  wasmBytes: (await Bun.file(wasmPath).size),
  inputBytes: bundle.length,
  glbBytes: glb.length,
  nativeBytes: nativeGlb.length,
  identical,
  elapsedMs: Number(elapsed.toFixed(1)),
  wasmMemoryBytes: converter.exports.memory.buffer.byteLength,
  rssDeltaBytes: afterMemory - beforeMemory,
}, null, 2));

if (!identical) process.exit(1);
