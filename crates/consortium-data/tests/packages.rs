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

//! Every package file loads against `consortium_data::package`, and the files agree.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use consortium_data::package::{BallMap, FRAME, PackageGeometry, PackageMechanical};

fn files(kind: &str) -> Vec<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("database/packages")
        .join(kind);
    let mut files: Vec<_> = fs::read_dir(&dir)
        .unwrap_or_else(|err| panic!("{}: {err}", dir.display()))
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "no files in {}", dir.display());
    files
}

fn load<T: serde::de::DeserializeOwned>(path: &Path) -> T {
    let text = fs::read_to_string(path).unwrap();
    serde_json::from_str(&text)
        .unwrap_or_else(|err| panic!("{} should match the schema: {err}", path.display()))
}

fn stem(path: &Path) -> &str {
    path.file_stem().unwrap().to_str().unwrap()
}

fn geometries() -> BTreeMap<String, PackageGeometry> {
    files("coordinates")
        .iter()
        .map(|path| {
            let geometry: PackageGeometry = load(path);
            assert_eq!(geometry.package, stem(path), "{}", path.display());
            assert_eq!(geometry.frame, FRAME, "{}", path.display());
            (geometry.package.clone(), geometry)
        })
        .collect()
}

#[test]
fn every_ball_map_matches_its_package() {
    let geometries = geometries();
    let mut parts_seen = Vec::new();
    for path in files("ball-maps") {
        let map: BallMap = load(&path);
        assert_eq!(map.part, stem(&path), "{}", path.display());
        let geometry = geometries
            .get(&map.package)
            .unwrap_or_else(|| panic!("{}: no coordinates for {}", map.part, map.package));
        assert!(
            geometry.parts.contains(&map.part),
            "{} is not listed in {}'s parts",
            map.part,
            map.package
        );
        let balls: Vec<_> = map.balls.keys().collect();
        let placed: Vec<_> = geometry.xy_um.keys().collect();
        assert_eq!(
            balls, placed,
            "{}: balls differ from {}",
            map.part, map.package
        );
        parts_seen.push(map.part);
    }
    for geometry in geometries.values() {
        for part in &geometry.parts {
            assert!(
                parts_seen.contains(part),
                "{} lists {part}, which has no ball map",
                geometry.package
            );
        }
    }
}

#[test]
fn ball_count_and_body_follow_the_package_name() {
    for geometry in geometries().values() {
        // `<type><balls>-<width>x<length>`, sizes in millimetres.
        let (kind, size) = geometry.package.split_once('-').unwrap();
        let count: usize = kind
            .trim_start_matches(char::is_alphabetic)
            .parse()
            .unwrap();
        assert_eq!(geometry.xy_um.len(), count, "{}", geometry.package);
        let (width, length) = size.split_once('x').unwrap();
        let (width, length): (u32, u32) = (width.parse().unwrap(), length.parse().unwrap());
        let (half_width, half_length) = (f64::from(width) * 500.0, f64::from(length) * 500.0);
        // Every ball centre lies inside the nominal body.
        for (ball, [x, y]) in &geometry.xy_um {
            assert!(
                x.abs() < half_width && y.abs() < half_length,
                "{} {ball} at ({x}, {y}) is outside the body",
                geometry.package
            );
        }
    }
}

/// Against NXP's pin configuration for the FRDM-IMX95 (`pin_num` in its `pin_mux.c`).
#[test]
fn imx95_balls_match_the_frdm_board() {
    let path = files("ball-maps")
        .into_iter()
        .find(|path| stem(path) == "MIMX95xxxVT")
        .unwrap();
    let map: BallMap = load(&path);
    for (ball, pad) in [
        ("T28", "GPIO_IO14"),
        ("T29", "GPIO_IO15"),
        ("H28", "PDM_BIT_STREAM0"),
        ("H29", "PDM_CLK"),
        ("Y29", "GPIO_IO27"),
    ] {
        assert_eq!(map.balls[ball], pad, "{ball}");
    }
}

#[test]
fn ball_a1_is_upper_left() {
    for geometry in geometries().values() {
        let [x, y] = geometry.xy_um["A1"];
        assert!(x < 0.0 && y > 0.0, "{}: A1 at ({x}, {y})", geometry.package);
    }
}

