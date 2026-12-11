//! Peripheral clock gates (CCM LPCG) the controller core opens for itself.
//!
//! On i.MX 95 and i.MX 952 the System Manager owns every clock, so this module is inert there
//! ([`lpcg`] is `None` for every peripheral). On i.MX 93 there is no System
//! Manager: Linux's CCM driver owns the gates, and its `clk_disable_unused`
//! closes every one without a kernel consumer at boot. A peripheral the CM33
//! drives is such a gate, and touching it raises a precise BusFault on its first
//! register access — LPIT1's `MCR` write at `0x442F_0008` was the first one seen.
//!
//! Drivers therefore open their gate where they consume the peripheral's
//! singleton: each `Instance` carries its gate as `const LPCG`, looked up here by
//! singleton name, and the constructor calls [`ungate`] before any MMIO.

/// The CCM-relative offset of the LPCG gating peripheral singleton `name`, or
/// `None` when this core need not (or cannot) open one.
///
/// The i.MX 93 offsets are generated into the chip's singleton map
/// (`peripherals/imx93.rs`, `LPCG`) from the chip dump's `clock` records, which
/// `scripts/pac/annotate_chips.py` reads from MCUX's `clock_ip_name_t`; `just
/// pac-test` checks them against Linux's `clk-imx93.c`. Both MU windows of one
/// side share a gate, so MU1 and MU2 name the same offset. An eDMA channel
/// singleton (`DMA3_CH<n>`, `DMA4_CH<n>`) resolves to its controller's gate.
pub const fn lpcg(name: &str) -> Option<u32> {
    #[cfg(all(feature = "mimx93", not(feature = "mimx95")))]
    {
        let name = name.as_bytes();
        let key = gate_key_len(name);
        let table = crate::chip::LPCG;
        let mut i = 0;
        while i < table.len() {
            if prefix_eq(table[i].0.as_bytes(), name, key) {
                return Some(table[i].1);
            }
            i += 1;
        }
        None
    }
    #[cfg(not(all(feature = "mimx93", not(feature = "mimx95"))))]
    {
        let _ = name;
        None
    }
}

/// Opens the LPCG at `offset` (from [`lpcg`]); `None` is a no-op.
///
/// Mirrors Linux's `imx93_clk_gate_do_hardware`: a gate under CPU low-power
/// control (`AUTHEN.CPULPM_EN`) is opened through `LPM_CUR`, any other through
/// `DIRECT.ON`. If this core's domain is not on the gate's `AUTHEN` whitelist
/// the write is ignored, and the peripheral's first access still faults.
pub fn ungate(offset: Option<u32>) {
    #[cfg(all(feature = "mimx93", target_arch = "arm", target_os = "none"))]
    if let Some(offset) = offset {
        open_gate(offset);
    }
    #[cfg(not(all(feature = "mimx93", target_arch = "arm", target_os = "none")))]
    let _ = offset;
}

#[cfg(all(feature = "mimx93", target_arch = "arm", target_os = "none"))]
pub(crate) use gate::{GateState, open_gate};

#[cfg(all(
    feature = "mimx93",
    any(test, all(target_arch = "arm", target_os = "none"))
))]
mod gate {
    /// `CCM_CTRL` base in the CM33's non-secure view (`mimx93_cm33.json`).
    #[cfg(all(target_arch = "arm", target_os = "none"))]
    const CCM_BASE: usize = 0x4445_0000;

    // LPCG register offsets within one gate, from Linux's `clk-gate-93.c`.
    const DIRECT_OFFSET: usize = 0x00;
    const LPM_CUR_OFFSET: usize = 0x1c;
    const AUTHEN_OFFSET: usize = 0x30;
    /// `AUTHEN.CPULPM_EN`: the gate follows `LPM_CUR` rather than `DIRECT`.
    const AUTHEN_CPULPM_EN: u32 = 1 << 2;
    /// `LPM_CUR` setting that keeps the clock on in every CPU mode.
    const LPM_SETTING_ON: u32 = 0x4;
    const LPM_SETTING_MASK: u32 = 0x7;
    /// `DIRECT.ON`.
    const DIRECT_ON: u32 = 1 << 0;

    /// The register and value found before enabling an LPCG.
    pub(crate) struct GateState {
        register: usize,
        previous: u32,
        mask: u32,
    }

    impl GateState {
        pub(crate) fn restore(self) {
            // SAFETY: The claim has just released its last reference to this LPCG.
            unsafe {
                let register = self.register as *mut u32;
                let current = register.read_volatile();
                register.write_volatile((current & !self.mask) | self.previous);
            }
            sync_gate();
        }
    }

    #[cfg(all(target_arch = "arm", target_os = "none"))]
    pub(crate) fn open_gate(offset: u32) -> GateState {
        // SAFETY: Callers supply LPCG offsets from the chip's generated clock table.
        unsafe { open_at(CCM_BASE + offset as usize) }
    }

    unsafe fn open_at(gate: usize) -> GateState {
        // SAFETY: The caller supplied an LPCG base inside the always-clocked CCM.
        let authen = unsafe { ((gate + AUTHEN_OFFSET) as *const u32).read_volatile() };
        let (offset, mask, on) = if authen & AUTHEN_CPULPM_EN != 0 {
            (LPM_CUR_OFFSET, LPM_SETTING_MASK, LPM_SETTING_ON)
        } else {
            (DIRECT_OFFSET, DIRECT_ON, DIRECT_ON)
        };
        let register = (gate + offset) as *mut u32;
        // SAFETY: Both offsets are registers of the supplied LPCG.
        let previous = unsafe { register.read_volatile() };
        // SAFETY: As above. Preserve fields outside the gate control.
        unsafe { register.write_volatile((previous & !mask) | on) };
        sync_gate();
        GateState {
            register: register as usize,
            previous: previous & mask,
            mask,
        }
    }

