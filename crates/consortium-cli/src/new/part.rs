//! Turns `--chip` into one part number, a suffix at a time.
//!
//! A project names a complete part, because the package decides which pads exist. A
//! user rarely remembers one, so [`next`] starts from a [`Family`] and reports what can
//! follow: the line (`stm32mp25` + `7`), the option letter (`f`), then the package
//! (`ak`). The caller asks, or fails when there is nobody to ask, and calls again with
//! the longer number.
//!
//! The parts come from the signal databases, which end at the package letters. The
//! letters after those are temperature or silicon revision and change nothing here, so
//! they are kept when given and never asked for.

use consortium_cfg::signal::{self, SignalMap};

use super::template::Family;

/// Parts in NXP's MCUX sources that have no datasheet and are not sold. They are not
/// offered, but one given in full is still accepted.
const UNDOCUMENTED: &[&str] = &["mimx9506", "mimx957", "mimx95n"];

/// One part, and the family whose template suits it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub family: Family,
    /// Lowercase part number, at least up to the package letters.
    pub number: String,
    pub package: String,
}

impl Part {
    /// Whether this is the part on the family's board.
    pub fn on_board(&self) -> bool {
        self.number.starts_with(board_stem(self.family))
    }

    /// A one-line description for messages.
    pub fn label(&self) -> String {
        format!("{} ({})", self.number.to_ascii_uppercase(), self.package)
    }
}

/// What a part number, as far as it goes, needs next.
#[derive(Debug, PartialEq, Eq)]
pub enum Next {
    /// Nothing: it names one part.
    Done(Part),
    /// One of several continuations.
    Pick(Vec<Choice>),
    /// Characters the database does not list, because they do not affect the package.
    Fill {
        /// The number so far.
        number: String,
        /// How many characters are missing.
        missing: usize,
        /// What the family's board part has there.
        example: &'static str,
    },
}

/// One continuation of a part number.
#[derive(Debug, PartialEq, Eq)]
pub struct Choice {
    /// The number including this suffix.
    pub number: String,
    /// What the suffix means, where that is known.
    pub note: Option<String>,
    /// The part on the family's board starts this way.
    pub on_board: bool,
}

impl Choice {
    /// A one-line description for prompts and errors.
    pub fn label(&self) -> String {
        let mut label = self.number.to_ascii_uppercase();
        if let Some(note) = &self.note {
            label.push_str(&format!("  {note}"));
        }
        label
    }
}

/// Finds what `query` names or lacks.
///
/// # Errors
///
/// Explains why no part starts with `query`.
pub fn next(query: &str) -> Result<Next, String> {
    let query = normalize(query);
    let Some(family) = Family::of(&query) else {
        let families: Vec<_> = Family::ALL
            .into_iter()
            .filter(|family| family.prefix().starts_with(&query))
            .collect();
        return match families[..] {
            [] => Err(format!(
                "unknown chip `{query}`. Start with a family: {}",
                Family::ALL.map(Family::prefix).join(", ")
            )),
            [family] => next(family.prefix()),
            _ => Ok(Next::Pick(
                families.into_iter().map(family_choice).collect(),
            )),
        };
    };

    let map = signal::load(family.prefix()).map_err(|e| e.to_string())?;
    let [line, option, package] = family.suffixes();
    let ends = [line, line + option, line + option + package].map(|n| family.prefix().len() + n);
    let full = ends[2];
    if query.len() >= full {
        let package = map
            .package_of(&query)
            .filter(|_| !query[..full].contains("xx"))
            .ok_or_else(|| no_match(family, &query, &map))?;
        // The board part is the one whose later letters are known.
        let number = if query == board_stem(family) {
            family.board_part().to_string()
        } else {
            query
        };
        return Ok(Next::Done(Part {
            family,
            number,
            package: package.name.clone(),
        }));
    }

    let end = ends
        .into_iter()
        .find(|end| *end > query.len())
        .unwrap_or(full);
    let mut choices: Vec<Choice> = Vec::new();
    for (stem, package) in parts(&map) {
        if !matches(&stem, &query) {
            continue;
        }
        let suffix = &stem[query.len()..end];
        if suffix.contains('?') {
            return Ok(Next::Fill {
                missing: suffix.len(),
                example: &family.board_part()[query.len()..end],
                number: query,
            });
        }
        let number = format!("{query}{suffix}");
        if choices.iter().any(|choice| choice.number == number) {
            continue;
        }
        let on_board = family.board_part().starts_with(&number);
        let note = match (end == full, on_board) {
            (true, true) => Some(format!("{package}, {}", family.board())),
            (true, false) => Some(package),
            (false, true) => Some(family.board().to_string()),
            (false, false) => None,
        };
        choices.push(Choice {
            number,
            note,
            on_board,
        });
    }
    choices.sort_by(|a, b| a.number.cmp(&b.number));
    match &choices[..] {
        [] => Err(no_match(family, &query, &map)),
        [only] => next(&only.number),
        _ => Ok(Next::Pick(choices)),
    }
}

fn family_choice(family: Family) -> Choice {
    Choice {
        number: family.prefix().to_string(),
        note: Some(family.describe().to_string()),
        on_board: false,
    }
}

fn no_match(family: Family, query: &str, map: &SignalMap) -> String {
    let end = family.prefix().len() + family.suffixes()[0];
    let mut lines: Vec<_> = parts(map)
        .map(|(stem, _)| stem[..end].to_string())
        .collect();
    lines.sort();
    lines.dedup();
    format!(
        "no {} part matches `{query}`. Known lines: {}",
        family.prefix(),
        lines.join(", ")
    )
}

