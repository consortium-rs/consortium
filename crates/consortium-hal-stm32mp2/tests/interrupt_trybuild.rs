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

//! Typed interrupt bindings: an async driver without a binding for its own
//! line, or an async call on a blocking driver, is a compile error.

#[cfg(feature = "stm32mp25x")]
#[test]
fn typed_interrupts_trybuild() {
    let t = trybuild::TestCases::new();
    t.pass("tests/ui/interrupt/pass/*.rs");
    t.compile_fail("tests/ui/interrupt/fail/*.rs");
}

#[cfg(feature = "stm32mp25x")]
#[test]
fn uart_typed_interrupts_trybuild() {
    let t = trybuild::TestCases::new();
    t.pass("tests/ui/uart/pass/*.rs");
    t.compile_fail("tests/ui/uart/fail/*.rs");
}

#[cfg(feature = "stm32mp25x")]
#[test]
fn spi_typed_interrupts_trybuild() {
    let t = trybuild::TestCases::new();
    t.pass("tests/ui/spi/pass/*.rs");
    t.compile_fail("tests/ui/spi/fail/*.rs");
}

#[cfg(feature = "stm32mp25x")]
#[test]
fn i3c_typed_interrupts_trybuild() {
    let t = trybuild::TestCases::new();
    t.pass("tests/ui/i3c/pass/*.rs");
    t.compile_fail("tests/ui/i3c/fail/*.rs");
}

#[cfg(feature = "stm32mp25x")]
#[test]
fn can_typed_interrupts_trybuild() {
    let t = trybuild::TestCases::new();
    t.pass("tests/ui/can/pass/*.rs");
    t.compile_fail("tests/ui/can/fail/*.rs");
}

#[cfg(feature = "stm32mp25x")]
#[test]
fn gpio_typed_interrupts_trybuild() {
    let t = trybuild::TestCases::new();
    t.pass("tests/ui/gpio/pass/*.rs");
    t.compile_fail("tests/ui/gpio/fail/*.rs");
}
