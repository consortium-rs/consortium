#![cfg(feature = "mimx95")]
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

use consortium_hal_imx9::{
    assign_pins, peripherals,
    pinctrl::{Mux, PadApplier, PadError, PadId, PinConfig},
};

#[derive(Default)]
struct Recorder(Vec<(PadId, Mux, Vec<PinConfig>)>);

impl PadApplier for Recorder {
    unsafe fn apply(&mut self, pad: PadId, mux: Mux, config: &[PinConfig]) -> Result<(), PadError> {
        self.0.push((pad, mux, config.to_vec()));
        Ok(())
    }
}

#[test]
fn macro_applies_signal_routes_in_order() {
    // SAFETY: The test owns this stand-in and the recorder performs no MMIO.
    let owner = unsafe { peripherals::LPUART2::steal() };
    // SAFETY: The test owns this stand-in and the recorder performs no MMIO.
    let tx = unsafe { peripherals::UART2_TXD::steal() };
    // SAFETY: The test owns this stand-in and the recorder performs no MMIO.
    let rx = unsafe { peripherals::UART2_RXD::steal() };
    let mut recorder = Recorder::default();
    assign_pins!(with &mut recorder, &owner, {
        TX: tx,
        RX: rx => [PinConfig::PullUp],
    })
    .unwrap();
    assert_eq!(recorder.0.len(), 2);
    assert_eq!(recorder.0[0].0.name, "UART2_TXD");
    assert_eq!(
        recorder.0[0].1,
        Mux::Iomuxc {
            mux: 0x1dc,
            mode: 0,
            input: None,
            config: 0x3e0,
            sion: false
        }
    );
    assert_eq!(recorder.0[0].2, []);
    assert_eq!(recorder.0[1].0.name, "UART2_RXD");
    assert_eq!(recorder.0[1].2, [PinConfig::PullUp]);
    let _still_owned = owner;
}

#[test]
#[should_panic(expected = "peripheral.lpuart2.pin.tx: not granted")]
fn macro_reports_a_refused_pad_against_its_manifest_entry() {
    struct Denied;
    impl PadApplier for Denied {
        unsafe fn apply(&mut self, _: PadId, _: Mux, _: &[PinConfig]) -> Result<(), PadError> {
            Err(PadError::Denied(-3))
        }
    }

    // SAFETY: The applier performs no MMIO, and no other handle to LPUART2 exists in this test.
    let owner = unsafe { peripherals::LPUART2::steal() };
    // SAFETY: As above; no other handle to the UART2_TXD pad exists in this test.
    let tx = unsafe { peripherals::UART2_TXD::steal() };
    let error = assign_pins!(with &mut Denied, &owner, { TX: tx }).unwrap_err();
    assert_eq!(error.signal, "TX");
    assert_eq!(error.pad.name, "UART2_TXD");
    assert_eq!(error.error, PadError::Denied(-3));
    error.panic_for("peripheral.lpuart2");
}

#[test]
fn typed_pin_ownership_and_modes() {
    let t = trybuild::TestCases::new();
    t.pass("tests/ui/pin/pass/*.rs");
    t.compile_fail("tests/ui/pin/*.rs");
}
