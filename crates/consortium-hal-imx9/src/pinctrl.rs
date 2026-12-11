//! Apply generated pin routes without taking ownership of the peripheral.

pub use consortium_hal::pinctrl::{
    AssignError, Mux, Pad, PadApplier, PadError, PadId, PinConfig, PinFor, Speed, assign_with,
};

use crate::{Peri, PeripheralType};

/// Assign peripheral signal pins. Each pad is consumed.
///
/// Pass `with &mut applier,` before the owner to use an explicit backend.
#[macro_export]
macro_rules! assign_pins {
    ($($pins:tt)*) => {{
        use $crate as __chip;
        $crate::hal::__assign_pins!(__chip; $($pins)*)
    }};
}

/// Translate a portable GPIO speed grade to IOMUXC slew and drive settings.
/// A board-specific drive strength can follow these settings as an override.
pub const fn speed(grade: Speed) -> [PinConfig; 2] {
    let (slew, drive) = match grade {
        Speed::Low => (if cfg!(feature = "mimx93") { 0 } else { 2 }, 1),
        Speed::Medium => (if cfg!(feature = "mimx93") { 1 } else { 2 }, 2),
        Speed::High => (if cfg!(feature = "mimx952") { 3 } else { 2 }, 4),
        Speed::VeryHigh => (3, 4),
    };
    [PinConfig::SlewRate(slew), PinConfig::DriveStrength(drive)]
}

/// Apply a typed route through the installed claim backend, or the chip's fallback.
pub fn assign<T: PeripheralType, S, P: PinFor<T, S>>(
    _owner: &Peri<'_, T>,
    _pad: Peri<'static, P>,
    config: &[PinConfig],
) -> Result<(), PadError> {
    // SAFETY: The consumed pad owns this identity and PinFor supplies its route.
    unsafe { apply(P::ID, P::MUX, config) }
}

/// Apply a route through the installed claim backend, or the chip's fallback.
///
/// # Safety
///
/// The caller owns the pad, and `mux` describes a valid route for it.
pub(crate) unsafe fn apply(pad: PadId, mux: Mux, config: &[PinConfig]) -> Result<(), PadError> {
    // SAFETY: Forwarded from the caller.
    unsafe { crate::claim::apply_pad(pad, mux, config) }
}

/// Apply a route through the CM33's secure IOMUXC alias.
///
/// # Safety
///
/// As for [`apply`], and the core must be running secure.
#[cfg(feature = "mimx93")]
pub(crate) unsafe fn apply_registers(
    pad: PadId,
    mux: Mux,
    config: &[PinConfig],
) -> Result<(), PadError> {
    let mut registers = Registers(0x543c_0000 as *mut u32);
    // SAFETY: The caller owns the pad; this is the CM33 secure IOMUXC alias.
    unsafe { registers.apply(pad, mux, config) }
}

#[cfg(any(feature = "mimx93", test))]
struct Registers(*mut u32);

#[cfg(any(feature = "mimx93", test))]
impl PadApplier for Registers {
    unsafe fn apply(
        &mut self,
        _pad: PadId,
        route: Mux,
        configs: &[PinConfig],
    ) -> Result<(), PadError> {
        let Mux::Iomuxc {
            mux,
            mode,
            input,
            config,
            sion,
        } = route
        else {
            return Err(PadError::UnsupportedMux);
        };
        let (mask, value) = pad_bits(configs)?;
        let register = |offset| self.0.wrapping_byte_add(usize::from(offset));
        if mask != 0 {
            let pad_ctl = register(config);
            // SAFETY: The generated offset identifies this pad's control register.
            let current = unsafe { pad_ctl.read_volatile() };
            // SAFETY: The caller owns this pad and its pad-control register.
            unsafe { pad_ctl.write_volatile((current & !mask) | value) };
        }
        if let Some((offset, daisy)) = input {
            // SAFETY: The generated route supplies the peripheral's input-select register.
            unsafe { register(offset).write_volatile(u32::from(daisy)) };
        }
        // SAFETY: The generated offset identifies the owned pad's mux register.
        unsafe { register(mux).write_volatile(u32::from(mode) | (u32::from(sion) << 4)) };
        Ok(())
    }
}

#[cfg(any(feature = "mimx93", test))]
fn pad_bits(config: &[PinConfig]) -> Result<(u32, u32), PadError> {
    let mut mask = 0;
    let mut value = 0;
    for &setting in config {
        let (field, bits) = match setting {
            PinConfig::BiasDisable => (0x600, 0),
            PinConfig::PullUp => (0x600, 0x200),
            PinConfig::PullDown => (0x600, 0x400),
            PinConfig::PushPull => (0x800, 0),
            PinConfig::OpenDrain => (0x800, 0x800),
            PinConfig::DriveStrength(strength @ 1..=6) => (0x7e, ((1 << strength) - 1) << 1),
            PinConfig::SlewRate(rate @ 0..=3) => (0x180, rate << 7),
            PinConfig::InputSchmitt(enabled) => (0x1000, u32::from(enabled) << 12),
            _ => return Err(PadError::UnsupportedConfig(setting)),
        };
        mask |= field;
        value = (value & !field) | bits;
    }
    Ok((mask, value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_mux_sion_daisy_and_pad_control() {
        let mut words = [0u32, 0, 0x8000_0600];
        let mut registers = Registers(words.as_mut_ptr());
        let route = Mux::Iomuxc {
            mux: 0,
            mode: 3,
            input: Some((4, 2)),
            config: 8,
            sion: true,
        };
        // SAFETY: All offsets are inside the test block, which is exclusively owned.
        unsafe {
            registers.apply(
                PadId {
                    name: "TEST",
                    bank: None,
                },
                route,
                &[
                    PinConfig::PullUp,
                    PinConfig::DriveStrength(4),
                    PinConfig::SlewRate(2),
                    PinConfig::OpenDrain,
                ],
            )
        }
        .unwrap();
        assert_eq!(words, [0x13, 2, 0x8000_0b1e]);
    }
}
