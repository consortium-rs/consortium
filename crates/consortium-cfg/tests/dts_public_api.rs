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

use consortium_cfg::dts::{Cell, File, Node, NodeOverlay, Property, ToDts, parse_dts};

#[test]
fn builds_linux_and_optee_style_fragments() {
    let file = File::dtsi()
        .item(
            NodeOverlay::label("uart4")
                .property(Property::string("status", "okay"))
                .child(
                    Node::new("pins")
                        .property(Property::cells(
                            "pinmux",
                            [Cell::macro_call("STM32_PINMUX", ["'A'", "5", "AF1"])],
                        ))
                        .property(Property::boolean("bias-disable")),
                ),
        )
        .item(NodeOverlay::label("i2c5").property(Property::string("secure-status", "okay")));

    assert_eq!(
        file.to_dts(),
        "/dts-v1/;\n\n&uart4 {\n    status = \"okay\";\n\n    pins {\n        pinmux = <STM32_PINMUX('A', 5, AF1)>;\n        bias-disable;\n    };\n};\n\n&i2c5 {\n    secure-status = \"okay\";\n};\n"
    );
}

#[test]
fn generated_fragments_round_trip_through_parser() {
    let dts = File::dtsi()
        .item(
            NodeOverlay::label("uart4")
                .property(Property::string("status", "okay"))
                .child(
                    Node::new("pins")
                        .property(Property::cells(
                            "pinmux",
                            [Cell::macro_call("STM32_PINMUX", ["'A'", "5", "AF1"])],
                        ))
                        .property(Property::boolean("bias-disable")),
                ),
        )
        .to_dts();

    assert_eq!(parse_dts(&dts).unwrap().to_dts(), dts);
}

#[test]
fn dtso_fragments_round_trip_through_parser() {
    let dts = File::dtso()
        .item(NodeOverlay::label("uart4").property(Property::string("status", "okay")))
        .to_dts();

    assert_eq!(parse_dts(&dts).unwrap().to_dts(), dts);
}