    fn sync_gate() {
        // The subsequent peripheral access must not overtake a CCM write.
        core::sync::atomic::fence(core::sync::atomic::Ordering::SeqCst);
        // SAFETY: DSB only waits for outstanding memory accesses.
        #[cfg(target_arch = "arm")]
        unsafe {
            core::arch::asm!("dsb sy", options(nostack, preserves_flags));
        }
    }

    #[test]
    fn releasing_a_gate_restores_direct_and_low_power_settings() {
        let mut registers = [0u32; AUTHEN_OFFSET / 4 + 1];
        registers[DIRECT_OFFSET / 4] = 0x10;
        registers[LPM_CUR_OFFSET / 4] = 0x2;
        let base = registers.as_mut_ptr() as usize;

        // SAFETY: The array spans a complete fake LPCG register block.
        let direct = unsafe { open_at(base) };
        assert_eq!(registers[DIRECT_OFFSET / 4], 0x11);
        registers[DIRECT_OFFSET / 4] |= 0x4;
        direct.restore();
        assert_eq!(registers[DIRECT_OFFSET / 4], 0x14);

        registers[AUTHEN_OFFSET / 4] = AUTHEN_CPULPM_EN;
        // SAFETY: The array still backs the fake LPCG.
        let low_power = unsafe { open_at(base) };
        assert_eq!(registers[LPM_CUR_OFFSET / 4], LPM_SETTING_ON);
        low_power.restore();
        assert_eq!(registers[LPM_CUR_OFFSET / 4], 0x2);
    }
}

/// Length of the gate key in singleton `name`: all of it, less a trailing
/// `_CH<n>` (an eDMA channel shares its controller's gate).
#[cfg(all(feature = "mimx93", not(feature = "mimx95")))]
const fn gate_key_len(name: &[u8]) -> usize {
    let mut end = name.len();
    while end > 0 && name[end - 1].is_ascii_digit() {
        end -= 1;
    }
    if end < name.len()
        && end >= 3
        && name[end - 3] == b'_'
        && name[end - 2] == b'C'
        && name[end - 1] == b'H'
    {
        end - 3
    } else {
        name.len()
    }
}

/// Whether `entry` equals the first `len` bytes of `name` (`const`, unlike
/// slice comparison).
#[cfg(all(feature = "mimx93", not(feature = "mimx95")))]
const fn prefix_eq(entry: &[u8], name: &[u8], len: usize) -> bool {
    if entry.len() != len {
        return false;
    }
    let mut i = 0;
    while i < len {
        if entry[i] != name[i] {
            return false;
        }
        i += 1;
    }
    true
}

#[cfg(all(test, feature = "mimx93", not(feature = "mimx95")))]
mod tests {
    use super::*;

    #[test]
    fn bring_up_gates_match_the_vendor_table() {
        assert_eq!(lpcg("LPIT1"), Some(0x8a00));
        assert_eq!(lpcg("MU1_MUB"), Some(0x8500));
        assert_eq!(lpcg("MU2_MUB"), Some(0x8500));
        assert_eq!(lpcg("MU1_MUA"), Some(0x84c0));
    }

    #[test]
    fn driver_gates_match_the_vendor_table() {
        assert_eq!(lpcg("LPUART1"), Some(0x8d00));
        assert_eq!(lpcg("LPI2C8"), Some(0x90c0));
        assert_eq!(lpcg("LPSPI3"), Some(0x9180));
        assert_eq!(lpcg("CAN2"), Some(0x8cc0));
        assert_eq!(lpcg("TPM6"), Some(0x8c40));
        assert_eq!(lpcg("LPTMR2"), Some(0x8ac0));
        assert_eq!(lpcg("GPIO2"), Some(0x88c0));
        assert_eq!(lpcg("ADC1"), Some(0x82c0));
        assert_eq!(lpcg("I3C2"), Some(0x9340));
        assert_eq!(lpcg("WDOG5"), Some(0x8400));
        assert_eq!(lpcg("DMA3_CH0"), Some(0x8540));
        assert_eq!(lpcg("DMA4_CH63"), Some(0x8580));
    }

    /// Every singleton the generated i.MX 93 map binds to a HAL driver must
    /// have a gate, or its constructor's first register access BusFaults.
    #[test]
    fn every_driver_bound_singleton_has_a_gate() {
        let map = include_str!("peripherals/imx93.rs");
        let mut checked = 0;
        for line in map.lines() {
            let Some((_, rest)) = line.trim().split_once("::impl_") else {
                continue;
            };
            let Some((binding, args)) = rest.split_once("!(") else {
                continue;
            };
            if binding == "gpio_pin" {
                continue;
            }
            let name = args.split(',').next().unwrap().trim();
            assert!(lpcg(name).is_some(), "{name} has no LPCG entry");
            checked += 1;
        }
        assert!(checked > 100, "parsed only {checked} bindings");
    }

    #[test]
    fn unlisted_peripherals_have_no_gate() {
        assert_eq!(lpcg("LPIT"), None);
        assert_eq!(lpcg("LPIT10"), None);
        assert_eq!(lpcg("GPIO5"), None);
        // Only a numbered channel resolves through its controller.
        assert_eq!(lpcg("DMA3_CH"), None);
        assert_eq!(lpcg("DMA5_CH0"), None);
    }
}
