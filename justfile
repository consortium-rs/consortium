m8_target := "thumbv8m.main-none-eabihf"
m7_target := "thumbv7em-none-eabihf"
m6_target := "thumbv6m-none-eabi"
a64_target := "aarch64-unknown-linux-gnu"
a32_target := "armv7-unknown-linux-gnueabihf"
rv32imc_target := "riscv32imc-unknown-none-elf"
rv32imac_target := "riscv32imac-unknown-none-elf"
rv32imafcp_target := "riscv32imafc-unknown-none-elf"
lint_crates := "consortium-builder consortium-cfg csti consortium-dbg-memory consortium-dbg-rpmsg consortium-hal-imx9 consortium-hal-stm32mp2 consortium-core consortium-ipc-rpmsg consortium-ipc-can consortium-ipc-memory consortium-ipc-uart consortium-hal consortium-pmi-scmi consortium-runtime-mcu melt-pot-shared consortium-macros consortium-macros-impl"
rust_tools := "taplo-cli typos-cli cargo-deny cargo-expand cargo-insta cargo-shear"
ls_lint_version := "2.3.1"

# List available recipes
default:
    @just --list

# ── Core Commands (from CLAUDE.md) ───────────────────────────────────────────

# Install local development tools
setup: setup-uv setup-vp setup-rust-tools setup-rust-targets setup-ls-lint setup-chiptool

# Install uv
setup-uv:
    @if command -v uv >/dev/null 2>&1; then \
        echo "uv is already installed"; \
    else \
        curl -LsSf https://astral.sh/uv/install.sh | sh; \
    fi

# Install Vite+
setup-vp:
    @if command -v vp >/dev/null 2>&1; then \
        echo "vp is already installed"; \
    else \
        curl -fsSL https://vite.plus | bash; \
    fi

# Install Cargo-hosted development tools
setup-rust-tools: setup-cargo-binstall
    cargo binstall -y {{ rust_tools }}

# Install Rust targets used by cross-build, check, and test recipes
setup-rust-targets:
    rustup target add {{ a64_target }}
    rustup target add {{ a32_target }}
    rustup target add {{ m8_target }}
    rustup target add {{ m7_target }}
    rustup target add {{ rv32imc_target }}
    rustup target add {{ rv32imac_target }}
    rustup target add {{ rv32imafcp_target }}

# Install cargo-binstall, used for fast binary installs of Rust tooling
setup-cargo-binstall:
    @if command -v cargo-binstall >/dev/null 2>&1; then \
        echo "cargo-binstall is already installed"; \
    else \
        cargo install cargo-binstall; \
    fi

# Prime ls-lint through vp dlx
setup-ls-lint:
    vp dlx --yes @ls-lint/ls-lint@{{ ls_lint_version }} --version

# Pinned chiptool revision: it stamps itself into every generated PAC module, so
# `just pac-verify` only passes with this exact build. Keep in step with
# `CHIPTOOL_REV` in scripts/pac/gen_blocks.py.
chiptool_rev := "bcf538a2e7b8584ae874ee9ab72efb1576fc6152"

# Install chiptool, used to validate/regenerate the peripheral access crates
setup-chiptool:
    @if cargo install --list | grep -Eq "^chiptool .*#$(echo {{ chiptool_rev }} | cut -c1-8)"; then \
        echo "chiptool {{ chiptool_rev }} is already installed"; \
    else \
        cargo install --git https://github.com/embassy-rs/chiptool --rev {{ chiptool_rev }} --locked --force; \
    fi

# Build all crates
build:
    cargo build

# Host tests by architecture area. Use expansion tee or expansion hmi for a subset.
test area="" scope="":
    @case {{ quote(area + ":" + scope) }} in \
        ":") cargo test ;; \
        kernel:|kernel:host) just test-kernel-host ;; \
        toolchain:|toolchain:host) just test-toolchain-host ;; \
        toolchain:cfg) just test-toolchain-cfg-host ;; \
        toolchain:build) just test-toolchain-build-host ;; \
        support:|support:host) just test-support-host ;; \
        communication:|communication:host) just test-communication-host ;; \
        expansion:|expansion:host) just test-expansion-host ;; \
        expansion:tee) just test-expansion-tee-host ;; \
        expansion:hmi) just test-expansion-hmi-host ;; \
        composition:|composition:host) just test-composition-host ;; \
        maintenance:|maintenance:host) just test-maintenance-host ;; \
        ipc:a64|ipc:a32|ipc:m8|ipc:m7|tee:a64|tee:a32|hmi:a64|hmi:a32) just {{ quote("test-" + area + "-" + scope) }} ;; \
        *) echo "Use just test <area> host (kernel, toolchain, support, communication, expansion, composition, maintenance), toolchain cfg|build, expansion tee|hmi, ipc a64|a32|m8|m7, or tee|hmi a64|a32." >&2; exit 1 ;; \
    esac

# Run tests for a specific crate (e.g. `just test-crate ipc`)
test-crate crate:
    @crate={{ quote(crate) }}; case "$crate" in consortium-*) ;; *) crate="consortium-$crate";; esac; cargo test -p "$crate"

# Run a single test by name (e.g. `just test-fn ipc my_test`)
test-fn crate test_name:
    @crate={{ quote(crate) }}; test_name={{ quote(test_name) }}; case "$crate" in consortium-*) ;; *) crate="consortium-$crate";; esac; cargo test -p "$crate" "$test_name"

# Lint with Clippy
clippy:
    cargo clippy

# Run all host-side linters
lint: fmt-check cargo-lint taplo-check typos ls-lint oxlint ruff-lint