/// The smallest distance between two ball centres.
fn pitch_um(geometry: &PackageGeometry) -> f64 {
    let balls: Vec<_> = geometry.xy_um.values().collect();
    let mut pitch = f64::INFINITY;
    for (index, [x, y]) in balls.iter().enumerate() {
        for [other_x, other_y] in &balls[index + 1..] {
            pitch = pitch.min((x - other_x).hypot(y - other_y));
        }
    }
    pitch
}

fn valid_pages(pages: &str) -> bool {
    pages.split(',').all(|entry| {
        let (first, last) = entry.split_once('-').unwrap_or((entry, entry));
        matches!(
            (first.trim().parse::<u32>(), last.trim().parse::<u32>()),
            (Ok(start), Ok(end)) if start > 0 && start <= end
        )
    })
}

/// Whether hand-entered dimensions can describe this package. Catches transcription
/// mistakes (a misplaced digit, a swapped column), not a wrong datasheet.
fn check(geometry: &PackageGeometry, mechanical: &PackageMechanical) -> Result<(), String> {
    fn ensure(holds: bool, message: String) -> Result<(), String> {
        if holds { Ok(()) } else { Err(message) }
    }

    let body = &mechanical.body;
    let ball = mechanical.ball.diameter_um;
    let pitch = pitch_um(geometry);
    ensure(!mechanical.drawing.is_empty(), "missing drawing".into())?;
    for (index, drawing) in mechanical.drawing.iter().enumerate() {
        ensure(
            !drawing.document.trim().is_empty()
                && !drawing.revision.trim().is_empty()
                && valid_pages(&drawing.page),
            format!("drawing[{index}] needs a document, revision and valid PDF pages"),
        )?;
    }
    ensure(
        ball > 0 && f64::from(ball) < pitch,
        format!("ball {ball} does not fit the {pitch} um pitch"),
    )?;

    let (_, size) = geometry.package.split_once('-').unwrap();
    let (width, length) = size.split_once('x').unwrap();
    for (name, value, nominal) in [
        ("width_um", body.width_um, width),
        ("length_um", body.length_um, length),
    ] {
        ensure(
            (value + 500) / 1000 == nominal.parse::<u32>().unwrap(),
            format!("body {name} {value} is not {nominal} mm"),
        )?;
    }
    ensure(
        body.height_max_um > ball / 2 && body.height_max_um < body.width_um.min(body.length_um),
        format!("body height {} is implausible", body.height_max_um),
    )?;
    if let Some(standoff) = body.standoff_um {
        ensure(
            standoff > 0 && standoff < body.height_max_um,
            format!("standoff {standoff} is not below the body height"),
        )?;
    }

    for (name, [x, y]) in &geometry.xy_um {
        let radius = f64::from(ball) / 2.0;
        ensure(
            x.abs() + radius <= f64::from(body.width_um) / 2.0
                && y.abs() + radius <= f64::from(body.length_um) / 2.0,
            format!("ball {name} overhangs the body"),
        )?;
    }

    Ok(())
}

/// Replaces every `.nan` placeholder of a stub with a value of the field's type, so its
/// structure can still be checked, and returns the fields that were unfilled.
fn fill_placeholders(value: &mut serde_yaml::Value, path: &str) -> Vec<String> {
    if let serde_yaml::Value::Sequence(entries) = value {
        return entries
            .iter_mut()
            .enumerate()
            .flat_map(|(index, entry)| fill_placeholders(entry, &format!("{path}[{index}]")))
            .collect();
    }
    let serde_yaml::Value::Mapping(fields) = value else {
        return Vec::new();
    };
    let mut unfilled = Vec::new();
    for (key, field) in fields.iter_mut() {
        let key = key.as_str().unwrap();
        let path = if path.is_empty() {
            key.to_owned()
        } else {
            format!("{path}.{key}")
        };
        if field.as_f64().is_some_and(f64::is_nan) {
            *field = match key {
                "document" | "revision" | "page" => "unfilled".into(),
                "collapsible" => false.into(),
                _ => 1.into(),
            };
            unfilled.push(path);
        } else {
            unfilled.extend(fill_placeholders(field, &path));
        }
    }
    unfilled
}

