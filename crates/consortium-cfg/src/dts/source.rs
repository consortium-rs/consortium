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

//! Source locations retained by the C preprocessor.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Location {
    pub file: String,
    pub line: usize,
}

/// Maps byte offsets in preprocessor output to the board or included source.
#[derive(Debug, Clone, Default)]
pub struct LineMap {
    starts: Vec<usize>,
    locations: Vec<Option<Location>>,
}

impl LineMap {
    pub fn new(source: &str) -> Self {
        let mut map = Self::default();
        let mut offset = 0;
        let mut location = None;
        for line in source.split_inclusive('\n') {
            map.starts.push(offset);
            map.locations.push(location.clone());
            offset += line.len();
            let marker = || {
                let mut rest = line.trim_start().strip_prefix('#')?.trim_start();
                let end = rest.find(char::is_whitespace)?;
                let line = rest[..end].parse::<usize>().ok()?;
                rest = rest[end..].trim_start().strip_prefix('"')?;
                let (file, _) = rest.split_once('"')?;
                Some(Location {
                    file: file.into(),
                    line,
                })
            };
            if let Some(next) = marker() {
                location = Some(next);
            } else if let Some(location) = &mut location {
                location.line += 1;
            }
        }
        map
    }

    pub fn location(&self, offset: usize) -> Option<&Location> {
        let row = self
            .starts
            .partition_point(|start| *start <= offset)
            .checked_sub(1)?;
        self.locations[row].as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpp_markers_map_nested_includes_back_to_the_board() {
        let input = "# 14 \"board.dts\"\n/dts-v1/;\n# 50 \"soc.dtsi\" 1\n/ {\n    prop;\n# 16 \"board.dts\" 2\n};\n";
        let map = LineMap::new(input);
        let property = map.location(input.find("prop").unwrap()).unwrap();
        assert_eq!((property.file.as_str(), property.line), ("soc.dtsi", 51));
        let end = map.location(input.find("};").unwrap()).unwrap();
        assert_eq!((end.file.as_str(), end.line), ("board.dts", 16));
        crate::dts::parse_dts(input).unwrap();
    }
}