# Run Rust lint checks that avoid HMI and OP-TEE CA/TA link dependencies
cargo-lint:
    @for crate in {{ lint_crates }}; do \
        cargo clippy -p "$crate" --all-targets -- -D warnings || exit 1; \
    done
    cargo clippy -p consortium-runtime-app --no-default-features --features mimx9x,stm32mp25x --all-targets -- -D warnings
    cargo clippy -p consortium-core --features std,gpio,mimx95 --all-targets -- -D warnings
    cargo clippy -p consortium-core --features std,mimx952 --all-targets -- -D warnings
    cargo clippy -p consortium-core --features std,stm32mp25x --all-targets -- -D warnings
    cargo clippy -p consortium-tee --no-default-features --features ta --all-targets -- -D warnings
    cargo clippy -p consortium-macros --all-features --all-targets -- -D warnings
    cargo clippy -p consortium-pmi-cmse --features mimx93 --all-targets -- -D warnings

# Lint JavaScript and TypeScript through Vite+
oxlint:
    vp lint

# Lint Python scripts
ruff-lint:
    uvx ruff check .

# Auto-fix lint and format issues
fix: cargo-fix oxfix ruff-fix fmt

# Apply Clippy autofixes, mirroring cargo-lint
cargo-fix:
    @for crate in {{ lint_crates }}; do \
        cargo clippy --fix --allow-dirty --allow-staged -p "$crate" --all-targets || exit 1; \
    done
    cargo clippy --fix --allow-dirty --allow-staged -p consortium-runtime-app --no-default-features --features mimx9x,stm32mp25x --all-targets
    cargo clippy --fix --allow-dirty --allow-staged -p consortium-tee --no-default-features --features ta --all-targets

# Apply JavaScript and TypeScript autofixes through Vite+
oxfix:
    vp lint --fix

# Apply Python autofixes
ruff-fix:
    uvx ruff check --fix .

# Format code
fmt:
    just rustfmt
    vp fmt
    uvx ruff format
    taplo format

# Check code formatting
fmt-check:
    just rustfmt --check
    vp fmt --check
    uvx ruff format --check
    taplo format --check

# Format only Consortium workspace crates. Running `cargo fmt` from the virtual
# workspace also discovers local path dependencies, including vendor submodules.
rustfmt *args:
    @for manifest in crates/*/Cargo.toml examples/shared/Cargo.toml examples/shared/rpmsg/common/Cargo.toml; do \
        cargo fmt --manifest-path "$manifest" {{ args }} || exit 1; \
    done

# Format TOML files
taplo-fmt:
    taplo format

# Check TOML validity
taplo-check:
    taplo lint

# Check spelling
typos:
    typos

# Check file and directory names
ls-lint:
    vp dlx --yes @ls-lint/ls-lint@{{ ls_lint_version }}

# ── Host (dev / CI) ──────────────────────────────────────────────────────────

# Check all crates on the host
check:
    cargo check --workspace --features consortium-core/std

# ── Release (crates.io) ──────────────────────────────────────────────────────

# Crates that cannot build on macOS; excluded from the macOS-only dry run
nonlinux_excludes := "--exclude consortium-hmi-webkit --exclude consortium-runtime-app"

# Report which crate names are already claimed on crates.io
publish-names:
    @for d in crates/*/; do \
        n=$(basename "$d"); \
        curl -sf "https://crates.io/api/v1/crates/$n" >/dev/null \
            && echo "TAKEN: $n"; \
    done; \
    echo "(the CLI publishes as 'csti', not 'consortium-cli' — see docs/PUBLISHING.md)"

# Authoritative publish dry run; route Rust verification through Linux on macOS
publish-dry:
    @if [ "$(uname)" = "Darwin" ]; then \
        just linux-full 'cargo publish --workspace --dry-run --allow-dirty'; \
    else \
        cargo publish --workspace --dry-run --allow-dirty; \
    fi

# Partial dry run for macOS: skips the crates that cannot compile there
publish-dry-host:
    cargo publish --workspace --dry-run {{ nonlinux_excludes }}

# Publish every publishable crate with registry-aware rate limiting
publish:
    uv run --project scripts --locked python scripts/publish.py

# ── Toolchain ────────────────────────────────────────────────────────────────

# Bump rust-toolchain.toml to the latest stable, triage regressions, and write an
# AI style-review prompt (e.g. `just update-rust --dry-run`, `--to 1.100.0`)
update-rust *args:
    uv run --project scripts --locked python scripts/update_rust.py {{ args }}

# ── A-core (aarch64 / Linux) ─────────────────────────────────────────────────

check-ipc-a64:
    @[ "$(uname)" = "Linux" ] || { echo "Error: A-core targets require Linux"; exit 1; }
    cargo check -p consortium-core --target {{ a64_target }} -F std
    cargo check -p consortium-ipc-memory --target {{ a64_target }} -F std
    cargo check -p consortium-runtime-app --target {{ a64_target }}
    cargo check -p consortium-ipc-memory --target {{ a64_target }} -F stm32mp25x
    cargo check -p consortium-ipc-memory --target {{ a64_target }} -F mimx95

build-ipc-a64:
    @[ "$(uname)" = "Linux" ] || { echo "Error: A-core targets require Linux"; exit 1; }
    cargo build -p consortium-core --release --target {{ a64_target }} -F std
    cargo build -p consortium-ipc-memory --release --target {{ a64_target }} -F std
    cargo build -p consortium-runtime-app --release --target {{ a64_target }}
    cargo build -p consortium-ipc-memory --release --target {{ a64_target }} -F stm32mp25x
    cargo build -p consortium-ipc-memory --release --target {{ a64_target }} -F mimx95

# Run/compile A-core IPC tests for aarch64 Linux.
test-ipc-a64:
    @[ "$(uname)" = "Linux" ] || { echo "Error: A-core tests require Linux"; exit 1; }
    cargo test -p consortium-core --target {{ a64_target }} -F std
    cargo test -p consortium-ipc-memory --target {{ a64_target }} -F std
    cargo test -p consortium-ipc-memory --target {{ a64_target }} -F stm32mp25x
    cargo test -p consortium-ipc-memory --target {{ a64_target }} -F mimx95

# ── A-core (armv7 / Linux) ──────────────────────────────────────────────────

