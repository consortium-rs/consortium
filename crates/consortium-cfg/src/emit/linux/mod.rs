// Copyright 2026-2027 Ethan Wu
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.
//
// SPDX-License-Identifier: Apache-2.0

//! Flattening and emission of Linux board device trees.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::config::{Board, board::Preset};
use crate::dts::utils::edit;
use crate::dts::{
    Cell, Codegen, Deletion, File, MemReserve, Node, NodeOverlay, PropValue, Property, Reference,
    ToDts, TopLevelItem, parse_dts, resolve::ResolvedTree, source::LineMap,
};

use crate::{
    CfgError, Frozen,
    analysis::{LinuxLayout, UioBacking, memory_layout::RemoteprocMemoryLayout},
};

mod address;
pub(crate) mod ownership;
mod placement;
mod provenance;
pub mod uio;
use uio::{RegLayout, reserved_memory_container};

pub const PROVENANCE_NAME: &str = "consortium-origins.json";
pub const FRAGMENT_NAME: &str = "consortium.dtsi";

/// The Consortium delta and the complete Linux board source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedDts {
    pub source_name: String,
    pub source: String,
    pub fragment: String,
    pub provenance: String,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct BaseTree {
    linux: PathBuf,
    board: BaseDts,
    preset: Option<Preset>,
    mem_reserves: Vec<MemReserve>,
    resolved: ResolvedTree,
    pub sources: LineMap,
    text: String,
    source: PathBuf,
    include_dirs: Vec<PathBuf>,
}

impl BaseTree {
    pub(crate) fn load(linux: &Path, chip: &str, board: Option<&Board>) -> Result<Self, CfgError> {
        let preset = board.and_then(Board::preset);
        let (base, source, include_dirs) = match board {
            Some(Board::Custom { dts, include_dirs }) => {
                let entry = dts
                    .file_name()
                    .and_then(|name| name.to_str())
                    .ok_or_else(|| CfgError::Manifest("invalid board DTS filename".into()))?;
                let (vendor, _) = kernel_family(chip)?;
                (
                    BaseDts {
                        vendor,
                        entry: entry.into(),
                    },
                    dts.clone(),
                    include_dirs.clone(),
                )
            }
            _ => {
                let base = resolve_kernel_base(linux, chip, board)?;
                let source = vendor_dir(linux, base.vendor).join(&base.entry);
                (base, source, Vec::new())
            }
        };
        let text = preprocess_input(linux, base.vendor, &source, &include_dirs, None)?;
        let sources = LineMap::new(&text);
        let file = parse_dts(&text).map_err(|error| {
            let file = sources.location(error.span().start).map_or_else(
                || base.entry.clone(),
                |loc| format!("{}:{}", loc.file, loc.line),
            );
            CfgError::DtsParse {
                file,
                detail: error.to_string(),
            }
        })?;
        if file.plugin || !file.includes.is_empty() {
            return Err(CfgError::Manifest(format!(
                "{} did not preprocess into a complete board DTS",
                base.entry
            )));
        }
        let resolved = ResolvedTree::complete(&file).map_err(|target| CfgError::DtsParse {
            file: base.entry.clone(),
            detail: format!("unresolved board overlay target {target:?}"),
        })?;
        Ok(Self {
            linux: linux.to_owned(),
            board: base,
            preset,
            mem_reserves: file.mem_reserves,
            resolved,
            sources,
            text,
            source,
            include_dirs,
        })
    }

    pub(crate) fn definition_location(&self, label: Option<&str>) -> (PathBuf, usize) {
        let location = label.and_then(|label| {
            self.text.match_indices(label).find_map(|(offset, _)| {
                let before = &self.text[..offset];
                let after = &self.text[offset + label.len()..];
                if before.ends_with(|ch: char| ch.is_ascii_alphanumeric() || ch == '_' || ch == '&')
                    || !after.trim_start().starts_with(':')
                {
                    return None;
                }
                self.sources.location(offset)
            })
        });
        location.map_or_else(
            || (self.source.clone(), 1),
            |loc| (PathBuf::from(&loc.file), loc.line),
        )
    }

    pub fn resolved(&self) -> &ResolvedTree {
        &self.resolved
    }
}

fn vendor_dir(linux: &Path, vendor: &str) -> PathBuf {
    linux.join("arch/arm64/boot/dts").join(vendor)
}

/// Preprocesses a board source with the kernel DTS include paths.
pub fn preprocess(linux: &Path, vendor: &str, source: &Path) -> Result<String, CfgError> {
    preprocess_input(linux, vendor, source, &[], None)
}

fn preprocess_input(
    linux: &Path,
    vendor: &str,
    source: &Path,
    include_dirs: &[PathBuf],
    edits: Option<(&str, bool)>,
) -> Result<String, CfgError> {
    use std::io::Write;
    use std::process::Stdio;

    let program = std::env::var_os("CONSORTIUM_DTS_CPP").unwrap_or_else(|| "gcc".into());
    let mut cpp = Command::new(&program);
    for dir in include_dirs {
        cpp.arg("-I").arg(dir);
    }
    cpp.args(["-E", "-nostdinc", "-I"])
        .arg(linux.join("scripts/dtc/include-prefixes"))
        .arg("-I")
        .arg(linux.join("include"))
        .arg("-I")
        .arg(vendor_dir(linux, vendor))
        .args(["-undef", "-D__DTS__", "-x", "assembler-with-cpp"]);
    let out = if let Some((fragment, keys)) = edits {
        // Import the BSP's clock definitions without including its nodes a second time.
        cpp.arg("-imacros").arg(source);
        if keys {
            cpp.args(["-include", "dt-bindings/input/input.h"]);
        }
        cpp.arg("-")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        std::thread::scope(|scope| -> std::io::Result<_> {
            let mut child = cpp.spawn()?;
            let mut stdin = child.stdin.take().expect("piped cpp stdin");
            let writer = scope.spawn(move || stdin.write_all(fragment.as_bytes()));
            let output = child.wait_with_output()?;
            let written = writer.join().expect("cpp writer");
            if output.status.success() {
                written?;
            }
            Ok(output)
        })
    } else {
        cpp.arg(source).output()
    }
    .map_err(|error| CfgError::DtsParse {
        file: source.display().to_string(),
        detail: format!(
            "could not run DTS preprocessor {}: {error}",
            program.to_string_lossy()
        ),
    })?;
    if !out.status.success() {
        return Err(CfgError::DtsParse {
            file: source.display().to_string(),
            detail: String::from_utf8_lossy(&out.stderr).into_owned(),
        });
    }
    String::from_utf8(out.stdout).map_err(|error| CfgError::DtsParse {
        file: source.display().to_string(),
        detail: error.to_string(),
    })
}

/// Emits a board delta and resolved source from a frozen configuration.
pub fn render(
    frozen: &Frozen,
    linux: &Path,
    target_cores: &[String],
    strict_remoteproc: bool,
) -> Result<Option<RenderedDts>, CfgError> {
    let layout = &frozen.analyses()?.linux;
    if layout.uio.devices.is_empty()
        && layout.memory.remoteproc.is_empty()
        && layout.rpmsg.is_empty()
        && layout.hse_override.is_none()
        && layout.ownership.is_empty()
    {
        return Ok(None);
    }
    if let Some(base) = &frozen.target().base
        && base.linux == linux
    {
        return render_base(base, layout, target_cores, strict_remoteproc, Some(frozen)).map(Some);
    }
    let manifest = frozen.manifest();
    let base = BaseTree::load(linux, &manifest.profile.chip, manifest.board.as_ref())?;
    render_base(&base, layout, target_cores, strict_remoteproc, Some(frozen)).map(Some)
}

pub fn render_linux_dts(
    chip: &str,
    devkit: Option<&str>,
    ir: &LinuxLayout,
    target_cores: &[String],
    linux: &Path,
    strict_remoteproc: bool,
) -> Result<Option<RenderedDts>, CfgError> {
    if ir.uio.devices.is_empty()
        && ir.memory.remoteproc.is_empty()
        && ir.rpmsg.is_empty()
        && ir.hse_override.is_none()
        && ir.ownership.is_empty()
    {
        return Ok(None);
    }
    let board = devkit.map(|name| Board::Devkit {
        devkit: name.into(),
    });
    let base = BaseTree::load(linux, chip, board.as_ref())?;
    render_base(&base, ir, target_cores, strict_remoteproc, None).map(Some)
}

