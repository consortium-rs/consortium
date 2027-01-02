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

//! Package geometry and ball maps (`database/packages/`), the physical side of a part.
//!
//! Three kinds of file, joined on the package name:
//!
//! - **Coordinates** (`database/packages/coordinates/<package>.json`, [`PackageGeometry`]):
//!   where each ball sits, one file per package outline, shared by every part in it.
//! - **Ball maps** (`database/packages/ball-maps/<part>.json`, [`BallMap`]): what each ball
//!   carries on one ordering part (`STM32MP25xxAK`, `MIMX93xxxVT`). The value is the pad
//!   or net name. A name the family's [`signal`](crate::signal) database lists is a
//!   general pad; anything else (supplies, ground, DDR, PHYs, boot pins) is special.
//! - **Mechanical data** (`database/packages/mechanical/<package>.yaml`,
//!   [`PackageMechanical`]): body and ball data, copied by hand from the
//!   vendor's documents. A `.nan` marks a value nobody has filled in
//!   yet, and a file with one does not load as this type.
//!
//! The pinout embeds all three records. The KiCad netlist check uses the ball maps.
//!
//! # Units
//!
//! Lengths are micrometres (`_um`). Drawing dimensions are integers. Coordinates are
//! `f64`, because a staggered array is not on an integer grid: `FCBGA716-19x19`'s rows
//! are 606.218 µm apart (a 700 µm pitch at 60°).
//!
//! What to read in a datasheet for each mechanical field is in the book, under Chip
//! Database, Package Dimensions.

use std::collections::BTreeMap;

/// The frame every coordinate file uses. Its text is checked by the tests, so a file in
/// another frame fails to load rather than being drawn mirrored.
pub const FRAME: &str = "Package center at (0, 0), X right, Y up, A1 upper left.";

/// One package outline's ball positions.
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

/// The physical dimensions of one package, from the vendor's documents.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackageMechanical {
    /// The [`PackageGeometry::package`] described; also the file's stem.
    pub package: String,
    /// Mechanical drawings for `body` and `ball`.
    pub drawing: Vec<Reference>,
    pub body: Body,
    pub ball: Ball,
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
    /// Minimum ball standoff (`A1` min), if the drawing gives it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standoff_um: Option<u32>,
}

/// Solder balls on one package.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ball {
    /// Nominal diameter (`b` on the drawing).
    pub diameter_um: u32,
    /// Whether the balls collapse during reflow, where IPC-7352 needs it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collapsible: Option<bool>,
}

/// A document and where in it.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reference {
    /// Document number, e.g. `DS14284`.
    pub document: String,
    /// Revision as printed, e.g. `Rev 5`.
    pub revision: String,
    /// PDF pages and ranges, e.g. `1, 2, 3-7, 9, 11-13`.
    pub page: String,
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

/// Load the ball map for a validated ordering part. Lowercase x marks
/// variable digits in a map stem. Prefer the more specific die prefix.
pub fn ball_map(chip: &str) -> Result<Option<BallMap>, serde_json::Error> {
    macro_rules! maps {
        ($($part:literal),*) => { [$(($part, include_str!(concat!("../database/packages/ball-maps/", $part, ".json")))),*] };
    }
    let chip = crate::family::normalize(chip);
    maps!(
        "MIMX91xxxVV",
        "MIMX91xxxVX",
        "MIMX937xxxVT",
        "MIMX937xxxVZ",
        "MIMX93xxxVT",
        "MIMX93xxxVV",
        "MIMX93xxxVX",
        "MIMX952xxxVT",
        "MIMX952xxxVZ",
        "MIMX95xxxVT",
        "MIMX95xxxVZ",
        "STM32MP21xxAL",
        "STM32MP21xxAM",
        "STM32MP21xxAN",
        "STM32MP21xxAO",
        "STM32MP23xxAJ",
        "STM32MP23xxAK",
        "STM32MP23xxAL",
        "STM32MP25xxAI",
        "STM32MP25xxAJ",
        "STM32MP25xxAK",
        "STM32MP25xxAL"
    )
    .into_iter()
    .filter(|(part, _)| {
        chip.len() >= part.len()
            && part
                .bytes()
                .zip(chip.bytes())
                .all(|(p, c)| p == b'x' || p.eq_ignore_ascii_case(&c))
    })
    .max_by_key(|(part, _)| part.len())
    .map(|(_, json)| serde_json::from_str(json))
    .transpose()
}

/// Coordinate and mechanical records for a ball map's package.
pub fn dimensions(package: &str) -> Result<(PackageGeometry, PackageMechanical), String> {
    macro_rules! packages {
        ($($name:literal),*) => { match package {
            $($name => (
                include_str!(concat!("../database/packages/coordinates/",$name,".json")),
                include_str!(concat!("../database/packages/mechanical/",$name,".yaml")),
            ),)*
            _ => return Err(format!("no geometry for {package}")),
        }};
    }
    let (geometry, mechanical) = packages!(
        "FCBGA208-9x9",
        "FCBGA306-11x11",
        "FCBGA306-14x14",
        "FCBGA492-15x15",
        "FCBGA548-15x15",
        "FCBGA716-19x19",
        "TFBGA289-14x14",
        "TFBGA361-16x16",
        "TFBGA436-18x18",
        "VFBGA225-8x8",
        "VFBGA273-11x11",
        "VFBGA361-10x10",
        "VFBGA424-14x14"
    );
    Ok((
        serde_json::from_str(geometry).map_err(|e| e.to_string())?,
        serde_yaml::from_str(mechanical).map_err(|e| e.to_string())?,
    ))
}
