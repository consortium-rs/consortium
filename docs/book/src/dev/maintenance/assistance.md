# Maintenance assistance

Use the [maintenance notes](index.md) for documentation policy and
[Architecture](../architecture.md) for dependency changes.

## Keeping the book current

Record delivered changes, verification and remaining limits in the
[track changelog](../changelog/index.md) and link the entry from the dated
timeline. Keep existing IDs so historical decisions can be traced. Update the [roadmap](../roadmap/index.md) when work changes status.
Keep plans active while any item remains open, blocked or awaiting verification.

Keep assistance pages focused on editing and checking code. Link to the
design notes for protocol details. Keep assistance files out of the book navigation. Register published chapters in
`docs/book/src/SUMMARY.md` and run `mdbook build docs/book`. Preserve dated
engineering logs and superseded notes as history.

## Host tools

Run `just test maintenance host` natively for release, publishing and Rust
update script tests. Keep the Rust suites in `scripts/update_rust.py` aligned
with the host recipes in the justfile.

Use `just --show lint` and `just --show fix` to identify relevant tools before
running broad formatters. Taplo uses two spaces and 100 columns. Check
`typos.toml` and `.ls-lint.yml` for spelling and naming conventions.

Use Vite+ through `vp`. After pulling dependency changes run `vp install`.
Check `vp check`, `vp test` and applicable `vp run <script>` tasks for frontend
changes. Diagnose runtime or package manager issues with `vp env doctor`.
Local CLI documentation lives under `node_modules/vite-plus/docs`.

## Linux Builds on macOS (Apple `container`)

The `*-a64` / `*-a32` recipes refuse to run on a non-Linux host, and the Linux-only
crates (`consortium-runtime-app`, `cogcore-sys`, `consortium-hmi-webkit`) cannot be
compiled on macOS at all. On Apple Silicon, Apple `container` boots a _native_
arm64 Linux VM, so `aarch64-unknown-linux-gnu` is a **native** build there and the
melt-pot manifests' `[profile] sysroot = "/"` resolves to the image root — no Yocto
SDK and no cross linker are involved for the 64-bit A-core.

`Dockerfile.linux` defines two stages, driven by the `just linux-*` recipes:

- `base` (`just linux-image`) — Rust toolchains, `uv`, Vite+, `dtc`,
  `arm-none-eabi-objcopy`, and `just`. Enough for the `*-a64` / `*-a32`
  recipes and repository tooling. The Rust toolchain is the channel pinned in
  `rust-toolchain.toml` (staged into the build context by the recipe), so the
  `--rm` containers never re-download it; rebuild the image after a toolchain bump.
- `full` (`just linux-image-full`) — adds WPE WebKit/Cog from the
  consortium-rs/wpe-kiosk-stack-prebuilt `.deb` and an OP-TEE 4.10.0 TA dev kit.
  Enough for a full `csti build` of melt-pot. The `.deb` (~45 MB) is fetched on
  demand by `just setup-wpe-deb` into the gitignored `assets/`; it is not part of
  `just setup`, since most hosts never build this image. Point
  `CONSORTIUM_WPE_DEB` at an existing copy to skip the download.

```bash
just linux-setup                        # start services + builder with a routable DNS
just linux-image-full                   # build the full image
just linux-full just check-ipc-a64      # run a repo recipe inside the full container
just linux-full 'cargo build -p consortium-hmi-webkit'
```

Things that are easy to get wrong here:

- **DNS.** `--dns` is not cosmetic. On a host whose VPN hands out fake-ip DNS (the
  198.18.0.0/15 pool), the VM inherits an address it cannot route and every network
  call _hangs silently_ rather than failing. The recipes pass `--dns` for this;
  override with `CONSORTIUM_LINUX_DNS`.
- **Do not set a global `CARGO_TARGET_DIR`.** The melt-pot example crates are
  excluded from the workspace so they build into per-crate `target/` dirs, and the
  build pipeline looks for their ELFs at exactly those paths. The recipes instead
  mount a named volume over `/workspace/target`, which also keeps Linux artifacts
  out of the macOS `./target` tree — sharing one target dir between host and
  container makes every switch a full rebuild.
- **Ubuntu 24.04, not Debian bookworm.** The prebuilt WPE stack needs GLIBC_2.38
  and libicu74.
- **The HMI frontend still builds on the host.** `website/` uses pnpm `catalog:`
  deps and `vp`, and `node_modules/` lives in the mounted repo, so a Linux install
  would clobber the macOS one. Build the frontend on the host, then set
  `CONSORTIUM_HMI_BUILD_CMD=/bin/true` so the container consumes the existing dist.
  `CONSORTIUM_HMI_FETCH_CMD=/bin/true` does the same for `csti fetch`'s install step.
- **The kernel tree is mounted at `/root/linux`.** `linux-run`/`linux-shell` mount
  host `~/Developer/linux` (override with `CONSORTIUM_LINUX_KERNEL`), shallow-cloning
  torvalds/linux there first if it is missing, so `csti build` inside the container
  takes `--linux /root/linux`. Build endpoints with `csti build`, not a raw
  `cargo build` in the endpoint crate: only the pipeline regenerates
  `consortium.gen.rs`/`memory.x`, injects the build env, and post-processes firmware.
- Running the pipeline rewrites the committed `src/consortium.gen.rs`. Its debug-ELF
  `include_bytes!` paths are relative to `CSTI_MCU_PATH`, so they no longer differ
  between host and container, but review other regenerated output before committing.

## Publishing

See the [release runbook](https://github.com/consortium-rs/consortium/blob/main/docs/PUBLISHING.md). The constraints worth knowing before
touching a manifest:

- The CLI publishes as **`csti`**, not `consortium-cli` — that name, and the bare
  `consortium` name, are taken on crates.io by unrelated projects. Its sources stay
  in `crates/consortium-cli/`, so cargo invocations use `-p csti`.
- Every intra-workspace **dependency and build-dependency carries both `path` and
  `version`**, which is what lets cargo rewrite them to registry requirements.
  **Dev-dependencies are deliberately path-only**: cargo strips those from the
  published manifest, which keeps test-only edges (such as `consortium-cfg` →
  `consortium-runtime-app`) out of the publish graph. Do not add versions to them.
- `consortium-hmi-pocket` depends on the crates.io PocketJS crates
  (`pocketjs-core`, `pocket-runtime`, `pocket-guest-rquickjs`, `pocket-raster`) at the
  version of the npm `@pocketjs/framework` pinned in `examples/pocket-hmi/package.json`;
  bump both together, since the guest rejects a bundle of another binding
  generation. It declares its own `rust-version = "1.93"` because
  those crates require it. `melt-pot-shared` is `publish = false` as an example crate.
- MSRV is `rust-version = "1.87"` in `[workspace.package]`, enforced by clippy's
  `incompatible_msrv` on every `just lint`. Raise it rather than `#[allow]`-ing.
- `cogcore-sys` and `consortium-data` redistribute vendor material and carry
  compound SPDX expressions instead of inheriting `Apache-2.0`.

Run `just publish-dry` for full workspace verification. On macOS this recipe
invokes `just linux-full` automatically. The partial `just publish-dry-host`
recipe excludes Linux-only crates and cannot establish release readiness.
Keep release scripts and manifest edits on the host.