check-ipc-a32:
    @[ "$(uname)" = "Linux" ] || { echo "Error: A-core targets require Linux"; exit 1; }
    cargo check -p consortium-core --target {{ a32_target }} -F std
    cargo check -p consortium-ipc-memory --target {{ a32_target }} -F std
    cargo check -p consortium-runtime-app --target {{ a32_target }}
    cargo check -p consortium-ipc-memory --target {{ a32_target }} -F stm32mp25x
    cargo check -p consortium-ipc-memory --target {{ a32_target }} -F mimx95

build-ipc-a32:
    @[ "$(uname)" = "Linux" ] || { echo "Error: A-core targets require Linux"; exit 1; }
    cargo build -p consortium-core --release --target {{ a32_target }} -F std
    cargo build -p consortium-ipc-memory --release --target {{ a32_target }} -F std
    cargo build -p consortium-runtime-app --release --target {{ a32_target }}
    cargo build -p consortium-ipc-memory --release --target {{ a32_target }} -F stm32mp25x
    cargo build -p consortium-ipc-memory --release --target {{ a32_target }} -F mimx95

# Run/compile A-core IPC tests for armv7 Linux.
test-ipc-a32:
    @[ "$(uname)" = "Linux" ] || { echo "Error: A-core tests require Linux"; exit 1; }
    cargo test -p consortium-core --target {{ a32_target }} -F std
    cargo test -p consortium-ipc-memory --target {{ a32_target }} -F std
    cargo test -p consortium-ipc-memory --target {{ a32_target }} -F stm32mp25x
    cargo test -p consortium-ipc-memory --target {{ a32_target }} -F mimx95

# ── HMI (Cog/WPE / Linux) ──────────────────────────────────────────────────

# Run host-side HMI tests, including both adapters and the Cog wrapper layers.
test-expansion-hmi-host:
    cargo test -p consortium-hmi
    cargo check -p consortium-hmi --no-default-features
    cargo test -p consortium-hmi-pocket
    cargo test -p consortium-hmi-webkit

# Run/compile HMI tests for aarch64 Linux.
test-hmi-a64:
    @[ "$(uname)" = "Linux" ] || { echo "Error: A-core HMI tests require Linux"; exit 1; }
    cargo test -p consortium-hmi --target {{ a64_target }}
    cargo test -p consortium-hmi-webkit --target {{ a64_target }}
    cargo test -p consortium-hmi-pocket --target {{ a64_target }}

# Run/compile HMI tests for armv7 Linux.
test-hmi-a32:
    @[ "$(uname)" = "Linux" ] || { echo "Error: A-core HMI tests require Linux"; exit 1; }
    cargo test -p consortium-hmi --target {{ a32_target }}
    cargo test -p consortium-hmi-webkit --target {{ a32_target }}
    cargo test -p consortium-hmi-pocket --target {{ a32_target }}

# ── TEE (Trusted Execution Environment / Linux) ──────────────────────────────

# Check TEE crates
check-tee:
    @[ "$(uname)" = "Linux" ] || { echo "Error: TEE crates require Linux"; exit 1; }
    cargo check -p consortium-tee
    cargo check -p consortium-tee --no-default-features --features ta
    cargo check -p consortium-macros --features tee

# Check TEE crates with panic=abort (for TA binaries)
check-tee-test:
    @[ "$(uname)" = "Linux" ] || { echo "Error: TEE test crate requires Linux"; exit 1; }
    RUSTFLAGS="-C panic=abort" cargo check -p consortium-tee-test

# Build TEE crates
build-tee:
    @[ "$(uname)" = "Linux" ] || { echo "Error: TEE crates require Linux"; exit 1; }
    cargo build -p consortium-tee --release
    cargo build -p consortium-macros --features tee --release

# Build TEE test crate with panic=abort
build-tee-test:
    @[ "$(uname)" = "Linux" ] || { echo "Error: TEE test crate requires Linux"; exit 1; }
    RUSTFLAGS="-C panic=abort" cargo build -p consortium-tee-test --release

# Run host TEE tests that do not require OP-TEE runtime libraries.
test-expansion-tee-host:
    # Host tests link std and can hide a TA dependency enabling a second panic handler.
    cargo check -p consortium-tee --no-default-features --features ta --target aarch64-unknown-none
    # `ta` is host-agnostic (no optee-teec/Linux deps) and is required for the
    # tee_command trybuild fixtures to exercise the TA codegen path.
    cargo test -p consortium-tee --no-default-features --features ta
    cargo test -p consortium-macros-impl --test tee

# Run TEE tests for Linux A-core targets.
test-tee-a64:
    @[ "$(uname)" = "Linux" ] || { echo "Error: A-core TEE tests require Linux"; exit 1; }
    cargo test -p consortium-tee --no-default-features --target {{ a64_target }}
    cargo test -p consortium-macros-impl --test tee

test-tee-a32:
    @[ "$(uname)" = "Linux" ] || { echo "Error: A-core TEE tests require Linux"; exit 1; }
    cargo test -p consortium-tee --no-default-features --target {{ a32_target }}
    cargo test -p consortium-macros-impl --test tee

# ── M-core (thumbv8 / bare-metal) ───────────────────────────────────────────

# thumbv8m serves two families: the STM32MP2 CM33 and the i.MX 93 CM33. The MU
# doorbell must name `mimx93` explicitly — the i.MX default is `mimx95`, whose
# CM7 is a thumbv7 part, so a defaulted build here compiles the wrong chip map
# for this target. The wired transports carry no chip code; the chip HALs'
# CAN and UART halves that feed them are checked with the HALs.
check-ipc-m8:
    cargo check -p consortium-core --target {{ m8_target }}
    cargo check -p consortium-ipc-memory --target {{ m8_target }} --no-default-features
    cargo check -p consortium-core --target {{ m8_target }} --features mimx93
    cargo check -p consortium-ipc-can --target {{ m8_target }} --no-default-features
    cargo check -p consortium-ipc-uart --target {{ m8_target }} --no-default-features
    cargo check -p consortium-hal-stm32mp2 --target {{ m8_target }} --no-default-features --features stm32mp25x
    cargo check -p consortium-hal-imx9 --target {{ m8_target }} --no-default-features --features mimx93
    cargo check -p consortium-runtime-mcu --target {{ m8_target }}
    cargo check -p consortium-runtime-mcu --target {{ m8_target }} --no-default-features --features ipc-shm,mimx93
    cargo check -p consortium-runtime-mcu --target {{ m8_target }} --no-default-features --features ipc-uart
    cargo check -p consortium-runtime-mcu --target {{ m8_target }} --no-default-features --features ipc-can
    cargo check -p consortium-core --target {{ m8_target }} --features stm32mp25x

