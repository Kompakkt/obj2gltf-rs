import { Worker } from "node:worker_threads";
import { join } from "node:path";

const repo = process.cwd();
const modelDir = join(repo, "examples/damaged-helmet");
const wasmPath = join(repo, "target/wasm32-unknown-unknown/release/obj2gltf_rs.wasm");
const nativePath = join(process.env.JCODE_SCRATCH_DIR ?? "/tmp", "wasm-worker-native.glb");

const native = Bun.spawn([
  join(repo, "target/debug/obj2gltf-rs"),
  "-i", join(modelDir, "DamagedHelmet.obj"),
  "-b", "-o", nativePath,
], { stdout: "ignore", stderr: "inherit" });
if (await native.exited !== 0) throw new Error("native converter failed");
const nativeGlb = await Bun.file(nativePath).bytes();

const worker = new Worker(new URL("./worker.ts", import.meta.url));
const started = performance.now();
const result = await new Promise<any>((resolve, reject) => {
  worker.once("message", resolve);
  worker.once("error", reject);
  worker.postMessage({ wasmPath, modelDir, objName: "DamagedHelmet.obj" });
});
const roundTrip = performance.now() - started;
await worker.terminate();

if (!result.ok) throw new Error(result.error);
const glb = new Uint8Array(result.glb);
let identical = glb.length === nativeGlb.length;
if (identical) {
  for (let i = 0; i < glb.length; i++) {
    if (glb[i] !== nativeGlb[i]) {
      identical = false;
      break;
    }
  }
}

console.log(JSON.stringify({
  glbBytes: glb.length,
  nativeBytes: nativeGlb.length,
  identical,
  conversionMs: Number(result.elapsed.toFixed(1)),
  roundTripMs: Number(roundTrip.toFixed(1)),
  wasmMemoryBytes: result.wasmMemoryBytes,
  inputBytes: result.inputBytes,
}, null, 2));

if (!identical) process.exit(1);