fn render_base(
    base: &BaseTree,
    ir: &LinuxLayout,
    target_cores: &[String],
    strict: bool,
    frozen: Option<&Frozen>,
) -> Result<RenderedDts, CfgError> {
    let effective = [File::dtsi().item(base.resolved.root().clone())];
    let mut analysis = analyze_board(&effective, ir, target_cores, Some(base.resolved()));
    analyze_remoteproc_for(&effective, ir, &mut analysis, strict, base.preset)?;
    let mut edits = fragment_edits(&analysis, ir);
    placement::place(&mut edits, base.resolved.root(), ir)?;
    edits
        .items
        .extend(ir.ownership.edits(base.resolved(), &effective[0])?.items);
    let fragment = edits.to_dts();

    let keys = ir.ownership.has_keys();
    if keys
        || ir
            .uio
            .devices
            .iter()
            .any(|(_, device)| device.clock.is_some())
    {
        let expanded = preprocess_input(
            &base.linux,
            base.board.vendor,
            &base.source,
            &base.include_dirs,
            Some((&fragment, keys)),
        )?;
        edits = parse_dts(&expanded).map_err(|error| CfgError::DtsParse {
            file: FRAGMENT_NAME.into(),
            detail: error.to_string(),
        })?;
    }
    let mut tree = base.resolved.clone();
    for item in &edits.items {
        tree.apply(item).map_err(|target| {
            CfgError::Manifest(format!(
                "cannot apply Linux edit to missing target {target:?} in {}",
                base.board.entry
            ))
        })?;
    }
    let mut board = File::dtsi().item(tree.into_root());
    let provenance = provenance::report(base, &board, &edits, ir, frozen);
    board.mem_reserves.clone_from(&base.mem_reserves);
    let source = Codegen::new(Default::default())
        .with_hex_cells()
        .generate_file(&board);
    Ok(RenderedDts {
        source_name: source_file_name(&base.board),
        source,
        fragment,
        provenance,
        warnings: analysis.warnings,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct BaseDts {
    vendor: &'static str,
    entry: String,
}

fn resolve_kernel_base(
    linux: &Path,
    chip: &str,
    board: Option<&Board>,
) -> Result<BaseDts, CfgError> {
    let (vendor, generic) = kernel_family(chip)?;
    let entry = if let Some(board) = board {
        let preset = board.preset().ok_or_else(|| {
            CfgError::Manifest("unknown development kit. Use [board] dts for custom sources".into())
        })?;
        if consortium_data::database::load(chip)?.name != preset.family {
            return Err(CfgError::Manifest(format!(
                "{} does not support {chip}",
                preset.source
            )));
        }
        preset.source.to_owned()
    } else {
        generic
    };
    let source = vendor_dir(linux, vendor).join(&entry);
    if !source.is_file() {
        return Err(CfgError::Manifest(format!(
            "configured kernel tree has no DTS source {}",
            source.display()
        )));
    }
    Ok(BaseDts { vendor, entry })
}

fn kernel_family(chip: &str) -> Result<(&'static str, String), CfgError> {
    let normalized = chip.to_ascii_lowercase();
    let normalized = normalized
        .strip_prefix("imx")
        .map_or(normalized.clone(), |rest| format!("mimx{rest}"));
    let (vendor, generic) = if let Some(rest) = normalized.strip_prefix("mimx9") {
        // The family database names the die, so a separate die whose part numbers
        // extend another family's prefix (`mimx9529…` is i.MX 952, not i.MX 95)
        // gets its own SoC tree.
        let soc = match consortium_data::database::load(chip) {
            Ok(db) => db
                .name
                .to_ascii_lowercase()
                .trim_start_matches('m')
                .to_string(),
            Err(_) => {
                let line = rest.chars().next().ok_or_else(|| {
                    CfgError::Manifest(format!("cannot derive an i.MX DTS name from chip `{chip}`"))
                })?;
                format!("imx9{line}")
            }
        };
        ("freescale", format!("{soc}.dtsi"))
    } else if chip.to_ascii_lowercase().starts_with("stm32mp2") {
        let digits: String = normalized
            .chars()
            .skip("stm32mp".len())
            .take_while(char::is_ascii_digit)
            .collect();
        if digits.len() < 3 {
            return Err(CfgError::Manifest(format!(
                "cannot derive an STM32MP DTS name from chip `{chip}`"
            )));
        }
        ("st", format!("stm32mp{}.dtsi", &digits[..3]))
    } else {
        return Err(CfgError::Manifest(format!(
            "no Linux DTS directory mapping for chip `{chip}`"
        )));
    };
    Ok((vendor, generic))
}

/// The source `.dts` artifact name, derived from the base file stem.
fn source_file_name(base: &BaseDts) -> String {
    format!("{}-consortium.dts", stem(&base.entry))
}

/// The file stem (drops a trailing `.dts`/`.dtsi`).
fn stem(entry: &str) -> &str {
    entry
        .strip_suffix(".dtsi")
        .or_else(|| entry.strip_suffix(".dts"))
        .unwrap_or(entry)
}

/// `compatible` substrings that mark a node as a Cortex-M remoteproc core.
const RPROC_MARKERS: &[&str] = &["-cm33", "-cm7", "-cm4", "cortex-m"];

/// A remoteproc node that must be fixed up so the kernel remoteproc driver can
/// load it: its mailbox wiring is stripped and it is enabled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RprocFix {
    /// Mailbox provider when the BSP lacks complete wiring.
    pub mailbox: Option<String>,
    /// The override target: the node's label (e.g. `&cm33`) when it has one,
    /// else its absolute path (mainline's `imx95-19x19-evk.dts` declares
    /// `remoteproc-cm7` with no label, so it is `&{/remoteproc-cm7}`).
    pub target: Reference,
    /// Whether the node (or an override of it) carries `mboxes`.
    pub delete_mboxes: bool,
    /// Whether the node (or an override of it) carries `mbox-names`.
    pub delete_mbox_names: bool,
    /// Whether the BSP supplies an old firmware carveout list.
    pub delete_memory_region: bool,
    /// Drop optional positional names when replacing the BSP's region list.
    pub delete_memory_region_names: bool,
    /// Resolved existing or generated firmware reservations.
    pub memory_regions: Vec<Reference>,
}

/// A new reserved-memory node required by a remoteproc layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RprocCarveout {
    pub label: String,
    pub name: String,
    pub base: u64,
    pub length: u64,
}

/// The result of analyzing a base tree against the lowered UIO layout.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Analysis {
    /// Whether the BSP exposes the HSE oscillator as a Linux device-tree node.
    pub has_hse: bool,
    /// Nodes to disable: SRAM consumers displaced by a shared-memory window,
    /// and mailboxes replaced by a UIO node with a Linux-gated clock.
    pub conflicts: Vec<Reference>,
    /// BSP mailbox nodes that can serve as UIO devices in place.
    pub doorbells: Vec<(String, Reference)>,
    /// Remoteproc nodes to fix up.
    pub rprocs: Vec<RprocFix>,
    /// Firmware carveouts not already supplied by the BSP.
    pub carveouts: Vec<RprocCarveout>,
    /// Non-fatal issues found while analyzing the base tree (e.g. a remoteproc
    /// node skipped under `strict = false`).
    pub warnings: Vec<String>,
}

/// Analyzes the base device tree against the lowered UIO layout.
///
/// `target_cores` are the coprocessor core names the build targets (e.g.
/// `["cm33"]`); only remoteproc nodes matching one of them are fixed up, so a
/// chip's unused coprocessor is left untouched.
pub fn analyze(files: &[File], ir: &LinuxLayout, target_cores: &[String]) -> Analysis {
    analyze_board(files, ir, target_cores, None)
}