build-ipc-m8:
    cargo build -p consortium-core --release --target {{ m8_target }}
    cargo build -p consortium-ipc-memory --release --target {{ m8_target }} --no-default-features
    cargo build -p consortium-core --release --target {{ m8_target }} --features mimx93
    cargo build -p consortium-ipc-can --release --target {{ m8_target }} --no-default-features
    cargo build -p consortium-ipc-uart --release --target {{ m8_target }} --no-default-features
    cargo build -p consortium-hal-stm32mp2 --release --target {{ m8_target }} --no-default-features --features stm32mp25x
    cargo build -p consortium-hal-imx9 --release --target {{ m8_target }} --no-default-features --features mimx93
    cargo build -p consortium-runtime-mcu --release --target {{ m8_target }}
    cargo build -p consortium-core --release --target {{ m8_target }} --features stm32mp25x

# Compile M-core IPC crates for thumbv8. Unit tests are not runnable on the host.
test-ipc-m8: check-ipc-m8

# ── M-core (thumbv7 / bare-metal) ───────────────────────────────────────────

check-ipc-m7:
    cargo check -p consortium-core --target {{ m7_target }}
    cargo check -p consortium-ipc-memory --target {{ m7_target }} --no-default-features
    cargo check -p consortium-ipc-can --target {{ m7_target }} --no-default-features
    cargo check -p consortium-ipc-uart --target {{ m7_target }} --no-default-features
    cargo check -p consortium-hal-imx9 --target {{ m7_target }} --no-default-features --features mimx95
    cargo check -p consortium-runtime-mcu --target {{ m7_target }}
    cargo check -p consortium-runtime-mcu --target {{ m7_target }} --no-default-features --features ipc-uart
    cargo check -p consortium-runtime-mcu --target {{ m7_target }} --no-default-features --features ipc-can
    cargo check -p consortium-core --target {{ m7_target }} --features stm32mp25x
    cargo check -p consortium-core --target {{ m7_target }} --features mimx95
    # i.MX 952: the MU doorbell and runtime, plus every HAL driver (including the
    # CAN and UART halves the wired transports take).
    cargo check -p consortium-core --target {{ m7_target }} --features mimx952
    cargo check -p consortium-runtime-mcu --target {{ m7_target }} --no-default-features --features ipc-shm,mimx952
    cargo check -p consortium-hal-imx9 --target {{ m7_target }} --no-default-features --features mimx952,rt
    # i.MX 937: the PAC alone. The HAL has no `mimx937` feature yet (SUP-C3.2.2).
    cargo check -p consortium-pac-imx9 --target {{ m7_target }} --no-default-features --features mimx937

build-ipc-m7:
    cargo build -p consortium-core --release --target {{ m7_target }}
    cargo build -p consortium-ipc-memory --release --target {{ m7_target }} --no-default-features
    cargo build -p consortium-ipc-can --release --target {{ m7_target }} --no-default-features
    cargo build -p consortium-ipc-uart --release --target {{ m7_target }} --no-default-features
    cargo build -p consortium-hal-imx9 --release --target {{ m7_target }} --no-default-features --features mimx95
    cargo build -p consortium-runtime-mcu --release --target {{ m7_target }}
    cargo build -p consortium-core --release --target {{ m7_target }} --features stm32mp25x
    cargo build -p consortium-core --release --target {{ m7_target }} --features mimx95
    cargo build -p consortium-core --release --target {{ m7_target }} --features mimx952

# Compile M-core IPC crates for thumbv7. Unit tests are not runnable on the host.
test-ipc-m7: check-ipc-m7

# ── Host tests by architecture area ─────────────────────────────────────────

# Shared contracts, codecs, bells and IPC derives.
test-kernel-host:
    cargo test -p consortium-core --features std --test ipc_safe_trybuild --test schema
    cargo test -p consortium-core --features std,stm32mp25x --lib
    cargo test -p consortium-core --features std,mimx95 --lib
    cargo test -p consortium-core --features std,mimx93 --lib
    cargo test -p consortium-core --features std,mimx952 --lib
    cargo test -p consortium-core --features mimx95 --lib
    cargo test -p consortium-core --features std,gpio --lib
    cargo test -p consortium-core --features postcard,prost,rkyv,alloc --test codec_public_api
    cargo test -p consortium-core --features rkyv --lib --test codec_public_api
    cargo test -p consortium-hal
    cargo test -p consortium-macros-impl --test ipc

# Manifest, generation, build pipeline and CLI integration.
test-toolchain-host: test-toolchain-cfg-host test-toolchain-build-host

# Manifest, chip data and code generation, which compiles the generated modules.
test-toolchain-cfg-host:
    cargo test -p consortium-data
    cargo test -p consortium-cfg

# Build pipeline and CLI.
test-toolchain-build-host:
    cargo test -p consortium-builder
    cargo test -p csti

# Generate all family examples and HIL suites without a BSP or hardware.
generate-examples:
    cargo build --locked -p csti
    for family in imx93 imx95 stm32mp25; do \
        for manifest in examples/$family/*/Consortium.toml examples/$family/hil/*/Consortium.toml; do \
            target/debug/csti generate --manifest "$manifest" || exit 1; \
        done; \
    done

