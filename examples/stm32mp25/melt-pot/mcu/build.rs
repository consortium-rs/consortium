// SPDX-License-Identifier: Apache-2.0

#[path = "../../../shared/link.rs"]
mod link;

fn main() {
    consortium_builder::build_script::configure();
    link::firmware();
}