/// A file with any `.nan` left is a stub: its fields are checked, its values are not.
/// `--nocapture` lists what each stub still needs.
#[test]
fn mechanical_data_fits_its_package() {
    let geometries = geometries();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("database/packages/mechanical");
    // Filled in by hand, package by package; none is required.
    let Ok(entries) = fs::read_dir(&dir) else {
        return;
    };
    for path in entries.map(|entry| entry.unwrap().path()) {
        assert!(
            path.extension().is_some_and(|ext| ext == "yaml"),
            "{} should be <package>.yaml",
            path.display()
        );
        let text = fs::read_to_string(&path).unwrap();
        let mut value: serde_yaml::Value = serde_yaml::from_str(&text)
            .unwrap_or_else(|err| panic!("{} should be YAML: {err}", path.display()));
        let unfilled = fill_placeholders(&mut value, "");
        let mechanical: PackageMechanical = serde_yaml::from_value(value)
            .unwrap_or_else(|err| panic!("{} should match the schema: {err}", path.display()));
        assert_eq!(mechanical.package, stem(&path), "{}", path.display());
        let geometry = geometries
            .get(&mechanical.package)
            .unwrap_or_else(|| panic!("{}: no such package", path.display()));
        if unfilled.is_empty() {
            check(geometry, &mechanical).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
        } else {
            println!("{}: unfilled {}", mechanical.package, unfilled.join(", "));
        }
    }
}

/// The book's template, with invented numbers.
const SAMPLE: &str = r#"
package: VFBGA424-14x14
drawing:
  - { document: EXAMPLE, revision: Rev 1, page: "1, 2, 3-7, 9, 11-13" }
  - { document: EXAMPLE2, revision: Rev 2, page: "4" }
body: { width_um: 14000, length_um: 14000, height_max_um: 1000, standoff_um: 150 }
ball: { diameter_um: 300, collapsible: true }
"#;

#[test]
fn transcription_mistakes_are_refused() {
    let geometries = geometries();
    let geometry = &geometries["VFBGA424-14x14"];
    let verdict = |text: &str| check(geometry, &serde_yaml::from_str(text).unwrap());
    assert_eq!(verdict(SAMPLE), Ok(()));
    for (from, to, message) in [
        ("width_um: 14000", "width_um: 1400", "is not 14 mm"),
        ("diameter_um: 300", "diameter_um: 3000", "does not fit"),
        ("standoff_um: 150", "standoff_um: 1500", "standoff"),
        ("3-7", "7-3", "drawing[0]"),
        ("11-13", "11-", "drawing[0]"),
        (r#"page: "4""#, r#"page: "0""#, "drawing[1]"),
        ("Rev 2", "''", "drawing[1]"),
    ] {
        assert!(SAMPLE.contains(from), "{from}");
        let error = verdict(&SAMPLE.replacen(from, to, 1)).expect_err(to);
        assert!(error.contains(message), "{to}: {error}");
    }
}

#[test]
fn drawings_are_required_and_keep_their_own_pages() {
    let mut mechanical: PackageMechanical = serde_yaml::from_str(SAMPLE).unwrap();
    assert_eq!(mechanical.drawing[0].page, "1, 2, 3-7, 9, 11-13");
    assert_eq!(mechanical.drawing[1].page, "4");
    let mut stub: serde_yaml::Value =
        serde_yaml::from_str(&SAMPLE.replace(r#""4""#, ".nan")).unwrap();
    assert_eq!(fill_placeholders(&mut stub, ""), ["drawing[1].page"]);
    mechanical.drawing.clear();
    assert!(check(&geometries()[&mechanical.package], &mechanical).is_err());
}

#[test]
fn a_stub_is_not_loaded_as_data() {
    for (field, value) in [("body.height_max_um", "1000"), ("ball.collapsible", "true")] {
        let text = SAMPLE.replace(value, ".nan");
        assert!(serde_yaml::from_str::<PackageMechanical>(&text).is_err());
        let mut stub = serde_yaml::from_str(&text).unwrap();
        assert_eq!(fill_placeholders(&mut stub, ""), [field]);
        serde_yaml::from_value::<PackageMechanical>(stub).unwrap();
    }
}

#[test]
fn omitted_collapsibility_is_distinct_from_false() {
    for (field, expected) in [
        (", collapsible: true", Some(true)),
        (", collapsible: false", Some(false)),
        ("", None),
    ] {
        let text = SAMPLE.replace(", collapsible: true", field);
        let mechanical: PackageMechanical = serde_yaml::from_str(&text).unwrap();
        assert_eq!(mechanical.ball.collapsible, expected);
    }
}

#[test]
fn legacy_land_block_is_refused() {
    let text = format!("{SAMPLE}land: {{}}");
    let error = serde_yaml::from_str::<PackageMechanical>(&text).unwrap_err();
    assert!(
        error.to_string().contains("unknown field `land`"),
        "{error}"
    );
}