# Run chip features separately, followed by SCMI and the CMSE fixture.
test-support-host:
    cargo test -p consortium-hal-imx9 --no-default-features --features mimx93
    cargo test -p consortium-hal-imx9 --no-default-features --features mimx95
    cargo test -p consortium-hal-imx9 --no-default-features --features mimx952
    cargo test -p consortium-hal-stm32mp2 --no-default-features --features stm32mp21x
    cargo test -p consortium-hal-stm32mp2 --no-default-features --features stm32mp23x
    cargo test -p consortium-hal-stm32mp2 --no-default-features --features stm32mp25x
    cargo test -p consortium-pmi-scmi
    cargo test -p consortium-pmi-scmi --features std
    cargo test -p consortium-pmi-cmse --features mimx93

# Transport backends, debug ring and host decoder.
test-communication-host:
    cargo test -p consortium-ipc-rpmsg
    cargo test -p consortium-ipc-rpmsg --features unix --lib --test remote
    cargo test -p consortium-ipc-memory
    cargo test -p consortium-ipc-memory --no-default-features --test async_atomic_waker_test
    cargo test -p consortium-ipc-can
    cargo test -p consortium-ipc-can --no-default-features
    cargo test -p consortium-ipc-uart
    cargo test -p consortium-ipc-uart --no-default-features --test loopback_embedded
    cargo test -p consortium-ipc-uart --features unix --test pty_e2e
    cargo test -p consortium-dbg-memory
    cargo test -p consortium-dbg-rpmsg

# The full expansion suite needs the Linux Cog/WPE stack.
test-expansion-host: test-expansion-tee-host test-expansion-hmi-host

# Runtime entry macros, Linux and firmware runtimes, and shared example messages.
test-composition-host:
    cargo test -p consortium-macros-impl --test runtime
    cargo test -p consortium-runtime-app
    cargo test -p consortium-runtime-mcu
    cargo check -p consortium-runtime-mcu --no-default-features --features dbg
    cargo check -p consortium-runtime-mcu --no-default-features --features dbg-rpmsg
    cargo test -p consortium-runtime-mcu --features dbg,dbg-rpmsg
    cargo test -p consortium-runtime-app --features dbg-rpmsg
    cargo check -p consortium-runtime-app --no-default-features --features dbg-rpmsg
    cargo check -p consortium-runtime-app --no-default-features --features decode
    cargo check --manifest-path examples/utils/defmt-host/Cargo.toml
    cargo test -p melt-pot-shared

# Run release, publishing and toolchain maintenance tests on the native host.
test-maintenance-host:
    uv run --project scripts --locked python -m unittest discover -s scripts/tests -v

# Type-check the PMI crates for the controller cores.
check-pmi-m:
    cargo check -p consortium-pmi-scmi --target {{ m8_target }}
    cargo check -p consortium-pmi-scmi --target {{ m7_target }}
    cargo check -p consortium-pmi-scmi --target {{ m7_target }} --features defmt
    cargo check -p consortium-pmi-cmse --target {{ m8_target }} --features mimx93

# ── RISC-V (rv32imc) ────────────────────────────────────────────────────────

check-rv32imc:
    cargo check -p consortium-core --target {{ rv32imc_target }}

build-rv32imc:
    cargo build -p consortium-core --release --target {{ rv32imc_target }}

# ── RISC-V (rv32imac) ───────────────────────────────────────────────────────

check-rv32imac:
    cargo check -p consortium-core --target {{ rv32imac_target }}

build-rv32imac:
    cargo build -p consortium-core --release --target {{ rv32imac_target }}

# ── RISC-V (rv32imafcp) ─────────────────────────────────────────────────────

check-rv32imafcp:
    cargo check -p consortium-core --target {{ rv32imafcp_target }}

build-rv32imafcp:
    cargo build -p consortium-core --release --target {{ rv32imafcp_target }}

# ── Combined ─────────────────────────────────────────────────────────────────

check-ipc-m: check-ipc-m8 check-ipc-m7

build-ipc-m: build-ipc-m8 build-ipc-m7

check-ipc-a: check-ipc-a64 check-ipc-a32

build-ipc-a: build-ipc-a64 build-ipc-a32

check-rv: check-rv32imc check-rv32imac check-rv32imafcp

build-rv: build-rv32imc build-rv32imac build-rv32imafcp

check-ipc-arm: check-ipc-a check-ipc-m

build-ipc-arm: build-ipc-a build-ipc-m

# ── Linux container (Apple `container` on macOS) ─────────────────────────────
# The `*-a64` / `*-a32` recipes above refuse to run on a non-Linux host. On
# Apple Silicon, Apple `container` boots a *native* arm64 Linux VM, so those
# targets build natively there and `[profile] sysroot = "/"` resolves to the
# image root — no Yocto SDK required. See `Dockerfile.linux`.
#
# `--dns` is not optional on a host whose VPN hands out fake-ip DNS (the
# 198.18.0.0/15 pool): the VM inherits the mapped address, cannot route it, and
# every network call hangs silently instead of failing.

# Named volumes keep Linux artifacts out of the macOS ./target tree; sharing one
# target dir between the two makes every host/container switch a full rebuild.
linux_image     := "consortium-linux"
linux_dns       := env_var_or_default("CONSORTIUM_LINUX_DNS", "1.1.1.1")
linux_cpus      := env_var_or_default("CONSORTIUM_LINUX_CPUS", "6")
linux_memory    := env_var_or_default("CONSORTIUM_LINUX_MEMORY", "8192M")
linux_wpe_ver   := "2.52.4"
linux_wpe_file  := "wpe-kiosk-stack_" + linux_wpe_ver + "_arm64.deb"
linux_wpe_url   := "https://github.com/consortium-rs/wpe-kiosk-stack-prebuilt/releases/download/v" + linux_wpe_ver + "/" + linux_wpe_file
# Defaults into the gitignored `assets/`, which `linux-image-full` fills on
# demand. Point CONSORTIUM_WPE_DEB at an existing copy to skip the download.
linux_wpe_deb   := env_var_or_default("CONSORTIUM_WPE_DEB", justfile_directory() + "/assets/" + linux_wpe_file)
linux_ctx       := justfile_directory() + "/target/container-context"
# Kernel checkout handed to `csti build --linux` inside the container, mounted
# at /root/linux. Cloned (shallow) on first use when the host has none.
linux_kernel     := env_var_or_default("CONSORTIUM_LINUX_KERNEL", home_directory() + "/Developer/linux")
linux_kernel_url := env_var_or_default("CONSORTIUM_LINUX_KERNEL_URL", "https://github.com/torvalds/linux.git")