fn analyze_board(
    files: &[File],
    ir: &LinuxLayout,
    target_cores: &[String],
    tree: Option<&ResolvedTree>,
) -> Analysis {
    let mut conflicts = Vec::new();
    let mut doorbells = Vec::new();
    for file in files {
        for_each_node_path(file, &mut |path, node| {
            let Some((base, length)) = physical_reg(tree, path, node) else {
                return;
            };
            let target = || {
                node.labels
                    .first()
                    .map_or_else(|| Reference::path(path), Reference::label)
            };
            let is_mailbox = node.name == "mailbox"
                || node.get_property("#mbox-cells").is_some()
                || node.compatible_contains("ipcc")
                || node.compatible_contains("-mu");
            if is_mailbox
                && let Some((name, device)) = ir.uio.devices.iter().find(|(_, device)| {
                    device.backing == UioBacking::Registers
                        && matches!(device.mmap.as_slice(), [(address, _)] if u64::from(*address) == base)
                })
                && !doorbells.iter().any(|(matched, _)| matched == name)
            {
                // A node converted in place cannot enable a clock that Linux
                // gates. Disable it and emit the UIO node under its own bus.
                if device.clock.as_ref().is_some_and(|clock| clock.linux_gated) {
                    let target = target();
                    if !conflicts.contains(&target) {
                        conflicts.push(target);
                    }
                } else {
                    doorbells.push((name.clone(), target()));
                }
            }
            if node.compatible_contains("mmio-sram")
                && node.get_property("status").is_none_or(|property| {
                    matches!(&property.value, Some(PropValue::Strings(values)) if matches!(values.as_slice(), [value] if value == "okay" || value == "ok"))
                }) &&
                ir.uio.devices.iter().any(|(_, device)| device.backing == UioBacking::ReservedMemory
                    && device.mmap.iter().any(|&(window, size)| {
                        let (window, size) = (u64::from(window), u64::from(size));
                        base < window.saturating_add(size) && window < base.saturating_add(length)
                    }))
            {
                let target = target();
                if !conflicts.contains(&target) {
                    conflicts.push(target);
                }
            }
        });
    }

    let mut rprocs: Vec<RprocFix> = Vec::new();
    for file in files {
        edit::for_each_node(file, |node| {
            let Some(label) = node.labels.first().map(String::as_str) else {
                return;
            };
            let is_rproc = RPROC_MARKERS.iter().any(|m| node.compatible_contains(m));
            let targets_our_core = target_cores
                .iter()
                .any(|core| label.contains(core.as_str()) || node.name.contains(core.as_str()));
            let target = Reference::label(label.to_string());
            if is_rproc && targets_our_core && !rprocs.iter().any(|r| r.target == target) {
                rprocs.push(RprocFix {
                    mailbox: None,
                    target,
                    delete_mboxes: label_has_property(files, label, "mboxes"),
                    delete_mbox_names: label_has_property(files, label, "mbox-names"),
                    delete_memory_region: false,
                    delete_memory_region_names: false,
                    memory_regions: Vec::new(),
                });
            }
        });
    }

    Analysis {
        has_hse: files
            .iter()
            .any(|file| edit::find_by_label(file, "clk_hse").is_some()),
        conflicts,
        doorbells,
        rprocs,
        carveouts: Vec::new(),
        warnings: Vec::new(),
    }
}

pub(crate) fn validate_rpmsg(
    base: &BaseTree,
    links: &[crate::ir::RpmsgChannel],
) -> Result<(), CfgError> {
    if links.is_empty() {
        return Ok(());
    }
    let files = [File::dtsi().item(base.resolved.root().clone())];
    rpmsg_targets(&files, links, base.preset).map(drop)
}

fn rpmsg_targets(
    files: &[File],
    links: &[crate::ir::RpmsgChannel],
    preset: Option<Preset>,
) -> Result<Vec<(Reference, Option<String>)>, CfgError> {
    let mut targets = Vec::new();
    if links.is_empty() {
        return Ok(targets);
    }
    let ranges = existing_reserved_ranges(files);
    for link in links {
        let target = find_compatible_target(files, &link.compatible, preset).ok_or_else(|| {
            CfgError::Manifest(format!(
                "RPMsg requires remoteproc node {} for {}",
                link.compatible, link.core
            ))
        })?;
        if targets.iter().any(|(t, _)| t == &target) {
            continue;
        }
        let regions = target_memory_regions(files, &target).unwrap_or_default();
        for (kind, window) in ["vring0", "vring1", "buffer pool"]
            .into_iter()
            .zip(link.bus.windows)
        {
            if !ranges.iter().any(|r| {
                regions.contains(&r.reference)
                    && r.base == u64::from(window.base)
                    && r.length >= u64::from(window.length)
            }) {
                return Err(CfgError::Manifest(format!(
                    "RPMsg remoteproc {} needs a {kind} reservation at {:#x} of at least {:#x} bytes in memory-region",
                    link.core, window.base, window.length
                )));
            }
        }
        let missing = ["mboxes", "mbox-names"]
            .iter()
            .any(|key| !target_has_property(files, &target, key));
        let block = &link.bus.doorbell;
        if missing && !files.iter().any(|file| edit::label_exists(file, block)) {
            return Err(CfgError::Manifest(format!(
                "RPMsg requires a mailbox provider &{block}"
            )));
        }
        targets.push((target, missing.then(|| block.clone())));
    }
    Ok(targets)
}

#[cfg(test)]
fn analyze_remoteproc(
    files: &[File],
    ir: &LinuxLayout,
    analysis: &mut Analysis,
    strict: bool,
) -> Result<(), CfgError> {
    analyze_remoteproc_for(files, ir, analysis, strict, None)
}

fn analyze_remoteproc_for(
    files: &[File],
    ir: &LinuxLayout,
    analysis: &mut Analysis,
    strict: bool,
    preset: Option<Preset>,
) -> Result<(), CfgError> {
    if ir.memory.remoteproc.is_empty() && ir.rpmsg.is_empty() {
        return Ok(());
    }
    analysis.rprocs.clear();

    let tee_only = files.iter().any(|file| {
        let mut found = false;
        edit::for_each_node(file, |node| {
            found |= node.compatible().contains(&"st,stm32mp2-m33-tee");
        });
        found
            || edit::overlays(file)
                .any(|overlay| overlay.compatible().contains(&"st,stm32mp2-m33-tee"))
    });
    let existing = existing_reserved_ranges(files);

    let mut layouts: Vec<&RemoteprocMemoryLayout> = ir.memory.remoteproc.values().collect();
    layouts.sort_by_key(|layout| layout.core.to_string());
    for layout in layouts {
        let target = match find_compatible_target(files, &layout.compatible, preset) {
            Some(target) => target,
            None if layout.compatible == "st,stm32mp2-m33" && tee_only => {
                return Err(CfgError::Manifest(
                    "STM32MP remoteproc supports only the non-signed `st,stm32mp2-m33` ELF path; the selected DTS composes the TEE-only remoteproc".into(),
                ));
            }
            None if !strict => {
                analysis.warnings.push(format!(
                    "selected BSP source lacks the required remoteproc node compatible `{}` for core `{}`; skipping its DTS fixups (this firmware will not be loadable via this BSP)",
                    layout.compatible, layout.core
                ));
                continue;
            }
            None => {
                return Err(CfgError::Manifest(format!(
                    "selected BSP source lacks the required remoteproc node compatible `{}` for core `{}`",
                    layout.compatible, layout.core
                )));
            }
        };

        let desired = desired_reservations(layout);
        let mut refs = Vec::new();
        for (suffix, base, length) in desired {
            let end = base.checked_add(length).ok_or_else(|| {
                CfgError::Manifest(format!(
                    "remoteproc carveout for `{}` overflows",
                    layout.core
                ))
            })?;
            let mut covering = None;
            for range in &existing {
                let range_end = range.base + range.length;
                if range.base <= base && end <= range_end {
                    covering = Some(range.reference.clone());
                    break;
                }
                if base < range_end && range.base < end {
                    return Err(CfgError::Manifest(format!(
                        "remoteproc `{}` reservation {base:#x}..{end:#x} partially overlaps BSP reserved-memory {} ({:#x}..{:#x})",
                        layout.core, range.path, range.base, range_end
                    )));
                }
            }
            let reference = if let Some(reference) = covering {
                reference
            } else {
                let core = layout.core.to_string();
                let label = format!("consortium_{core}_{suffix}");
                analysis.carveouts.push(RprocCarveout {
                    label: label.clone(),
                    name: format!("{core}-firmware-{suffix}"),
                    base,
                    length,
                });
                Reference::label(label)
            };
            if !refs.contains(&reference) {
                refs.push(reference);
            }
        }

        // A BSP whose node already lists every window this layout needs (the
        // i.MX 95 EVK's `m7_reserved` + `rsc_table`) keeps its own list: it also
        // carries the vring/vdev-buffer carveouts the firmware's rpmsg vdev is
        // allocated from, which replacing the list would drop.
        let bsp_regions = target_memory_regions(files, &target);
        let refs = match &bsp_regions {
            Some(bsp) if refs.iter().all(|r| bsp.contains(r)) => Vec::new(),
            Some(bsp) if layout.rpmsg => {
                // Preserve BSP vring/buffer references when adding firmware carveouts.
                let mut all = bsp.clone();
                for entry in refs {
                    if !all.contains(&entry) {
                        all.push(entry);
                    }
                }
                all
            }
            _ => refs,
        };

        analysis.rprocs.push(RprocFix {
            mailbox: None,
            delete_mboxes: !layout.rpmsg && target_has_property(files, &target, "mboxes"),
            delete_mbox_names: !layout.rpmsg && target_has_property(files, &target, "mbox-names"),
            // Only strip the BSP's carveout list when we have our own to install
            // in its place. A layout with nothing to reserve (TCM firmware) would
            // otherwise delete vendor wiring — on i.MX 93 the board's
            // `memory-region` is what points the loader at `rsc_table` — and put
            // nothing back.
            delete_memory_region: !refs.is_empty()
                && target_has_property(files, &target, "memory-region"),
            delete_memory_region_names: !refs.is_empty()
                && target_has_property(files, &target, "memory-region-names"),
            target,
            memory_regions: refs,
        });
    }
    for (target, mailbox) in rpmsg_targets(files, &ir.rpmsg, preset)? {
        if let Some(fix) = analysis.rprocs.iter_mut().find(|fix| fix.target == target) {
            fix.mailbox = mailbox;
            fix.delete_mboxes = false;
            fix.delete_mbox_names = false;
        } else {
            // Foreign firmware still needs the Linux remoteproc driver.
            analysis.rprocs.push(RprocFix {
                target,
                mailbox,
                delete_mboxes: false,
                delete_mbox_names: false,
                delete_memory_region: false,
                delete_memory_region_names: false,
                memory_regions: Vec::new(),
            });
        }
    }
    Ok(())
}

