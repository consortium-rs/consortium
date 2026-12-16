// SPDX-License-Identifier: Apache-2.0

//! Clock-tree settings and electrical limits used by manifest validation.

/// The fixed parent and allowed effective division for an STM32MP2 divider.
/// Timer group division includes the multiplier selected by TIMGxPRE.
pub fn stm32_divider(name: &str) -> Option<(&'static str, u32)> {
    Some(match name {
        "ck_rtc_hse" => ("hse", 64),
        "icn_ls_mcu" => ("ck_flexgen_00", 2),
        "icn_apb1" | "icn_apb2" | "icn_apb3" | "icn_apb4" => ("icn_ls_mcu", 16),
        _ => return None,
    })
}

/// The APB bus whose divider sets an STM32MP2 timer group's kernel clock.
///
/// A timer group is not a divider: with `TIMGxPRE` at its reset value 0 it
/// runs at `ck_icn_ls_mcu` while `APBxDIV` divides by 1 or 2, and at twice
/// the APB clock otherwise; with `TIMGxPRE` = 1 the threshold is 4 and the
/// factor 4 (RM0457 Rev. 5, 21.8.65 and 21.8.66).
pub fn stm32_timer_group(name: &str) -> Option<&'static str> {
    Some(match name {
        "timg1" => "icn_apb1",
        "timg2" => "icn_apb2",
        _ => return None,
    })
}

/// A timer group's multiple of its APB clock, for an `APBxDIV` division
/// `apb_div` and the `TIMGxPRE` bit.
pub fn stm32_timer_group_mul(apb_div: u32, timgpre: bool) -> u32 {
    apb_div.min(if timgpre { 4 } else { 2 })
}

pub const STM32_FLEXGEN_SOURCES: &[&str] = &[
    "pll4", "pll5", "pll6", "pll7", "pll8", "hsi", "hse", "msi", "spdif", "audio", "lsi", "lse",
];

/// Datasheet electrical characteristics (DS14556, DS14634, DS14284).
pub struct Stm32PllLimits {
    pub input: std::ops::RangeInclusive<u32>,
    pub pfd: std::ops::RangeInclusive<u32>,
    pub vco: std::ops::RangeInclusive<u32>,
}

pub fn stm32_pll_limits(fractional: bool) -> Stm32PllLimits {
    let min = if fractional { 10_000_000 } else { 5_000_000 };
    Stm32PllLimits {
        input: min..=64_000_000,
        pfd: min..=50_000_000,
        vco: 800_000_000..=3_200_000_000,
    }
}

/// Run-mode kernel output ceilings. RM0457 Table 133.
/// MP21 uses the same ceilings for the common ADC, CAN, timer, and DTS nodes.
pub fn stm32_node_max(die: &str, name: &str) -> Option<u32> {
    let common = match name {
        "timg1" | "timg2" => 200,
        "ck_ker_dts" => 64,
        "ck_ker_rtc" => return Some(3_999_999),
        "ck_ker_fdcan" | "ck_ker_adc1" | "ck_ker_adc2" | "ck_ker_adc12" | "ck_ker_adc3" => 133,
        _ => 0,
    };
    let mhz = if common != 0 {
        common
    } else if die.eq_ignore_ascii_case("stm32mp21") {
        return None;
    } else {
        match name.strip_prefix("ck_flexgen_")?.parse::<u8>().ok()? {
            7..=9 | 13..=14 | 20..=22 | 40..=41 => 100,
            10 | 15 | 17..=19 | 23..=26 | 36..=39 | 42 | 46..=49 => 133,
            11..=12 | 16 | 44 | 50..=53 | 56 => 200,
            27 => 314,
            28 | 31..=32 => 27,
            29 => 333,
            30 => 20,
            33 | 35 | 43 => 64,
            34 => 25,
            45 | 63 => 400,
            54..=55 => 125,
            57..=58 => 24,
            59 => 600,
            60 => 50,
            61 => 160,
            _ => return None,
        }
    };
    Some(mhz * 1_000_000)
}

#[cfg(test)]
mod tests {
    use super::stm32_timer_group_mul;

    /// RM0457 Rev. 5, 21.8.65: with `TIMGxPRE` = 0 the timers run at
    /// ck_icn_ls_mcu for an APB division of 1 or 2, else at twice the APB
    /// clock; with `TIMGxPRE` = 1 the threshold is 4 and the factor 4.
    #[test]
    fn timer_group_follows_the_rm() {
        let ls_mcu = 200_000_000;
        for (apb_div, timgpre, expected) in [
            (1, false, 200_000_000),
            (2, false, 200_000_000),
            (4, false, 100_000_000),
            (16, false, 25_000_000),
            (4, true, 200_000_000),
            (8, true, 100_000_000),
        ] {
            let apb = ls_mcu / apb_div;
            assert_eq!(apb * stm32_timer_group_mul(apb_div, timgpre), expected);
        }
    }
}