# Start the Apple `container` services and builder with a routable resolver
linux-setup:
    container system start
    @container builder status >/dev/null 2>&1 \
      && echo "builder already running (restart with 'container builder stop' if DNS changed)" \
      || container builder start --dns {{ linux_dns }} --cpus 4 --memory 4096M
    @container volume create consortium-target >/dev/null 2>&1 || true
    @container volume create consortium-cargo >/dev/null 2>&1 || true

# Build the base Linux image (Rust toolchains + uv + Vite+ + dtc)
linux-image: linux-setup
    @mkdir -p {{ linux_ctx }}
    cp {{ justfile_directory() }}/rust-toolchain.toml {{ linux_ctx }}/rust-toolchain.toml
    container build --target base -t {{ linux_image }}:base \
      -f {{ justfile_directory() }}/Dockerfile.linux {{ linux_ctx }}

# ~45 MB, so this is on-demand rather than part of `just setup`: only the
# `linux-image-full` path needs it, and most hosts never build that image.
#
# Fetch the prebuilt WPE WebKit/Cog .deb into the gitignored `assets/`
setup-wpe-deb:
    @if [ -f "{{ linux_wpe_deb }}" ]; then \
        echo "WPE .deb already present: {{ linux_wpe_deb }}"; \
    else \
        echo "Downloading {{ linux_wpe_file }} to {{ linux_wpe_deb }}"; \
        mkdir -p "$(dirname "{{ linux_wpe_deb }}")"; \
        curl -fL --progress-bar -o "{{ linux_wpe_deb }}.part" "{{ linux_wpe_url }}" \
            && mv "{{ linux_wpe_deb }}.part" "{{ linux_wpe_deb }}" \
            || { rm -f "{{ linux_wpe_deb }}.part"; \
                 echo "Download failed; fetch {{ linux_wpe_url }} by hand or set CONSORTIUM_WPE_DEB."; \
                 exit 1; }; \
    fi

# Build the full Linux image (+ WPE WebKit/Cog and the OP-TEE TA dev kit)
linux-image-full: linux-setup setup-wpe-deb
    @mkdir -p {{ linux_ctx }}
    cp {{ justfile_directory() }}/rust-toolchain.toml {{ linux_ctx }}/rust-toolchain.toml
    cp "{{ linux_wpe_deb }}" {{ linux_ctx }}/$(basename "{{ linux_wpe_deb }}")
    container build --target full -t {{ linux_image }}:full \
      --build-arg WPE_DEB=$(basename "{{ linux_wpe_deb }}") \
      -f {{ justfile_directory() }}/Dockerfile.linux {{ linux_ctx }}

# Run a command in the base Linux image, e.g. `just linux just check-ipc-a64`
linux +cmd: (linux-run "base" cmd)

# Run a command in the full Linux image (WPE + OP-TEE on PATH/env)
linux-full +cmd: (linux-run "full" cmd)

# Shared runner for the `linux` / `linux-full` recipes
#
# The target volume shadows the repo's own ./target inside the container rather
# than setting CARGO_TARGET_DIR: the melt-pot example crates are excluded from
# the workspace so they build into per-crate `target/` dirs, and the build
# pipeline looks for their ELFs at those exact paths. A global CARGO_TARGET_DIR
# redirects them and the pipeline fails to find its own output.
[private]
linux-run tag +cmd: linux-kernel
    container run --rm --dns {{ linux_dns }} \
      --cpus {{ linux_cpus }} --memory {{ linux_memory }} \
      -v {{ justfile_directory() }}:/workspace \
      -v consortium-target:/workspace/target \
      -v consortium-cargo:/cargo-registry \
      -v {{ linux_kernel }}:/root/linux \
      -e CARGO_HOME=/cargo-registry \
      -w /workspace {{ linux_image }}:{{ tag }} \
      bash -lc '{{ cmd }}'

# Drop into an interactive shell in the full Linux image
linux-shell: linux-kernel
    container run --rm -it --dns {{ linux_dns }} \
      --cpus {{ linux_cpus }} --memory {{ linux_memory }} \
      -v {{ justfile_directory() }}:/workspace \
      -v consortium-target:/workspace/target \
      -v consortium-cargo:/cargo-registry \
      -v {{ linux_kernel }}:/root/linux \
      -e CARGO_HOME=/cargo-registry \
      -w /workspace {{ linux_image }}:full bash

# Ensure the kernel checkout mounted at /root/linux exists (shallow clone if not)
[private]
linux-kernel:
    @[ -d "{{ linux_kernel }}" ] || git clone --depth 1 "{{ linux_kernel_url }}" "{{ linux_kernel }}"

# Remove the cached Linux build volumes
linux-clean:
    -container volume delete consortium-target
    -container volume delete consortium-cargo
    -rm -rf {{ linux_ctx }}

# ── Utilities ────────────────────────────────────────────────────────────────

# Add headers to first-party source files and test runners (requires addlicense)
license:
    python3 scripts/license.py

# Preview the files eligible for license headers without modifying them
license-list:
    @python3 scripts/license.py --list

# ── PAC generation (consortium-pac-*) ────────────────────────────────────────
# Tooling for the peripheral access crates. Vendor headers live in `submodules/`,
# local patches in `scripts/pac/patches/`, generated IR under
# `crates/consortium-data/database/` (`chip/`, `peri/`). Requires
# chiptool (see `just setup-chiptool`).

# Vendor sources the PAC pipeline reads: CMSIS/MCUX headers for registers and
# interrupts, and ST's CubeMX pin database (BSD-3-Clause) for pin muxing.
pac_submodules := "submodules/imx-sm submodules/mcux-devices-imx submodules/STM32CubeMP2 submodules/STM32_open_pin_data"

