#![cfg(feature = "stm32mp25x")]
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

use consortium_hal_stm32mp2::{
    assign_pins, claim, gpio, peripherals,
    pinctrl::{Mux, PadApplier, PadError, PadId, PinConfig},
};

#[test]
fn assigned_pins_share_the_bank_claim_until_the_last_pin_drops() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering::Relaxed},
    };

    #[derive(Default)]
    struct Calls {
        opens: AtomicUsize,
        closes: AtomicUsize,
    }

    struct Backend(Arc<Calls>);

    impl PadApplier for Backend {
        unsafe fn apply(&mut self, pad: PadId, _: Mux, _: &[PinConfig]) -> Result<(), PadError> {
            match pad.name {
                "PA2" => Err(PadError::Denied(-3)),
                _ => Ok(()),
            }
        }
    }

    impl claim::ClaimBackend for Backend {
        fn clock_enable(&mut self, key: claim::ClockKey) -> Result<(), claim::ClaimError> {
            assert_eq!(key, claim::key(peripherals::GPIOA::RCC));
            self.0.opens.fetch_add(1, Relaxed);
            Ok(())
        }

        fn clock_disable(&mut self, key: claim::ClockKey) -> Result<(), claim::ClaimError> {
            assert_eq!(key, claim::key(peripherals::GPIOA::RCC));
            self.0.closes.fetch_add(1, Relaxed);
            Ok(())
        }
    }

    let calls = Arc::new(Calls::default());
    assert!(claim::install(Box::leak(Box::new(Backend(calls.clone())))).is_ok());
    // SAFETY: Each stand-in pad is stolen once here and owned only by this test.
    let pa0 = unsafe { peripherals::PA0::steal() };
    // SAFETY: As above.
    let pa1 = unsafe { peripherals::PA1::steal() };
    // SAFETY: As above.
    let pa2 = unsafe { peripherals::PA2::steal() };
    // SAFETY: The installed backend performs no MMIO, so no board grant is needed.
    let mut first = unsafe {
        gpio::assign::<gpio::OutputMode, _>(pa0, Default::default(), Default::default(), &[])
    }
    .unwrap();
    // SAFETY: As above.
    let second = unsafe {
        gpio::assign::<gpio::OutputMode, _>(pa1, Default::default(), Default::default(), &[])
    }
    .unwrap();
    // SAFETY: As above; the backend refuses this pad.
    let denied = unsafe {
        gpio::assign::<gpio::OutputMode, _>(pa2, Default::default(), Default::default(), &[])
    };
    assert_eq!(denied.err(), Some(PadError::Denied(-3)));
    assert_eq!(calls.opens.load(Relaxed), 1);
    {
        let borrowed = first.reborrow();
        assert_eq!(borrowed.hardware().polarity, gpio::Polarity::ActiveHigh);
    }
    drop(first);
    assert_eq!(calls.closes.load(Relaxed), 0);
    drop(second);
    assert_eq!(calls.closes.load(Relaxed), 1);
    assert!(claim::take().is_ok());
}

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
    let owner = unsafe { peripherals::USART2::steal() };
    // SAFETY: The test owns this stand-in and the recorder performs no MMIO.
    let tx = unsafe { peripherals::PA4::steal() };
    // SAFETY: The test owns this stand-in and the recorder performs no MMIO.
    let rx = unsafe { peripherals::PA10::steal() };
    let mut recorder = Recorder::default();
    assign_pins!(with &mut recorder, &owner, {
        TX: tx,
        RX: rx => [PinConfig::PullUp],
    })
    .unwrap();
    assert_eq!(recorder.0.len(), 2);
    assert_eq!(recorder.0[0].0.name, "PA4");
    assert_eq!(recorder.0[0].1, Mux::Af(6));
    assert_eq!(recorder.0[0].2, []);
    assert_eq!(recorder.0[1].0.name, "PA10");
    assert_eq!(recorder.0[1].2, [PinConfig::PullUp]);
    let _still_owned = owner;
}

#[test]
fn typed_pin_ownership_and_modes() {
    let t = trybuild::TestCases::new();
    t.pass("tests/ui/pin/pass/*.rs");
    t.compile_fail("tests/ui/pin/*.rs");
}
