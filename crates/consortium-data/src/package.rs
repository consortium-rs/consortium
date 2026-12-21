//! Package geometry and ball maps (`database/packages/`), the physical side of a part.
//!
//! Two kinds of file, joined on the package name:
//!
//! - **Coordinates** (`database/packages/coordinates/<package>.json`, [`PackageGeometry`]):
//!   where each ball sits, one file per package outline, shared by every part in it.
//! - **Ball maps** (`database/packages/ball-maps/<part>.json`, [`BallMap`]): what each ball
//!   carries on one ordering part (`STM32MP25xxAK`, `MIMX93xxxVT`). The value is the pad
//!   or net name. A name the family's [`signal`](crate::signal) database lists is a
//!   general pad; anything else (supplies, ground, DDR, PHYs, boot pins) is special.
//!
//! The consumers are `SUP-F1` (the configurator's pinout) and `SUP-G1`/`G2` (KiCad
//! symbols and footprints). Neither exists yet, so the files are not embedded in
//! `csti`; `tests/packages.rs` loads every file against these types and checks that
//! each ball map's balls are exactly its package's.
//!
//! # What is not in the data yet
//!
//! Coordinates are enough for a pinout. A footprint needs the physical fields below,
//! which every file leaves out today, so each is optional and `None` means unknown:
//!
//! - [`PackageGeometry::body`]: outline width, length and maximum height. The package
//!   name carries a rounded width and length (`14x14`), not data.
//! - [`PackageGeometry::ball`]: nominal ball diameter.
//! - [`PackageGeometry::land`]: the recommended PCB land, its diameter (the pad radius
//!   a footprint draws), whether it is solder-mask or copper defined, and the mask and
//!   paste openings.
//! - [`PackageGeometry::mechanical`]: the drawing these come from. Today only the
//!   calculated i.MX 93 grids cite a datasheet page.
//!
//! Lengths are micrometres (`_um`). Drawing dimensions are integers. Coordinates are
//! `f64`, because a staggered array is not on an integer grid: `FCBGA716-19x19`'s rows
//! are 606.218 µm apart (a 700 µm pitch at 60°).

use std::collections::BTreeMap;

/// The frame every coordinate file uses. Its text is checked by the tests, so a file in
/// another frame fails to load rather than being drawn mirrored.
pub const FRAME: &str = "Package center at (0, 0), X right, Y up, A1 upper left.";

/// One package outline: ball positions plus the physical data a footprint needs.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackageGeometry {
    /// `<type><balls>-<width>x<length>`, e.g. `VFBGA424-14x14`.
    pub package: String,
    /// Every ordering part with this outline; each has a [`BallMap`].
    pub parts: Vec<String>,
    /// Coordinate frame; always [`FRAME`].
    pub frame: String,
    /// How the coordinates were obtained.
    pub source: GeometrySource,
    /// Ball name to `[x, y]` centre, in micrometres from the package centre. Only
    /// populated balls appear: depopulation is the absence of a name.
    pub xy_um: BTreeMap<String, [f64; 2]>,
    /// Package body outline. Not yet in any file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Body>,
    /// Solder ball. Not yet in any file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ball: Option<Ball>,
    /// Recommended PCB land pattern. Not yet in any file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub land: Option<Land>,
    /// The mechanical drawing the physical fields come from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mechanical: Option<Reference>,
}

/// Provenance of the coordinates. `method` is free text; the other fields depend on it.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GeometrySource {
    pub method: String,
    /// Ball pitch of a calculated grid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pitch_um: Option<u32>,
    /// Columns and rows of a square calculated grid (NXP datasheet grids).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grid: Option<u32>,
    /// Grid size per ball-name prefix, for a CubeMX package with nested grids: `""` is
    /// the outer grid, `"1"` the inner one whose balls are named `A1…` after a `1`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grid_sizes_by_prefix: Option<BTreeMap<String, u32>>,
    /// The document the grid was read from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    /// Vendor workbooks the coordinates were read from, by checksum.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workbooks: Option<Vec<Workbook>>,
}

/// A vendor spreadsheet, identified by name, sheet and checksum (it is not redistributed).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Workbook {
    pub workbook: String,
    pub sheet: String,
    pub sha256: String,
}

/// Package body outline.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Body {
    /// Nominal size along X (columns).
    pub width_um: u32,
    /// Nominal size along Y (rows).
    pub length_um: u32,
    /// Maximum mounted height, balls included (`A` max on the drawing).
    pub height_max_um: u32,
    /// Ball standoff (`A1`), if the drawing gives it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standoff_um: Option<u32>,
}

/// Solder ball, as drawn (`b` on the drawing).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ball {
    pub diameter_um: u32,
}

/// Recommended PCB land, from the vendor's land-pattern guidance.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Land {
    /// Copper pad diameter (twice the pad radius).
    pub diameter_um: u32,
    pub definition: LandDefinition,
    /// Solder-mask opening.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mask_diameter_um: Option<u32>,
    /// Stencil (paste) opening.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paste_diameter_um: Option<u32>,
}

/// What defines the land's soldered area.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LandDefinition {
    /// Non-solder-mask defined: the copper edge, mask opening larger.
    Nsmd,
    /// Solder-mask defined: the mask opening, copper larger.
    Smd,
}

/// A document and where in it.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reference {
    pub document: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
}

/// What every ball of one ordering part carries.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BallMap {
    /// The family's signal-database stem (`stm32mp25`, `mimx93`).
    pub family: String,
    /// Ordering part, with `x` for the digits that do not change the package.
    pub part: String,
    /// The [`PackageGeometry::package`] whose coordinates these balls use.
    pub package: String,
    /// Ball name to pad or net name.
    pub balls: BTreeMap<String, String>,
}