/// The override target for the first node whose `compatible` lists
/// `compatible`: its label when it has one, else its absolute path. Overlays
/// that set the `compatible` resolve to whatever they target.
fn find_compatible_target(
    files: &[File],
    compatible: &str,
    preset: Option<Preset>,
) -> Option<Reference> {
    if let Some(label) = preset.and_then(|p| p.remoteproc)
        && files.iter().any(|file| {
            edit::find_by_label(file, label)
                .is_some_and(|node| node.compatible().contains(&compatible))
        })
    {
        return Some(Reference::label(label));
    }
    for file in files {
        let mut found = None;
        for_each_node_path(file, &mut |path, node| {
            if found.is_none() && node.compatible().contains(&compatible) {
                found = Some(match node.labels.first() {
                    Some(label) => Reference::label(label.clone()),
                    None => Reference::Path(path.to_string()),
                });
            }
        });
        if found.is_none() {
            found = edit::overlays(file)
                .find(|overlay| overlay.compatible().contains(&compatible))
                .map(|overlay| overlay.target.clone());
        }
        if found.is_some() {
            return found;
        }
    }
    None
}

/// Visits every node of the file's tree with its absolute path (`/`,
/// `/soc/mailbox@42430000`, …), depth-first.
fn for_each_node_path<'a>(file: &'a File, visitor: &mut dyn FnMut(&str, &'a Node)) {
    fn walk<'a>(path: &str, node: &'a Node, visitor: &mut dyn FnMut(&str, &'a Node)) {
        visitor(path, node);
        for child in &node.children {
            let name = match &child.unit_address {
                Some(unit) => format!("{}@{unit}", child.name),
                None => child.name.clone(),
            };
            let child_path = if path == "/" {
                format!("/{name}")
            } else {
                format!("{path}/{name}")
            };
            walk(&child_path, child, visitor);
        }
    }
    for node in edit::root_nodes(file) {
        walk("/", node, visitor);
    }
}

/// The firmware windows that need a `reserved-memory` carveout, in DTS order.
///
/// May be empty, and that is a real configuration rather than an error: a
/// coprocessor that runs from TCM (the i.MX 93 CM33) carries `reserve = false`
/// on every window, because TCM is not DRAM and there is nothing to carve out of
/// the kernel's memory map.
fn desired_reservations(layout: &RemoteprocMemoryLayout) -> Vec<(String, u64, u64)> {
    let mut out = Vec::new();
    if layout.vector.window.reserve {
        out.push((
            "vector".into(),
            layout.vector.window.origin,
            layout.vector.window.length,
        ));
    }
    if layout.flash.reserve {
        out.push(("flash".into(), layout.flash.origin, layout.flash.length));
    }
    if layout.shmem.window.reserve {
        out.push((
            "shmem".into(),
            layout.shmem.window.origin,
            layout.shmem.window.length,
        ));
    }
    if layout.ram.reserve {
        out.push(("ram".into(), layout.ram.origin, layout.ram.length));
    }
    out.extend(
        layout
            .regions
            .iter()
            .filter(|region| region.window.reserve)
            .map(|region| {
                (
                    region.name.to_ascii_lowercase(),
                    region.window.origin,
                    region.window.length,
                )
            }),
    );
    out
}

#[derive(Debug)]
struct ExistingReservation {
    base: u64,
    length: u64,
    path: String,
    reference: Reference,
}

fn existing_reserved_ranges(files: &[File]) -> Vec<ExistingReservation> {
    let mut out = Vec::new();
    for file in files {
        for item in &file.items {
            let TopLevelItem::Root(root) = item else {
                continue;
            };
            for reserved in root
                .children
                .iter()
                .filter(|node| node.name == "reserved-memory")
            {
                for node in &reserved.children {
                    let Some((base, length)) = first_reg(reserved, node) else {
                        continue;
                    };
                    let node_name = match &node.unit_address {
                        Some(unit) => format!("{}@{unit}", node.name),
                        None => node.name.clone(),
                    };
                    let path = format!("/reserved-memory/{node_name}");
                    let reference = node
                        .labels
                        .first()
                        .cloned()
                        .map(Reference::label)
                        .unwrap_or_else(|| Reference::path(path.clone()));
                    out.push(ExistingReservation {
                        base,
                        length,
                        path,
                        reference,
                    });
                }
            }
        }
    }
    out
}

fn physical_reg(tree: Option<&ResolvedTree>, path: &str, node: &Node) -> Option<(u64, u64)> {
    let Some(tree) = tree else {
        return node_reg(node);
    };
    let (p, _) = path.rsplit_once('/')?;
    let parent = tree.node(&Reference::path(if p.is_empty() { "/" } else { p }))?;
    if !parent.has_property("#address-cells") && !parent.has_property("#size-cells") {
        return node_reg(node);
    }
    let (_, len) = first_reg(parent, node)?;
    let base = *address::register_addresses(tree, path, node).first()?;
    Some((base, len))
}

fn first_reg(parent: &Node, node: &Node) -> Option<(u64, u64)> {
    if !parent.has_property("#address-cells") && !parent.has_property("#size-cells") {
        return node_reg(node);
    }
    let (a, s) = address::widths(parent);
    if !(1..=2).contains(&a) || !(1..=2).contains(&s) {
        return None;
    }
    let values = address::numeric_cells(node, "reg");
    Some((
        address::cell_value(values.get(..a)?)?,
        address::cell_value(values.get(a..a + s)?)?,
    ))
}

fn node_reg(node: &Node) -> Option<(u64, u64)> {
    let PropValue::Cells(cells) = node.get_property("reg")?.value.as_ref()? else {
        return None;
    };
    let numbers: Vec<u64> = cells
        .iter()
        .filter_map(|cell| match cell {
            Cell::Number(value) => Some(*value),
            _ => None,
        })
        .collect();
    match numbers.as_slice() {
        [base, length] => Some((*base, *length)),
        [base_hi, base_lo, length_hi, length_lo] => {
            Some(((base_hi << 32) | base_lo, (length_hi << 32) | length_lo))
        }
        _ => None,
    }
}

/// Renders only the Consortium changes in a board include.
fn fragment_edits(analysis: &Analysis, ir: &LinuxLayout) -> File {
    let mut file = File::new();

    // SCMI-based Linux trees can expose HSE without defining a clk_hse node.
    // The declaration still supplies the crystal rate to the controller snapshot.
    if analysis.has_hse
        && let Some((hz, mode)) = ir.hse_override
    {
        use consortium_data::config::OscillatorMode;
        let mut hse = NodeOverlay::new(Reference::label("clk_hse")).property(Property::cells(
            "clock-frequency",
            vec![Cell::number(u64::from(hz))],
        ));
        hse = match mode {
            OscillatorMode::Crystal => hse
                .deletion(Deletion::Property("st,bypass".into()))
                .deletion(Deletion::Property("st,digbypass".into())),
            OscillatorMode::Bypass => hse
                .deletion(Deletion::Property("st,digbypass".into()))
                .property(Property::boolean("st,bypass")),
            OscillatorMode::DigitalBypass => hse
                .deletion(Deletion::Property("st,bypass".into()))
                .property(Property::boolean("st,digbypass")),
        };
        file.items.push(hse.into());
    }

    if let Some(root) = ir_root_node(ir, analysis) {
        file.items.push(root.into());
    }

    for target in &analysis.conflicts {
        file.items.push(
            NodeOverlay::new(target.clone())
                .property(Property::string("status", "disabled"))
                .into(),
        );
    }

    for (name, target) in &analysis.doorbells {
        file.items.push(
            NodeOverlay::new(target.clone())
                .deletion(Deletion::Property("#mbox-cells".into()))
                .property(Property::string("compatible", uio::GENERIC_UIO_COMPATIBLE))
                .property(Property::string("linux,uio-name", name.as_str()))
                .status_okay()
                .into(),
        );
    }

    for fix in &analysis.rprocs {
        file.items.push(rproc_override(fix).into());
    }

    file
}

