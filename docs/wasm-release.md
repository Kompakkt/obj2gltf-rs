# Releasing the WASM converter

The converter ships as a raw `wasm32-unknown-unknown` module with a small
hand-written loader. There is no wasm-bindgen and no WASI: the module has no
imports and only needs its own linear memory.

## One-time setup

Create a GitHub repository for this crate. The repository must be public if
consumers download release assets without authentication (the Kompressor image
build does). If it must stay private, the consumer needs a token with
`contents: read`.

## Cut a release

1. Update `version` in `Cargo.toml` if the ABI or behavior changed.
2. Tag and push:

   ```bash
   git tag v0.1.0
   git push origin v0.1.0
   ```

   `.github/workflows/wasm-release.yml` runs fmt, clippy, and tests, builds the
   release module, checks that it has no imports, and publishes
   `obj2gltf_rs.wasm` plus `obj2gltf_rs.wasm.sha256` on the GitHub release.
   The workflow can also be started manually with a tag.
3. Build the same artifact locally with `scripts/build-wasm.sh`. The output is
   `dist/obj2gltf_rs.wasm` and `dist/obj2gltf_rs.wasm.sha256`.

The toolchain is pinned in `rust-toolchain.toml` so local and CI builds use the
same rustc. The checksum still depends on the rustc version; always take the
checksum from the release you consume.

## Consume in Kompressor

Pin the release tag and checksum in the image build:

```dockerfile
ARG O2G_VERSION=v0.1.0
ARG O2G_SHA256=<sha256 from obj2gltf_rs.wasm.sha256>

RUN mkdir -p /app/wasm \
 && curl -fsSL -o /app/wasm/obj2gltf_rs.wasm \
      "https://github.com/<owner>/obj2gltf-rs/releases/download/${O2G_VERSION}/obj2gltf_rs.wasm" \
 && echo "${O2G_SHA256}  /app/wasm/obj2gltf_rs.wasm" | sha256sum -c -
```

Keep `tests/wasm/loader.ts` (or the copy inside Kompressor) in lockstep with
the module. `o2g_abi_version()` returns the ABI version the loader checks at
startup, so a mismatched pair fails fast instead of producing a corrupt GLB.

## ABI

Exports: `o2g_abi_version`, `o2g_alloc`, `o2g_free`, `o2g_convert`,
`o2g_result_len`, `o2g_result_free`, plus `memory`. The input is the O2GB
bundle (`O2GB`, format version 1) documented in `tests/wasm/README.md`. The
result is `status: u8 | payload length: u32 LE | payload`, where status 0 is a
GLB and status 1 is an error message.