/// Every part offered, as its number up to the package letters and its package. A `?`
/// stands for any character: the database writes a lowercase `x`, next to a real `X`.
fn parts(map: &SignalMap) -> impl Iterator<Item = (String, String)> + '_ {
    map.packages().iter().flat_map(|package| {
        package
            .parts
            .iter()
            .map(|part| {
                part.trim_end_matches('x')
                    .replace('x', "?")
                    .to_ascii_lowercase()
            })
            .filter(|stem| !UNDOCUMENTED.iter().any(|p| stem.starts_with(p)))
            .map(|stem| (stem, package.name.clone()))
    })
}

fn matches(stem: &str, query: &str) -> bool {
    stem.chars()
        .zip(query.chars())
        .all(|(want, got)| want == '?' || want == got)
}

/// The board part up to its package letters.
fn board_stem(family: Family) -> &'static str {
    let suffixes: usize = family.suffixes().iter().sum();
    &family.board_part()[..family.prefix().len() + suffixes]
}

/// Lowercase, with NXP's `MIMX` prefix for `imx`.
fn normalize(query: &str) -> String {
    let query: String = query
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if query.starts_with("imx") {
        format!("m{query}")
    } else {
        query
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picks(query: &str) -> Vec<String> {
        match next(query).unwrap() {
            Next::Pick(choices) => choices.into_iter().map(|c| c.number).collect(),
            other => panic!("{query}: {other:?}"),
        }
    }

    fn part(query: &str) -> Part {
        match next(query).unwrap() {
            Next::Done(part) => part,
            other => panic!("{query}: {other:?}"),
        }
    }

    #[test]
    fn suffixes_follow_the_family() {
        assert_eq!(
            picks("stm32mp25"),
            ["stm32mp251", "stm32mp253", "stm32mp255", "stm32mp257"]
        );
        assert_eq!(
            picks("stm32mp251"),
            ["stm32mp251a", "stm32mp251c", "stm32mp251d", "stm32mp251f"]
        );
        assert_eq!(
            picks("STM32MP251F"),
            [
                "stm32mp251fai",
                "stm32mp251faj",
                "stm32mp251fak",
                "stm32mp251fal"
            ]
        );
        assert_eq!(part("stm32mp251fal").package, "VFBGA361");
        // Half a suffix narrows the choice.
        assert_eq!(picks("imx932"), ["mimx9321", "mimx9322"]);
    }

    #[test]
    fn lines_are_the_documented_ones() {
        assert_eq!(picks("imx93").len(), 10);
        assert_eq!(
            picks("mimx95"),
            [
                "mimx9534", "mimx9536", "mimx9546", "mimx9554", "mimx9556", "mimx9586", "mimx9594",
                "mimx9596"
            ]
        );
        assert_eq!(picks("mimx952").len(), 6);
        assert_eq!(part("mimx9576cvtxn").number, "mimx9576cvtxn");
    }

    /// NXP uses a real `X` for a temperature grade and in the package letters `VX`.
    #[test]
    fn a_real_x_is_a_choice() {
        assert_eq!(
            picks("mimx9596"),
            ["mimx9596a", "mimx9596c", "mimx9596d", "mimx9596x"]
        );
        assert_eq!(picks("mimx9596x"), ["mimx9596xvt", "mimx9596xvz"]);
        assert_eq!(part("mimx9322x").number, "mimx9322xvx");
    }

    #[test]
    fn a_shorter_name_asks_for_the_family() {
        assert_eq!(picks("").len(), Family::ALL.len());
        assert_eq!(picks("stm32"), ["stm32mp21", "stm32mp23", "stm32mp25"]);
        assert_eq!(picks("i.MX"), ["mimx91", "mimx93", "mimx95", "mimx952"]);
    }

    #[test]
    fn a_single_continuation_is_taken() {
        assert_eq!(part("mimx9352x").number, "mimx9352xvv");
        assert_eq!(part("mimx9322d").package, "FCBGA208-9x9");
    }

    #[test]
    fn characters_the_database_lacks_are_asked_for() {
        let fill = |number: &str, missing, example| Next::Fill {
            number: number.to_string(),
            missing,
            example,
        };
        assert_eq!(next("mimx9529").unwrap(), fill("mimx9529", 2, "4a"));
        assert_eq!(next("mimx95294").unwrap(), fill("mimx95294", 1, "a"));
        assert_eq!(picks("mimx95294a"), ["mimx95294avt", "mimx95294avz"]);
        assert!(next("mimx9529xxvz").is_err());
    }

    #[test]
    fn a_full_number_is_kept() {
        for family in Family::ALL {
            let board = part(family.board_part());
            assert_eq!(board.family, family);
            assert_eq!(board.number, family.board_part());
            assert!(board.on_board());
            assert_eq!(part(board_stem(family)), board);
        }
        assert!(!part("stm32mp257fai3").on_board());
        assert_eq!(part("iMX9352DVVXMAB").number, "mimx9352dvvxmab");
    }

    #[test]
    fn errors_name_what_exists() {
        let error = |query| next(query).unwrap_err();
        assert!(error("esp32").contains("Start with a family: stm32mp21,"));
        assert!(error("stm32mp259").contains("stm32mp257"));
        assert!(error("stm32mp257b").contains("no stm32mp25 part"));
        assert!(error("mimx9322dvv").contains("no mimx93 part"));
        assert!(error("mimx9584").contains("mimx9586"));
    }
}
