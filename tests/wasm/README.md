# WASM runtime check

Build the converter and run the Bun harnesses:

```bash
cargo build --target wasm32-unknown-unknown --lib --release
cargo build                      # native binary used as the reference
bun tests/wasm/run.ts            # instantiate WASM on the main thread
bun tests/wasm/run-worker.ts     # instantiate WASM inside a Bun worker
```

Both harnesses convert `examples/damaged-helmet` and compare the GLB
byte-for-byte with the native CLI output. `run.ts` also prints elapsed time,
WASM memory, and RSS delta.

## Bundle format

`encodeBundle` in `loader.ts` writes the input expected by `o2g_convert`:

```
"O2GB" | u32 version=1
u32 objPathLen | objPath bytes
u32 fileCount | (u32 pathLen | path bytes | u32 dataLen | data bytes)*
u32 flags
u8 inputUpAxis | u8 outputUpAxis   (0=X, 1=Y, 2=Z)
(u32 len | bytes)*7               (metallicRoughnessOcclusion, specularGlossiness,
                                   occlusion, normal, baseColor, emissive, alpha)
```

Flags: bit 0 binary (required), 1 checkTransparency, 2 doubleSidedMaterial,
3 secure, 4 packOcclusion, 5 metallicRoughness, 6 specularGlossiness,
7 unlit, 8 triangleWindingOrderSanitization.

The result is `u8 status | u32 payloadLen | payload`, where payload is the
GLB on success or a UTF-8 error message on failure.
