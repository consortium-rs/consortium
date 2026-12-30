# Publishing to crates.io

This is the release runbook for the `consortium` workspace. It records what is
published, what is deliberately not, and the constraints that are easy to trip over.

## What ships

26 of the 28 workspace packages publish. The two shared example packages,
`melt-pot-shared` and `rpmsg-common`, set `publish = false`.

[`cogcore-sys`](https://github.com/consortium-rs/cogcore-sys) has an independent
release cycle. The WebKit adapter consumes it from crates.io. For a bindings
update, verify the published version first, then update the adapter requirement
and workspace lockfile and run `just test expansion hmi` on Linux. Consortium
release bumps and publishing order exclude the bindings.

## Name mapping

Two of the natural names were already taken on crates.io by unrelated projects:

- `consortium` — taken. There is no umbrella facade crate, so nothing to rename;
  do not add one expecting to claim the bare name.
- `consortium-cli` — taken. The CLI publishes as **`csti`**, matching the binary
  it has always installed. Its source still lives in `crates/consortium-cli/`,
  so `cargo` invocations use `-p csti` against a directory of the older name.

Check the registry before claiming a new package name.

## PocketJS

`consortium-hmi-pocket` depends on `pocketjs-core`, `pocket-runtime`,
`pocket-guest-rquickjs`, and `pocket-raster` from crates.io. Their version is the
`@pocketjs/framework` release that `examples/pocket-hmi/package.json` pins, so
the Rust host and the bun-built bundle share one binding generation; the guest
rejects a bundle whose `ui.__hostAbi` differs. When you move to a newer PocketJS
release, bump the npm pins and `bun.lock` files in `examples/pocket-hmi` and
`examples/imx95/hil/hmi/hmi` and the four crate versions together, then rebuild
every bundle. The check does not separate all releases: 0.17 and 0.18 share a
binding generation but number texture formats differently, so a mismatched
bundle loads and draws garbled images.

The crate declares `rust-version = "1.93"` instead of inheriting the workspace
MSRV, because the PocketJS crates require 1.93.

## Ordering

`scripts/publish.py` discovers publishable workspace crates with Cargo metadata,
orders them by their non-dev workspace dependencies, and checks crates.io before
each run. It reports each package as `new`, `update`, or `skip`; it refuses to
publish when a workspace version is older than the newest registry version.

```bash
just publish-dry    # verify
python3 scripts/publish.py --dry-run  # inspect the registry-aware plan
just publish        # publish with a crates.io token in place
```

**Both run on Linux only, by design** — see below. Each refuses to run on another
host rather than silently covering less than it appears to.

The publisher maintains separate allowances for new crate names (burst of 5,
then one every 10 minutes) and new versions (burst of 30, then one per minute).
New crates go first, preceded only by the updates they depend on, and the crate
that unblocks the most others leads. While one kind waits for its allowance, the
other continues. The same applies when crates.io refuses a publish: the script
holds that kind back for the time crates.io gives and switches to the other. It
sleeps only when no crate of either kind can go, so the final publish never causes
a pointless trailing sleep. If a dependency was just published,
its dependent checks registry visibility immediately before its own publish.

The complete release flow is:

```bash
uv run --project scripts --locked python scripts/release.py patch
# Use major/minor, or omit the component for the SemVer default.

# Inspect the proposed version and release notes from an intentionally dirty tree.
uv run --project scripts --locked python scripts/release.py --dry-run --allow-dirty
```

It runs on the host and, by default, requires a clean checkout. On macOS it
delegates only Rust compilation, Clippy, and Cargo publish verification to
`just linux-full`; Git/GitHub, Python, uv, Vite+, manifests, lockfiles, and
non-Rust linters remain on the host. After updating versions and regenerating
lockfiles, it formats their final state before running the lint bundle. It then
commits and tags, creates the categorized GitHub release, dispatches the
five-platform `csti` binary workflow, and finally runs the rate-aware publisher.

Pass `--allow-dirty` when existing changes, such as patched headers, are
intentional. A real release runs `git add --all`, so every superproject change
is included in `release: v<version>`. Uncommitted changes inside a Git submodule
are not captured by the superproject commit; commit the submodule change or
carry it through the repository's patch workflow.

The workflow uploads cargo-binstall-compatible archives named
`csti-<target>-v<version>.tgz` on Unix and
`csti-<target>-v<version>.zip` on Windows. The `csti` Cargo manifest declares
the matching package URL, archive format, and root-level binary path.

Intra-workspace dependencies carry both `path` and `version = "0.1.0"`, which is
what makes this work — cargo rewrites `path` to a registry requirement on upload.
**Dev-dependencies are deliberately left path-only.** Cargo strips a path-only
dev-dependency from the published manifest entirely, which keeps test-only edges
(such as `consortium-cfg` → `consortium-runtime-app`) out of the publish graph.
If you add a `version` to a dev-dependency, you pull it back into the ordering
and risk a cycle.

## Rust verification on macOS

Verify `consortium-hmi-webkit` and `consortium-runtime-app` on Linux so the
native WebKit integration runs with its WPE dependencies. The release and publish scripts still run on
the host, but delegate Rust verification for these crates to the Linux
container. The actual crates.io upload runs on the host with `--no-verify`, so
it uses the host's Cargo credentials.

On an Apple Silicon Mac, build the full image once. The recipes and scripts route
Rust work into it automatically:

```bash
just linux-image-full # once; fetches the WPE .deb
just publish-dry      # Linux verification, orchestrated from the host
just publish          # host script; Linux verify, then host upload
```

`just publish-dry-host` still exists for a quick partial check while iterating on
manifests, but it is not a release gate:

```bash
just publish-dry-host   # macOS; excludes consortium-hmi-webkit and consortium-runtime-app
```

If a container run dies with `VZErrorDomain Code=2 "The storage device attachment
is invalid."`, an orphaned container is still holding the `consortium-target`
volume. `container list --all`, then `container stop <id>`, then retry.

See the AGENTS.md section on Linux builds on macOS for the DNS and target-volume
constraints.

## MSRV

`rust-version = "1.87"` in `[workspace.package]`. The edition-2024 floor is 1.85,
but `consortium-cfg` uses `u64::is_multiple_of`, stable since 1.87.

This is enforced by clippy's `incompatible_msrv` lint on every `just lint`, not by
a separate CI job — so a call to a newer API fails the lint bundle rather than
silently breaking downstream users. Raise `rust-version` when that lint fires;
do not add an `#[allow]`.

## Third-party content and licenses

`consortium-data` carries `Apache-2.0 AND BSD-3-Clause` for ST and NXP
pin and DMA data in `database/signal/`. See its `NOTICE`.

Linux device-tree sources are not packaged. `csti build --linux` reads the selected
board sources and includes directly from the user's kernel checkout.

Unreviewed: `consortium-pac-imx9`, `consortium-pac-stm32mp2`, and the
`database/peri/*.yaml` chiptool metadata are generated from vendor CMSIS headers
and SVDs. This follows normal practice for the embedded Rust PAC ecosystem, but
the generated register and bitfield names are vendor-derived and the crates claim
plain `Apache-2.0`. Worth a licensing decision before a 1.0.

Every crate directory carries its own copy of the Apache-2.0 `LICENSE`, so the
text travels with the `.crate` tarball as Apache-2.0 §4(a) asks — the SPDX
`license` field alone would satisfy crates.io but ship no license text. Cargo
picks the file up automatically for crates with no `include` key. **A new crate needs `cp LICENSE crates/<name>/LICENSE`**, and an `include`
list needs the entry.

## Known gaps

- **`docs.rs` will fail** for the Linux-only crates unless their `[package.metadata.docs.rs]`
  pins a Linux target and, for `cogcore-sys`, the system Cog/WPE packages are
  unavailable there regardless.
- **`docs.rs` shows one chip** for the HAL and PAC crates, whose chip features are
  mutually exclusive. Their `[package.metadata.docs.rs]` builds the default chip for
  its Cortex-M target with `defmt` and `rt`. Keep it matched to `default`.
