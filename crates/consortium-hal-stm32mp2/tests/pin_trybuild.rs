#![cfg(feature = "stm32mp25x")]

use consortium_hal_stm32mp2::{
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