fn rproc_override(fix: &RprocFix) -> NodeOverlay {
    let mut overlay = NodeOverlay::new(fix.target.clone());
    if let Some(block) = &fix.mailbox {
        let provider = || Cell::reference(Reference::label(block.clone()));
        if block.starts_with("mu") {
            let cells = [0, 1, 3]
                .into_iter()
                .flat_map(|kind| [provider(), Cell::number(kind), Cell::number(1)]);
            overlay = overlay
                .property(Property::cells("mboxes", cells))
                .property(Property::strings("mbox-names", ["tx", "rx", "rxdb"]));
        } else {
            overlay = overlay
                .property(Property::cells(
                    "mboxes",
                    [provider(), Cell::number(0), provider(), Cell::number(1)],
                ))
                .property(Property::strings("mbox-names", ["vq0", "vq1"]));
        }
    }
    if fix.delete_mboxes {
        overlay = overlay.deletion(Deletion::Property("mboxes".to_string()));
    }
    if fix.delete_mbox_names {
        overlay = overlay.deletion(Deletion::Property("mbox-names".to_string()));
    }
    if fix.delete_memory_region {
        overlay = overlay.deletion(Deletion::Property("memory-region".to_string()));
    }
    if fix.delete_memory_region_names {
        overlay = overlay.deletion(Deletion::Property("memory-region-names".to_string()));
    }
    if !fix.memory_regions.is_empty() {
        overlay = overlay.property(Property::cells(
            "memory-region",
            fix.memory_regions.iter().cloned().map(Cell::reference),
        ));
    }
    overlay.status_okay()
}

/// The `/` root node holding the aggregate `reserved-memory` container and one
/// `generic-uio` node per lowered device, or `None` when the IR declares none.
fn ir_root_node(ir: &LinuxLayout, analysis: &Analysis) -> Option<Node> {
    let mut root = Node::root();

    let mut carveouts: Vec<Node> = ir
        .uio
        .devices
        .iter()
        .flat_map(|(name, device)| device.reserved_memory_nodes(name.as_str()))
        .collect();
    carveouts.extend(analysis.carveouts.iter().map(remoteproc_carveout_node));
    if let Some(container) = reserved_memory_container(carveouts, RegLayout::Wide) {
        root = root.child(container);
    }

    for (name, device) in &ir.uio.devices {
        if !analysis
            .doorbells
            .iter()
            .any(|(matched, _)| matched == name)
        {
            root = root.child(device.to_node(name.as_str()));
        }
    }
    (!root.children.is_empty()).then_some(root)
}

fn remoteproc_carveout_node(carveout: &RprocCarveout) -> Node {
    Node::with_unit_address(&carveout.name, format!("{:x}", carveout.base))
        .label(&carveout.label)
        .property(Property::cells(
            "reg",
            [
                Cell::number(carveout.base >> 32),
                Cell::number(carveout.base & u32::MAX as u64),
                Cell::number(carveout.length >> 32),
                Cell::number(carveout.length & u32::MAX as u64),
            ],
        ))
        .property(Property::boolean("no-map"))
}

/// The `memory-region` references the node `target` names ends up with: its
/// definition's list, replaced by any later override that sets one. `None` when
/// nothing sets it or it is not a plain reference list.
fn target_memory_regions(files: &[File], target: &Reference) -> Option<Vec<Reference>> {
    /// `<&a &b>` and the vendor spelling `<&a>, <&b>` (a compound of cell
    /// lists) alike.
    fn flatten(value: &PropValue) -> Option<Vec<Reference>> {
        match value {
            PropValue::Cells(cells) => cells
                .iter()
                .map(|cell| match cell {
                    Cell::Reference(reference) => Some(reference.clone()),
                    _ => None,
                })
                .collect(),
            PropValue::Reference(reference) => Some(vec![reference.clone()]),
            PropValue::Compound(parts) => {
                let mut out = Vec::new();
                for part in parts {
                    out.extend(flatten(part)?);
                }
                Some(out)
            }
            _ => None,
        }
    }
    fn references(property: Option<&Property>) -> Option<Vec<Reference>> {
        flatten(property?.value.as_ref()?)
    }

    let mut found = None;
    for file in files {
        match target {
            Reference::Label(label) => {
                if let Some(node) = edit::find_by_label(file, label) {
                    found = references(node.get_property("memory-region")).or(found);
                }
            }
            Reference::Path(path) => for_each_node_path(file, &mut |at, node| {
                if at == path {
                    found = references(node.get_property("memory-region")).or(found.take());
                }
            }),
        }
        for overlay in edit::overlays(file) {
            let targets = overlay.target == *target
                || matches!(target, Reference::Label(l) if overlay.target_label() == Some(l));
            if targets {
                found = references(overlay.get_property("memory-region")).or(found);
            }
        }
    }
    found
}

/// Whether the node `target` names carries a property, scanning both its
/// definition and every override of it across all files.
fn target_has_property(files: &[File], target: &Reference, property: &str) -> bool {
    match target {
        Reference::Label(label) => label_has_property(files, label, property),
        Reference::Path(path) => files.iter().any(|file| {
            let mut defined = false;
            for_each_node_path(file, &mut |at, node| {
                defined |= at == path && node.has_property(property);
            });
            defined || edit::overlays(file).any(|o| o.target == *target && o.has_property(property))
        }),
    }
}