# Initialize the PAC vendor submodules and apply local patches
pac-init:
    git submodule update --init {{ pac_submodules }}
    just pac-patch

# Initialize source submodules used directly by workspace crates
init:
    git submodule update --init submodules/embassy

# Compatibility alias for the previous recipe name
ref-init: init

# Apply all patches to all PAC submodules
pac-patch:
    #!/usr/bin/env bash
    set -e
    PATCHES_DIR="$(pwd)/scripts/pac/patches"

    for submodule_patches_dir in "$PATCHES_DIR"/*/; do
        submodule=$(basename "$submodule_patches_dir")
        target="submodules/$submodule"

        # `ir/` and `generated/` patch pipeline outputs, not a submodule.
        case "$submodule" in ir|generated) continue ;; esac
        if [ ! -d "$target" ]; then
            echo "Skipping $submodule (not cloned yet)"
            continue
        fi

        patches=("$submodule_patches_dir"*.diff)
        if [ ! -e "${patches[0]}" ]; then
            echo "No patches for $submodule"
            continue
        fi

        echo "🔧 Patching $submodule..."
        for patch in "${patches[@]}"; do
            if git -C "$target" apply --check --reverse --ignore-whitespace "$patch"; then
                echo "$(basename "$patch") already applied"
                continue
            fi
            git -C "$target" apply --check --ignore-whitespace "$patch"
            git -C "$target" apply --ignore-whitespace "$patch"
        done
        echo "$submodule patched"
    done

# Apply patches for a specific PAC submodule
pac-patch-one submodule:
    #!/usr/bin/env bash
    set -e
    patches=(scripts/pac/patches/{{submodule}}/*.diff)
    if [ ! -e "${patches[0]}" ]; then
        echo "No patches found for {{submodule}}"
        exit 0
    fi
    for patch in "${patches[@]}"; do
        if git -C submodules/{{submodule}} apply --check --reverse --ignore-whitespace "$patch"; then
            echo "$(basename "$patch") already applied"
            continue
        fi
        git -C submodules/{{submodule}} apply --check --ignore-whitespace "$patch"
        git -C submodules/{{submodule}} apply --ignore-whitespace "$patch"
    done

# Reset all PAC submodules to upstream HEAD and re-apply patches
pac-reset:
    #!/usr/bin/env bash
    set -e
    echo "Resetting all PAC submodules to upstream HEAD..."
    git submodule foreach --recursive 'git am --abort 2>/dev/null || true'
    git submodule foreach --recursive 'git rebase --abort 2>/dev/null || true'
    git submodule update --init --force {{ pac_submodules }}
    just pac-patch

# Reset a specific PAC submodule and re-apply its patches
pac-reset-one submodule:
    git -C submodules/{{submodule}} reset --hard
    git -C submodules/{{submodule}} clean -fd
    just pac-patch-one {{submodule}}

# Fetch a patch from a GitHub PR and save it under scripts/pac/patches
pac-fetch-patch submodule owner repo pr:
    mkdir -p scripts/pac/patches/{{submodule}}
    curl -L https://github.com/{{owner}}/{{repo}}/pull/{{pr}}.diff \
        -o scripts/pac/patches/{{submodule}}/pr{{pr}}.diff
    echo "Saved to scripts/pac/patches/{{submodule}}/pr{{pr}}.diff"

# Check that all PAC patches apply cleanly (dry run)
pac-check:
    #!/usr/bin/env bash
    set -e
    PATCHES_DIR="$(pwd)/scripts/pac/patches"

    for submodule_patches_dir in "$PATCHES_DIR"/*/; do
        submodule=$(basename "$submodule_patches_dir")
        target="submodules/$submodule"
        case "$submodule" in ir|generated) continue ;; esac
        [ ! -d "$target" ] && continue

        patches=("$submodule_patches_dir"*.diff)
        [ ! -e "${patches[0]}" ] && continue

        echo "🔍 Checking $submodule..."
        git -C "$target" apply --check --ignore-whitespace "${patches[@]}" \
            && echo "$submodule OK" \
            || echo "$submodule FAILED"
    done

# Show PAC submodule status
pac-status:
    git submodule status {{ pac_submodules }}

# Stage vendor CMSIS headers into ./data for the parsers
pac-prepare:
    bash scripts/pac/prepare.sh

# Parse STM32MP CMSIS headers into chiptool IR
pac-parse-stm32:
    uv run --with pyyaml python scripts/pac/parse_stm32.py

# Parse NXP MCUX CMSIS headers into chiptool IR
pac-parse-nxp:
    uv run --with pyyaml python scripts/pac/parse_nxp.py --all

# Parse pin-mux and DMA-request data into database/signal (needs the chip dumps)
pac-parse-signals:
    uv run --with pyyaml python scripts/pac/parse_signals_stm32.py --all
    uv run --with pyyaml python scripts/pac/parse_signals_nxp.py --all

# Generate svd2rust-style interrupt tables from the chip databases
pac-gen-interrupts:
    uv run --with pyyaml python scripts/pac/gen_interrupts.py

# Generate the chip HALs' peripheral singletons from the chip databases
pac-gen-peripherals:
    uv run --with pyyaml python scripts/pac/gen_peripherals.py

# Generate the PAC register-block modules from the IR with the pinned chiptool
pac-gen-blocks:
    uv run --with pyyaml python scripts/pac/gen_blocks.py

