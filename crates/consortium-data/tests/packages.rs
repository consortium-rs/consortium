//! Every package file loads against `consortium_data::package`, and the two kinds agree.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use consortium_data::package::{BallMap, FRAME, PackageGeometry};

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
        // Where the body is given, it agrees with the name to the nearest millimetre.
        if let Some(body) = &geometry.body {
            assert_eq!((body.width_um + 500) / 1000, width, "{}", geometry.package);
            assert_eq!(
                (body.length_um + 500) / 1000,
                length,
                "{}",
                geometry.package
            );
        }
    }
}

#[test]
fn ball_a1_is_upper_left() {
    for geometry in geometries().values() {
        let [x, y] = geometry.xy_um["A1"];
        assert!(x < 0.0 && y > 0.0, "{}: A1 at ({x}, {y})", geometry.package);
    }
}