/// Whether a label carries a property, scanning both plain definitions (root
/// nodes) and label overrides across every file.
fn label_has_property(files: &[File], label: &str, property: &str) -> bool {
    files.iter().any(|file| {
        edit::find_by_label(file, label).is_some_and(|n| n.has_property(property))
            || edit::overlays(file)
                .any(|o| o.target_label() == Some(label) && o.has_property(property))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dts::parse_dts;
    use std::fs;

    use crate::analysis::{UioBacking, UioDevice};

    fn test_kernel_tree(vendor: &str, file: &str, contents: &str) -> PathBuf {
        let unique = format!(
            "consortium-dts-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let root = std::env::temp_dir().join(unique);
        let dir = root.join("arch/arm64/boot/dts").join(vendor);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(file), contents).unwrap();
        root
    }

    fn analyze_manifest(source: &str) -> LinuxLayout {
        crate::compile_with_diagnostics(source, Path::new("Consortium.toml"))
            .unwrap()
            .analyses()
            .unwrap()
            .linux
            .clone()
    }

    fn ir_with(uio: Vec<(String, UioDevice)>) -> LinuxLayout {
        // Only `uio` is read by this module; the rest is left empty via a helper
        // used throughout this test module.
        LinuxLayout {
            uio: crate::analysis::UioLayout { devices: uio },
            ..LinuxLayout::default()
        }
    }

    fn shm(name: &str, base: u32, len: u32) -> (String, UioDevice) {
        (
            name.to_string(),
            UioDevice {
                mmap: vec![(base, len)],
                irq: None,
                backing: UioBacking::ReservedMemory,
                dma_coherent: Vec::new(),
                interrupt_parent: None,
                clock: None,
            },
        )
    }

    fn doorbell(name: &str, base: u32) -> (String, UioDevice) {
        (
            name.to_string(),
            UioDevice {
                mmap: vec![(base, 0x1000)],
                irq: None,
                backing: UioBacking::Registers,
                dma_coherent: Vec::new(),
                interrupt_parent: None,
                clock: None,
            },
        )
    }

    fn remoteproc_ir() -> LinuxLayout {
        let mut ir = ir_with(Vec::new());
        let core = "cm7".parse().unwrap();
        ir.memory.remoteproc.insert(
            core,
            RemoteprocMemoryLayout {
                rpmsg: false,
                secure_stage: false,
                core,
                compatible: "fsl,imx95-cm7".into(),
                vector_section: ".interrupts".into(),
                vector_placement: consortium_data::database::VectorPlacement::Flash,
                vector: crate::analysis::memory_layout::RemoteprocNamedRegion {
                    name: "m_interrupts".into(),
                    attributes: crate::analysis::memory_layout::LinkerRegionAttributes::new(
                        true, false, true,
                    ),
                    window: crate::analysis::memory_layout::RemoteprocMemoryWindow {
                        origin: 0x8000_0000,
                        length: 0x1000,
                        reserve: true,
                    },
                    sections: Vec::new(),
                },
                flash: crate::analysis::memory_layout::RemoteprocMemoryWindow {
                    origin: 0x8000_1000,
                    length: 0x007f_f000,
                    reserve: true,
                },
                shmem: crate::analysis::memory_layout::RemoteprocNamedRegion {
                    name: "m_rsc_tbl_in_dram".into(),
                    attributes: crate::analysis::memory_layout::LinkerRegionAttributes::new(
                        true, true, false,
                    ),
                    window: crate::analysis::memory_layout::RemoteprocMemoryWindow {
                        origin: 0x8822_0000,
                        length: 0x4000,
                        reserve: true,
                    },
                    sections: Vec::new(),
                },
                ram: crate::analysis::memory_layout::RemoteprocMemoryWindow {
                    origin: 0x8080_0000,
                    length: 0x0080_0000,
                    reserve: true,
                },
                regions: Vec::new(),
            },
        );
        ir
    }

    const BASE: &str = r#"/dts-v1/;
#include "soc.dtsi"
/ {
    model = "Board";
    sram: sram@20400000 {
        compatible = "mmio-sram";
        reg = <0 0x20400000 0 0x18000>;
    };
    soc {
        mu7: mailbox@42440000 {
            compatible = "fsl,imx95-mu-v3.0";
            reg = <0x42440000 0x10000>;
        };
        bsp_mu: mailbox@42430000 {
            compatible = "fsl,imx95-mu-v3.0";
            reg = <0x42430000 0x10000>;
            status = "okay";
        };
        cm33: remoteproc-cm33 {
            compatible = "fsl,imx93-cm33";
            status = "disabled";
        };
    };
};
&cm33 {
    mboxes = <&mu1 0 1>;
    mbox-names = "tx", "rx";
    status = "okay";
};
"#;

    #[test]
    fn analysis_finds_mailbox_and_rproc() {
        let base = parse_dts(BASE).unwrap();
        let ir = ir_with(vec![
            shm("ipc-shm", 0x2040_0000, 0x8000),
            doorbell("mu7", 0x4243_0000),
        ]);
        let analysis = analyze(std::slice::from_ref(&base), &ir, &["cm33".to_string()]);
        assert_eq!(
            analysis.doorbells,
            vec![("mu7".into(), Reference::label("bsp_mu"))]
        );
        assert_eq!(analysis.conflicts, vec![Reference::label("sram")]);
        assert_eq!(analysis.rprocs.len(), 1);
        let fix = &analysis.rprocs[0];
        assert_eq!(fix.target, Reference::label("cm33".to_string()));
        assert!(fix.delete_mboxes);
        assert!(fix.delete_mbox_names);
    }

    #[test]
    fn mailbox_with_a_linux_gated_clock_is_replaced() {
        let base = parse_dts(BASE).unwrap();
        let mut mu = doorbell("mu7", 0x4243_0000);
        mu.1.clock = Some(crate::analysis::UioClock {
            provider: "clk".into(),
            id: "MU_GATE".into(),
            linux_gated: true,
        });
        let ir = ir_with(vec![mu]);
        let analysis = analyze(std::slice::from_ref(&base), &ir, &["cm33".to_string()]);
        assert!(analysis.doorbells.is_empty());
        assert_eq!(analysis.conflicts, vec![Reference::label("bsp_mu")]);
        let dts = fragment_edits(&analysis, &ir).to_dts();
        assert!(dts.contains("mu7-bus {"));
        assert!(dts.contains("mu7@42430000 {"));
        assert!(dts.contains("status = \"disabled\""));
    }

    #[test]
    fn fragment_contains_only_overrides_and_uio() {
        let base = parse_dts(BASE).unwrap();
        let ir = ir_with(vec![
            shm("ipc-shm", 0x2040_0000, 0x8000),
            doorbell("mu7", 0x4243_0000),
        ]);
        let analysis = analyze(std::slice::from_ref(&base), &ir, &["cm33".to_string()]);
        let dts = fragment_edits(&analysis, &ir).to_dts();

        assert!(!dts.contains("model"));
        assert!(!dts.contains("#include"));
        assert!(!dts.contains("/dts-v1/;"));
        // UIO + reserved-memory injected.
        assert!(dts.contains("compatible = \"generic-uio\""));
        assert!(dts.contains("reserved-memory {"));
        // Mailbox rebound in place and remoteproc fixed.
        assert!(dts.contains("&bsp_mu {"));
        assert!(!dts.contains("&mu7 {"));
        assert!(dts.contains("&sram {"));
        assert!(dts.contains("/delete-property/ #mbox-cells;"));
        assert!(!dts.contains("mu7@42430000"));
        assert!(dts.contains("&cm33 {"));
        assert!(dts.contains("/delete-property/ mboxes;"));
        assert!(dts.contains("/delete-property/ mbox-names;"));
    }

    #[test]
    fn vendor_preset_targets_exist() {
        for name in [
            "imx91-11x11-frdm",
            "imx93-11x11-frdm",
            "imx95-15x15-frdm",
            "imx95-15x15-frdm-rpmsg",
            "imx95-19x19-evk",
            "imx952-evk",
            "stm32mp215f-dk",
            "stm32mp235f-dk",
            "stm32mp257f-dk",
        ] {
            let board = Board::Devkit {
                devkit: name.into(),
            };
            let preset = board.preset().unwrap();
            let var = if name.starts_with("imx") {
                "CONSORTIUM_TEST_IMX_KERNEL"
            } else {
                "CONSORTIUM_TEST_STM32_KERNEL"
            };
            let Some(kernel) = std::env::var_os(var) else {
                continue;
            };
            let chip = match preset.family {
                "STM32MP21" => "stm32mp215fan3",
                "STM32MP23" => "stm32mp235fak3",
                "STM32MP25" => "stm32mp257fak3",
                other => other,
            };
            let tree = BaseTree::load(Path::new(&kernel), chip, Some(&board))
                .unwrap_or_else(|error| panic!("{name}: {error}"));
            if let Some(label) = preset.remoteproc {
                let node = tree
                    .resolved
                    .node(&Reference::label(label))
                    .unwrap_or_else(|| panic!("{name} lacks {label}"));
                let db = consortium_data::database::load(chip).unwrap();
                assert!(
                    db.remoteproc
                        .values()
                        .any(|core| node.compatible().contains(&core.compatible.as_str())),
                    "{name}: {label}"
                );
            }
        }
    }

    #[test]
    fn preset_selects_the_expected_coprocessor_when_compatible_is_shared() {
        let file = parse_dts(
            r#"/ {
            spare: remoteproc-a { compatible = "fsl,imx95-cm7"; };
            cm7: remoteproc-b { compatible = "fsl,imx95-cm7"; };
        };"#,
        )
        .unwrap();
        let preset = crate::config::board::preset("imx95-15x15-frdm");
        assert_eq!(
            find_compatible_target(&[file], "fsl,imx95-cm7", preset),
            Some(Reference::label("cm7"))
        );
    }

    #[test]
    fn nested_ranges_translate_all_windows_and_keep_reservations_physical() {
        let raw = r#"/dts-v1/;
        / {
            #address-cells = <2>; #size-cells = <1>;
            chosen { ranges; };
            ahb { #address-cells = <1>; #size-cells = <1>; ranges = <0 0 0 0xfffffffc>; };
            bus@40000000 {
                #address-cells = <1>; #size-cells = <1>;
                ranges = <0x10000 0 0x40000000 0x10000>;
                usb-bus { dma-ranges; ranges; };
                bridge {
                    #address-cells = <1>; #size-cells = <2>;
                    ranges = <0 0x11000 0 0x1000>, <0x3000 0x15000 0 0x1000>;
                    bell: mailbox@100 { reg = <0x100 0 0x100>; #mbox-cells = <1>; };
                };
            };
        };"#;
        let kernel = test_kernel_tree("st", "stm32mp257f-dk.dts", raw);
        let mut pair = shm("pair", 0x40001200, 0x200);
        pair.1.mmap.push((0x40005000, 0x1000));
        let ir = ir_with(vec![
            pair,
            shm("cross", 0x40001f00, 0x200),
            doorbell("bell", 0x40001100),
        ]);
        let rendered = render_linux_dts(
            "stm32mp257fak3",
            Some("stm32mp257f-dk"),
            &ir,
            &[],
            &kernel,
            true,
        )
        .unwrap()
        .unwrap();
        let tree = ResolvedTree::new(&parse_dts(&rendered.source).unwrap());
        let reg = |p: &str| address::numeric_cells(tree.node(&Reference::path(p)).unwrap(), "reg");
        assert_eq!(
            reg("/bus@40000000/bridge/pair@200"),
            [0x200, 0, 0x200, 0x3000, 0, 0x1000]
        );
        assert_eq!(reg("/bus@40000000/cross@11f00"), [0x11f00, 0x200]);
        assert_eq!(
            reg("/reserved-memory/pair@40001200"),
            [0, 0x40001200, 0x200]
        );
        assert!(
            tree.node(&Reference::label("bell"))
                .unwrap()
                .compatible_contains("generic-uio")
        );
        assert!(rendered.fragment.contains("&{/bus@40000000/bridge}"));
        fs::remove_dir_all(kernel).unwrap();
    }

    #[test]
    fn imx952_generic_base_is_its_own_soc_tree() {
        let root = test_kernel_tree("freescale", "imx952.dtsi", "/ { };");
        fs::write(
            root.join("arch/arm64/boot/dts/freescale/imx95.dtsi"),
            "/ { };",
        )
        .unwrap();
        let base = resolve_kernel_base(&root, "mimx95294avzxn", None).unwrap();
        assert_eq!(base.entry, "imx952.dtsi");
        let base = resolve_kernel_base(&root, "mimx9596xvt", None).unwrap();
        assert_eq!(base.entry, "imx95.dtsi");
    }

    #[test]
    fn fragment_reads_imx_base_from_the_supplied_kernel_checkout() {
        let root = test_kernel_tree(
            "freescale",
            "imx95-15x15-frdm.dts",
            r#"/dts-v1/;
            / {
                model = "Kernel i.MX board";
                mu7: mailbox@42430000 { compatible = "fsl,imx95-mu"; reg = <0x42430000 0x10000>; };
            };"#,
        );
        let ir = ir_with(vec![
            shm("ipc-shm", 0x2040_0000, 0x8000),
            doorbell("mu7", 0x4243_0000),
        ]);
        let rendered = render_linux_dts(
            "mimx9596xvt",
            Some("imx95-15x15-frdm"),
            &ir,
            &["cm7".to_string()],
            &root,
            true,
        )
        .expect("render succeeds")
        .expect("uio present");

        assert_eq!(rendered.source_name, "imx95-15x15-frdm-consortium.dts");
        assert!(rendered.source.contains("Kernel i.MX board"));
        assert!(rendered.source.contains("mu7: mailbox@42430000"));
        assert!(rendered.source.contains("compatible = \"generic-uio\""));
        assert!(!rendered.source.contains("&mu7 {"));
        assert!(!rendered.fragment.contains("Kernel i.MX board"));
        assert!(rendered.fragment.contains("compatible = \"generic-uio\""));
        assert!(rendered.fragment.contains("&mu7 {"));
        assert!(rendered.warnings.is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn unused_coprocessor_is_not_touched() {
        let base = parse_dts(BASE).unwrap();
        let ir = ir_with(vec![shm("ipc-shm", 0x2040_0000, 0x8000)]);
        // Target a core the base has no node for.
        let analysis = analyze(std::slice::from_ref(&base), &ir, &["cm7".to_string()]);
        assert!(analysis.rprocs.is_empty());
    }

    #[test]
    fn remoteproc_generates_direct_imx_regions_and_replaces_memory_region() {
        let base = parse_dts(
            r#"/dts-v1/;
            / {
                cm7: imx95-cm7 {
                    compatible = "fsl,imx95-cm7";
                    mboxes = <&mu7 0>;
                    memory-region = <&old_fw>;
                    fsl,cpu-id = <1>;
                    fsl,lmm-id = <1>;
                    fsl,startup-delay-ms = <50>;
                };
            };"#,
        )
        .unwrap();
        let ir = remoteproc_ir();
        let mut analysis = analyze(std::slice::from_ref(&base), &ir, &["cm7".into()]);
        analyze_remoteproc(std::slice::from_ref(&base), &ir, &mut analysis, true).unwrap();
        let dts = fragment_edits(&analysis, &ir).to_dts();

        assert!(dts.contains("consortium_cm7_vector: cm7-firmware-vector@80000000"));
        assert!(dts.contains("consortium_cm7_flash: cm7-firmware-flash@80001000"));
        assert!(dts.contains("consortium_cm7_ram: cm7-firmware-ram@80800000"));
        assert!(dts.contains("consortium_cm7_shmem: cm7-firmware-shmem@88220000"));
        assert!(dts.contains("no-map;"));
        assert!(dts.contains("/delete-property/ mboxes;"));
        assert!(dts.contains("/delete-property/ memory-region;"));
        assert!(dts.contains(
            "memory-region = <&consortium_cm7_vector &consortium_cm7_flash &consortium_cm7_shmem &consortium_cm7_ram>"
        ));
        assert!(!dts.contains("fsl,cpu-id"));
    }

    #[test]
    fn manifest_origin_override_drives_both_linker_and_dts() {
        let ir = analyze_manifest(
            r#"
                [profile]
                chip = "mimx9596xvt"
                shared = "./shared"
                deploy_root = "/opt/consortium"

                [endpoints]
                cm7 = "./mcu"

                [remoteproc.cm7]
                shmem = { origin = 0x90000000, length = 0x00008000 }
            "#,
        );
        let layout = &ir.memory.remoteproc[&"cm7".parse().unwrap()];
        assert!(
            layout
                .linker_memory()
                .unwrap()
                .render()
                .contains("m_rsc_tbl_in_dram (rw) : ORIGIN = 0x90000000, LENGTH = 0x8000")
        );

        let base = parse_dts(
            r#"/dts-v1/;
            / { cm7: imx95-cm7 { compatible = "fsl,imx95-cm7"; }; };"#,
        )
        .unwrap();
        let mut analysis = Analysis::default();
        analyze_remoteproc(std::slice::from_ref(&base), &ir, &mut analysis, true).unwrap();
        assert!(
            analysis
                .carveouts
                .iter()
                .any(|carveout| carveout.name == "cm7-firmware-shmem"
                    && carveout.base == 0x9000_0000)
        );
    }

    /// Mainline's `imx95-19x19-evk.dts` declares `remoteproc-cm7` with no label
    /// and a `memory-region` that already lists the firmware windows alongside
    /// the vring/vdev-buffer carveouts. The node is fixed up by path, its
    /// mailbox wiring goes, and its carveout list stays as the BSP wrote it.
    #[test]
    fn unlabeled_remoteproc_is_fixed_by_path_and_keeps_a_covering_list() {
        let source = parse_dts(
            r#"/dts-v1/;
            / {
                reserved-memory {
                    #address-cells = <2>;
                    #size-cells = <2>;
                    m7_reserved: memory@80000000 { reg = <0 0x80000000 0 0x1000000>; no-map; };
                    vdev0vring0: vdev0vring0@88000000 { reg = <0 0x88000000 0 0x8000>; no-map; };
                    rsc_table: rsc-table@88220000 { reg = <0 0x88220000 0 0x1000>; no-map; };
                };
                remoteproc-cm7 {
                    compatible = "fsl,imx95-cm7";
                    mboxes = <&mu7 0 1>;
                    mbox-names = "tx";
                    memory-region = <&vdev0vring0>, <&rsc_table>, <&m7_reserved>;
                    memory-region-names = "vdev0vring0", "rsc-table", "m7";
                };
            };"#,
        )
        .unwrap();
        let ir = analyze_manifest(
            r#"
                [profile]
                chip = "mimx9596xvt"
                shared = "./shared"
                deploy_root = "/opt/consortium"

                [endpoints]
                cm7 = "./mcu"

                [remoteproc.cm7]
                shmem = { origin = 0x88220000, length = 0x00001000 }
            "#,
        );

        let mut analysis = Analysis::default();
        analyze_remoteproc(std::slice::from_ref(&source), &ir, &mut analysis, true).unwrap();
        let fix = &analysis.rprocs[0];
        assert_eq!(fix.target, Reference::path("/remoteproc-cm7"));
        assert!(fix.delete_mboxes && fix.delete_mbox_names);
        assert!(!fix.delete_memory_region);
        assert!(fix.memory_regions.is_empty());
        assert!(analysis.carveouts.is_empty());

        let dts = rproc_override(fix).to_dts();
        assert!(dts.starts_with("&{/remoteproc-cm7} {"), "{dts}");
        assert!(!dts.contains("memory-region"), "{dts}");

        let mut rpmsg = ir;
        rpmsg.memory.remoteproc.values_mut().next().unwrap().rpmsg = true;
        let mut analysis = Analysis::default();
        analyze_remoteproc(std::slice::from_ref(&source), &rpmsg, &mut analysis, true).unwrap();
        let fix = &analysis.rprocs[0];
        assert!(!fix.delete_mboxes && !fix.delete_mbox_names && !fix.delete_memory_region);

        assert!(!rproc_override(fix).to_dts().contains("memory-region"));

        // An additional firmware reservation must preserve the BSP's vrings.
        rpmsg
            .memory
            .remoteproc
            .values_mut()
            .next()
            .unwrap()
            .shmem
            .window
            .origin = 0x8823_0000;
        let mut analysis = Analysis::default();
        analyze_remoteproc(&[source], &rpmsg, &mut analysis, true).unwrap();
        let fix = &analysis.rprocs[0];
        let dts = rproc_override(fix).to_dts();
        assert!(
            dts.contains("/delete-property/ memory-region-names;"),
            "{dts}"
        );
        assert!(
            fix.memory_regions
                .contains(&Reference::label("vdev0vring0"))
        );
        assert!(
            fix.memory_regions
                .contains(&Reference::label("consortium_cm7_shmem"))
        );
    }

    #[test]
    fn remoteproc_reuses_covering_carveout_and_rejects_partial_overlap() {
        let source = |length| {
            parse_dts(&format!(
                r#"/dts-v1/;
                / {{
                    reserved-memory {{
                        #address-cells = <2>;
                        #size-cells = <2>;
                        fw@80000000 {{ reg = <0 0x80000000 0 {length:#x}>; no-map; }};
                    }};
                    cm7: imx95-cm7 {{ compatible = "fsl,imx95-cm7"; }};
                }};"#
            ))
            .unwrap()
        };
        let ir = remoteproc_ir();

        let covering = source(0x0200_0000);
        let mut analysis = Analysis::default();
        analyze_remoteproc(std::slice::from_ref(&covering), &ir, &mut analysis, true).unwrap();
        assert_eq!(analysis.carveouts.len(), 1);
        assert_eq!(analysis.carveouts[0].label, "consortium_cm7_shmem");
        assert_eq!(
            analysis.rprocs[0].memory_regions,
            [
                Reference::path("/reserved-memory/fw@80000000"),
                Reference::label("consortium_cm7_shmem"),
            ]
        );

        let partial = source(0x00c0_0000);
        let error = analyze_remoteproc(
            std::slice::from_ref(&partial),
            &ir,
            &mut Analysis::default(),
            true,
        )
        .unwrap_err();
        assert!(error.to_string().contains("partially overlaps"));
    }

    #[test]
    fn remoteproc_missing_bsp_node_can_be_downgraded_to_warning() {
        let ir = remoteproc_ir();
        let missing = parse_dts("/dts-v1/; / { model = \"missing\"; };").unwrap();
        let mut analysis = Analysis::default();
        analyze_remoteproc(std::slice::from_ref(&missing), &ir, &mut analysis, false).unwrap();
        assert!(analysis.rprocs.is_empty());
        assert!(analysis.carveouts.is_empty());
        assert!(
            analysis
                .warnings
                .iter()
                .any(|w| w.contains("lacks the required remoteproc node"))
        );
    }

    #[test]
    fn configured_kernel_tree_is_authoritative() {
        let unique = format!(
            "consortium-dts-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let root = std::env::temp_dir().join(unique);
        let vendor = root.join("arch/arm64/boot/dts/freescale");
        fs::create_dir_all(&vendor).unwrap();
        fs::write(
            vendor.join("imx95-19x19-evk.dts"),
            r#"/dts-v1/;
            / {
                model = "Kernel tree wins";
                cm7: imx95-cm7 { compatible = "fsl,imx95-cm7"; };
            };"#,
        )
        .unwrap();

        let rendered = render_linux_dts(
            "mimx9596xvt",
            Some("imx95-19x19-evk"),
            &remoteproc_ir(),
            &["cm7".into()],
            &root,
            true,
        )
        .unwrap()
        .unwrap();
        assert!(rendered.source.contains("Kernel tree wins"));
        assert!(rendered.fragment.contains("&cm7 {"));
        assert!(!rendered.fragment.contains("Kernel tree wins"));
        assert!(!rendered.fragment.contains("#include"));

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn stm32_tee_only_remoteproc_is_rejected() {
        let mut ir = remoteproc_ir();
        let mut layout = ir
            .memory
            .remoteproc
            .remove(&"cm7".parse().unwrap())
            .unwrap();
        layout.core = "cm33".parse().unwrap();
        layout.compatible = "st,stm32mp2-m33".into();
        ir.memory.remoteproc.insert(layout.core, layout);
        let tee = parse_dts(
            r#"/dts-v1/;
            / { m33_tee: m33@0 { compatible = "st,stm32mp2-m33-tee"; }; };"#,
        )
        .unwrap();
        let error = analyze_remoteproc(
            std::slice::from_ref(&tee),
            &ir,
            &mut Analysis::default(),
            true,
        )
        .unwrap_err();
        assert!(error.to_string().contains("non-signed"));
    }

    #[test]
    fn missing_selected_source_in_linux_checkout_is_rejected() {
        let root = test_kernel_tree("freescale", "another-board.dts", r#"/dts-v1/; / { };"#);
        let error = render_linux_dts(
            "mimx9596xvt",
            Some("imx95-15x15-frdm"),
            &remoteproc_ir(),
            &["cm7".into()],
            &root,
            true,
        )
        .unwrap_err();
        assert!(error.to_string().contains("has no DTS source"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn mandatory_shmem_feeds_dts_as_a_direct_window() {
        let ir = analyze_manifest(include_str!(
            "../../../../../examples/stm32mp25/melt-pot/Consortium.toml"
        ));
        let base = parse_dts(
            r#"/dts-v1/;
            / { m33: m33@0 { compatible = "st,stm32mp2-m33"; }; };"#,
        )
        .unwrap();
        let mut analysis = Analysis::default();
        analyze_remoteproc(std::slice::from_ref(&base), &ir, &mut analysis, true).unwrap();
        let labels: Vec<_> = analysis
            .carveouts
            .iter()
            .map(|carveout| carveout.label.as_str())
            .collect();
        assert!(labels.contains(&"consortium_cm33_shmem"));
        assert_eq!(analysis.rprocs[0].memory_regions.len(), 4);
    }

    #[test]
    fn rpmsg_needs_both_rings_and_pool_wired_to_remoteproc() {
        let layout = analyze_manifest(
            r#"
[profile]
chip="mimx9596xvt"
shared="./shared"
deploy_root="/opt"
[endpoints]
linux="./app"
[[ipc.channel]]
name="sensor"
pattern="rpmsg"
doorbell="mu7"
primary="linux"
secondary="cm7"
mtu=496
party.linux={type="Command"}
party.cm7={type="Reading",foreign=true}
config.service="vendor"
"#,
        );
        let tree = r#"/dts-v1/;
/ {
    mu7: mailbox {};
    reserved-memory {
        #address-cells=<2>;
        #size-cells=<2>;
        a: vdev0vring0@88000000 {reg=<0 0x88000000 0 0x8000>;};
        b: vdev0vring1@88008000 {reg=<0 0x88008000 0 0x8000>;};
        c: vdev0buffer@88020000 {reg=<0 0x88020000 0 0x100000>;};
    };
    remoteproc-cm7 {
        compatible="fsl,imx95-cm7";
        memory-region=<&a &b &c>;
    };
};"#;
        let check = |source: &str| {
            let mut analysis = Analysis::default();
            analyze_remoteproc(&[parse_dts(source).unwrap()], &layout, &mut analysis, false)?;
            Ok::<_, CfgError>(rproc_override(&analysis.rprocs[0]).to_dts())
        };
        for label in ["&a", "&b", "&c"] {
            assert!(
                check(&tree.replace(label, ""))
                    .unwrap_err()
                    .to_string()
                    .contains("reservation")
            );
        }
        let output = check(tree).unwrap();
        assert!(output.contains("mbox-names") && output.contains("&mu7"));
        let wired = tree.replace(
            "memory-region=",
            r#"mboxes=<&mu7 0 1>; mbox-names="tx"; memory-region="#,
        );
        assert!(!check(&wired).unwrap().contains("mbox"));
    }
}