# Undo the PAC vendor patches, leaving the submodules at their pinned commits
pac-unpatch:
    #!/usr/bin/env bash
    set -e
    for submodule_patches_dir in scripts/pac/patches/*/; do
        submodule=$(basename "$submodule_patches_dir")
        case "$submodule" in ir|generated) continue ;; esac
        [ -d "submodules/$submodule" ] && git -C "submodules/$submodule" checkout -- .
    done

# Every file the PAC pipeline owns; `pac-regen` rewrites exactly these.
pac_outputs := "crates/consortium-data/database/chip crates/consortium-data/database/peri crates/consortium-data/database/signal crates/consortium-data/database/platform crates/consortium-data/database/soc crates/consortium-pac-stm32mp2/src/interrupts crates/consortium-pac-stm32mp2/src/peripherals crates/consortium-pac-imx9/src/interrupts crates/consortium-pac-imx9/src/peripherals crates/consortium-hal-stm32mp2/src/peripherals crates/consortium-hal-imx9/src/peripherals"

# Stages, in order: vendor-header patches (scripts/pac/patches/<submodule>/),
# header staging, IR parsing, IR corrections (scripts/pac/patches/ir/),
# interrupt-line and clock-gate annotation of the chip dumps, the chip-wide
# peripheral list, the
# pin-mux/DMA signal databases (matched against that list), interrupt
# tables, HAL singletons, chiptool blocks, then corrections to the generated Rust
# (scripts/pac/patches/generated/). Each patch carries a header saying why.
#
# Regenerate every PAC output from the pinned vendor headers
pac-regen:
    #!/usr/bin/env bash
    set -euo pipefail
    shopt -s nullglob
    just pac-patch
    bash scripts/pac/prepare.sh
    just pac-unpatch
    # The IR is rewritten from scratch so a peripheral dropped upstream does not
    # linger as a stale file.
    rm -rf crates/consortium-data/database/peri crates/consortium-data/database/chip \
        crates/consortium-data/database/signal crates/consortium-data/database/platform \
        crates/consortium-data/database/soc
    py="uv run --with pyyaml python"
    $py scripts/pac/parse_stm32.py > /dev/null
    $py scripts/pac/parse_nxp.py --all > /dev/null
    for patch in scripts/pac/patches/ir/*.diff; do
        git apply --whitespace=nowarn "$patch"
    done
    # Per-peripheral interrupt lines and clock gates, on the corrected dumps.
    $py scripts/pac/annotate_chips.py
    # The chip-wide peripheral list, merged from the per-core dumps.
    $py scripts/pac/gen_soc.py > /dev/null
    $py scripts/pac/parse_signals_stm32.py --all > /dev/null
    $py scripts/pac/parse_signals_nxp.py --all > /dev/null
    $py scripts/pac/gen_interrupts.py
    $py scripts/pac/gen_peripherals.py
    # i.MX 937/95/952 System Manager resource names, joined to the corrected dumps.
    $py scripts/pac/parse_sm_nxp.py > /dev/null
    $py scripts/pac/gen_blocks.py > /dev/null
    rustfmt --edition 2024 crates/consortium-pac-*/src/interrupts/*.rs \
        crates/consortium-hal-*/src/peripherals/*.rs
    for patch in scripts/pac/patches/generated/*.diff; do
        git apply --whitespace=nowarn "$patch"
    done
    # Committed IR follows the repository formatter, as `just fmt-check` requires.
    vp fmt crates/consortium-data/database > /dev/null
    echo "PAC outputs regenerated"

# Fail if the committed PAC outputs differ from a fresh `pac-regen`
pac-verify: pac-regen
    #!/usr/bin/env bash
    set -euo pipefail
    untracked=$(git ls-files --others --exclude-standard -- {{ pac_outputs }})
    if [ -n "$untracked" ]; then
        echo "pac-regen produced files that are not committed:"; echo "$untracked"; exit 1
    fi
    git diff --exit-code --stat -- {{ pac_outputs }}
    echo "PAC outputs are reproducible"

# Parse all CMSIS headers (STM32 + NXP)
pac-parse-all: pac-parse-stm32 pac-parse-nxp
    @echo "✓ All parsers completed"

# Run PAC validation (set CONSORTIUM_TEST_IMX_ATF to cross-check the NXP TF-A tree)
pac-test:
    uv run --with pyyaml python scripts/pac/test_output.py

# Cross-check the STM32 signal databases against a local STM32CubeMX install
# (local only; set CUBEMX_DB if CubeMX is not in /Applications)
pac-check-cubemx:
    uv run --with pyyaml python scripts/pac/check_cubemx.py

# Validate PAC output with chiptool
pac-validate:
    uv run --with pyyaml python scripts/pac/validate_with_chiptool.py

# Show PAC validation summary
pac-summary:
    bash scripts/pac/test_summary.sh

# Full PAC pipeline: parse, test, and validate
pac-ci: pac-parse-all pac-test pac-validate
    @echo ""
    @echo "=========================================="
    @echo "PAC Pipeline Complete"
    @echo "=========================================="
    bash scripts/pac/test_summary.sh

# Download and verify the pinned TLA+ tools (requires Java 21)
setup-tla:
    @formal/tlc --setup

# Check CIPC slots, handshake and restarts
formal-memory: setup-tla
    @bash formal/check.sh memory

# Check doorbell waits, acknowledgement and the unsplit deadlock
formal-wait: setup-tla
    @bash formal/check.sh wait

# Run both TLC suites and their seeded counterexamples
formal-tla: formal-memory formal-wait

# Install the pinned herdtools7 in a dedicated opam switch
setup-herd:
    @bash formal/herd.sh --setup

# Check AArch64 memory ordering and unfenced controls
formal-herd:
    @bash formal/herd.sh

# Explore wait interleavings and verify the seeded faults
formal-loom:
    @if [ "$(uname -s)" = Darwin ]; then just linux-full 'python3 formal/loom.py'; else python3 formal/loom.py; fi

# Install the pinned Kani verifier and matching Rust toolchain
setup-kani:
    @bash formal/kani.sh --setup

# Prove bounded framing and slot safety with Kani
formal-kani:
    @bash formal/kani.sh

# Validate links between TLA+ actions and production Rust
formal-drift:
    @python3 formal/drift.py
    @python3 -m unittest formal.test_drift

# Explore the production CIPC handshake and replay the erased echo
formal-stateright:
    @if [ "$(uname -s)" = Darwin ]; then just linux-full 'bash formal/stateright.sh'; else bash formal/stateright.sh; fi

# Run all formal checks
formal: formal-drift formal-tla formal-herd formal-loom formal-kani formal-stateright
