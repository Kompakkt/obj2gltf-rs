import { parentPort } from "node:worker_threads";
import { readdir } from "node:fs/promises";
import { join } from "node:path";
import { encodeBundle, loadConverter, type ConvertOptions } from "./loader";

interface Request {
  wasmPath: string;
  modelDir: string;
  objName: string;
  options?: ConvertOptions;
}

parentPort?.on("message", async (request: Request) => {
  try {
    const converter = await loadConverter(request.wasmPath);
    const files = new Map<string, Uint8Array>();
    for (const name of await readdir(request.modelDir)) {
      if (!/\.(obj|mtl|png|jpe?g)$/i.test(name)) continue;
      files.set(name, await Bun.file(join(request.modelDir, name)).bytes());
    }
    const bundle = encodeBundle(request.objName, files, request.options);
    const start = performance.now();
    const glb = converter.convert(bundle).slice();
    const elapsed = performance.now() - start;
    parentPort?.postMessage(
      {
        ok: true,
        glb: glb.buffer,
        elapsed,
        wasmMemoryBytes: converter.exports.memory.buffer.byteLength,
        inputBytes: bundle.length,
      },
      [glb.buffer],
    );
  } catch (error) {
    parentPort?.postMessage({ ok: false, error: String(error) });
  }
});
