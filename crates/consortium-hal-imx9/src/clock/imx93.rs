// SPDX-License-Identifier: Apache-2.0

//! Read-only CCM clock roots and the parent rates visible to the CM33.

use core::cell::RefCell;

use critical_section::Mutex;

use super::Frequency;
use crate::chip::CLOCK_ROOTS;

const CCM: u32 = 0x4445_0000;
const SYS_PLL: u32 = 0x4448_1100;
const AUDIO_PLL: u32 = 0x4448_1200;
const VIDEO_PLL: u32 = 0x4448_1400;
const OSC: u32 = 24_000_000;
const CCM_ROOT_STRIDE: u32 = 0x80;
const CCM_STAT_OFFSET: u32 = 4;
const CCM_DIV_WIDTH: u32 = 8;
const CCM_MUX_SHIFT: u32 = 8;
const CCM_MUX_MASK: u32 = 3;
const CCM_BUSY_SHIFT: u32 = 28;
const PLL_NUMERATOR: u32 = 0x40;
const PLL_DENOMINATOR: u32 = 0x50;
const PLL_DIV: u32 = 0x60;
const DFS_CTRL: u32 = 0x70;
const DFS_DIV: u32 = 0x80;
const DFS_STRIDE: u32 = 0x20;

pub(crate) struct Root {
    pub(crate) instance: &'static str,
    pub(crate) index: u32,
    pub(crate) parents: [&'static str; 4],
}

impl Frequency {
    const fn hz(hz: u32) -> Self {
        Self::from_hz(hz as u64)
    }

    fn divide(self, div: u32) -> Self {
        let denominator = self.denominator * u64::from(div);
        let (mut x, mut y) = (self.numerator, denominator);
        while y != 0 {
            (x, y) = (y, x % y);
        }
        Self {
            numerator: self.numerator / x,
            denominator: denominator / x,
        }
    }
}

/// A snapshot of the i.MX 93 functional clock roots.
pub struct Clocks {
    rates: [Option<Frequency>; CLOCK_ROOTS.len()],
}

static SNAPSHOT: Mutex<RefCell<Option<Clocks>>> = Mutex::new(RefCell::new(None));

impl Clocks {
    /// Read the board-configured roots through the read-only platform grant.
    pub fn snapshot() -> Self {
        let mut rates = [None; CLOCK_ROOTS.len()];
        for (index, root) in CLOCK_ROOTS.iter().enumerate() {
            rates[index] = CLOCK_ROOTS[..index]
                .iter()
                .position(|entry| entry.index == root.index)
                .map_or_else(|| root_rate(root, read), |first| rates[first]);
        }
        Self { rates }
    }

    /// Install this snapshot for peripheral constructors and the time driver.
    pub fn install(self) {
        critical_section::with(|cs| *SNAPSHOT.borrow_ref_mut(cs) = Some(self));
    }
}

/// Read a driver's named functional clock, preferring the installed snapshot.
pub fn frequency(instance: &str) -> Option<Frequency> {
    let index = CLOCK_ROOTS
        .iter()
        .position(|root| root.instance == instance)?;
    cached_or_live(index)
}

/// Read a CCM clock root by its hardware index, preferring the installed snapshot.
pub fn root_frequency(root: u16) -> Option<Frequency> {
    let index = CLOCK_ROOTS
        .iter()
        .position(|entry| entry.index == u32::from(root))?;
    cached_or_live(index)
}

fn cached_or_live(index: usize) -> Option<Frequency> {
    let cached = critical_section::with(|cs| {
        SNAPSHOT
            .borrow_ref(cs)
            .as_ref()
            .map(|clocks| clocks.rates[index])
    });
    cached.unwrap_or_else(|| root_rate(&CLOCK_ROOTS[index], read))
}

/// Read a live functional clock by its LPCG key, for the platform clock provider.
pub fn live_lpcg_rate(key: u32) -> Option<u64> {
    let mut roots = CLOCK_ROOTS
        .iter()
        .filter(|root| super::lpcg(root.instance) == Some(key));
    let root = roots.next()?;
    // A gate can serve multiple instances, but its rate is ambiguous if they
    // use different roots.
    if roots.any(|other| other.index != root.index) {
        return None;
    }
    Some(root_rate(root, read)?.whole_hz())
}

/// The CM33's own clock root, `m33_root` (CCM root 3, Linux's `clk-imx93.c`), with
/// its `LOW_SPEED_IO_SEL` parents. It feeds no peripheral, so it is not in the
/// generated `CLOCK_ROOTS`.
const M33_ROOT: Root = Root {
    instance: "CM33",
    index: 3,
    parents: [
        "osc_24m",
        "sys_pll_pfd0_div2",
        "sys_pll_pfd1_div2",
        "video_pll",
    ],
};

/// Read the CM33's processor clock live, which SysTick counts (SUP-D5).
pub fn core_frequency() -> Option<Frequency> {
    root_rate(&M33_ROOT, read)
}

fn read(address: u32) -> Option<u32> {
    #[cfg(all(target_arch = "arm", target_os = "none"))]
    {
        // SAFETY: Only CCM and ANATOP clock registers below are read. The
        // generated platform grants these blocks before entering user code.
        Some(unsafe { (address as *const u32).read_volatile() })
    }
    #[cfg(not(all(target_arch = "arm", target_os = "none")))]
    {
        let _ = address;
        None
    }
}

fn root_rate(root: &Root, read: impl Fn(u32) -> Option<u32>) -> Option<Frequency> {
    let address = CCM + root.index * CCM_ROOT_STRIDE;
    // Read the divider only when CCM reports a settled configuration.
    for _ in 0..3 {
        let control = read(address)?;
        if read(address + CCM_STAT_OFFSET)? & (1 << CCM_BUSY_SHIFT) != 0
            || read(address)? != control
        {
            continue;
        }
        // `CLOCK_ROOT.OFF` is a gate, not a rate: Linux's `clk_disable_unused`
        // sets it on every root no Linux driver holds, including every root a
        // CM33 peripheral uses, and the secure stage's clock claim clears it
        // before the driver runs (FRDM-i.MX93, 2026-12-21). Report the rate the
        // root runs at once it is on.
        let mux = ((control >> CCM_MUX_SHIFT) & CCM_MUX_MASK) as usize;
        let divisor = (control & ((1 << CCM_DIV_WIDTH) - 1)) + 1;
        let parent = source_rate(root.parents[mux], &read)?;
        return Some(parent.divide(divisor));
    }
    None
}

/// Read a clock source feeding the CCM roots without using the root snapshot.
pub fn source_frequency(source: &str) -> Option<Frequency> {
    source_rate(source, &read)
}

fn source_rate(source: &str, read: &impl Fn(u32) -> Option<u32>) -> Option<Frequency> {
    match source {
        "osc_24m" => Some(Frequency::hz(OSC)),
        "sys_pll" => pll_rate(SYS_PLL, read),
        "sys_pll_pfd0" => pfd_rate(0, false, read),
        "sys_pll_pfd0_div2" => pfd_rate(0, true, read),
        "sys_pll_pfd1" => pfd_rate(1, false, read),
        "sys_pll_pfd1_div2" => pfd_rate(1, true, read),
        "sys_pll_pfd2" => pfd_rate(2, false, read),
        "sys_pll_pfd2_div2" => pfd_rate(2, true, read),
        "audio_pll" => pll_rate(AUDIO_PLL, read),
        "video_pll" => pll_rate(VIDEO_PLL, read),
        _ => None,
    }
}

fn pll_rate(base: u32, read: &impl Fn(u32) -> Option<u32>) -> Option<Frequency> {
    let control = read(base)?;
    if control & (1 << 2) != 0 {
        return Some(Frequency::hz(OSC));
    }
    let (vco, odiv) = pll_vco(base, read)?;
    Some(vco.divide(odiv))
}

fn pll_vco(base: u32, read: &impl Fn(u32) -> Option<u32>) -> Option<(Frequency, u32)> {
    let mfn = u64::from(read(base + PLL_NUMERATOR)? >> 2);
    let mfd = u64::from(read(base + PLL_DENOMINATOR)? & 0x3fff_ffff);
    let div = read(base + PLL_DIV)?;
    let mfi = u64::from((div >> 16) & 0x1ff);
    let rdiv = ((div >> 13) & 7).max(1);
    let odiv = match div & 0xff {
        0 => 2,
        1 => 3,
        n => n,
    };
    let denominator = mfd.max(1);
    if (mfd == 0 && mfn != 0) || mfi == 0 {
        return None;
    }
    let numerator = u64::from(OSC).checked_mul(mfi * denominator + mfn)?;
    Some((
        Frequency {
            numerator,
            denominator,
        }
        .divide(rdiv),
        odiv,
    ))
}

fn pfd_rate(output: u32, div2: bool, read: &impl Fn(u32) -> Option<u32>) -> Option<Frequency> {
    let offset = output * DFS_STRIDE;
    let control = read(SYS_PLL + DFS_CTRL + offset)?;
    let output_enable = if div2 { 1 << 29 } else { 1 << 30 };
    if control & (1 << 31) == 0 || control & output_enable == 0 || control & (1 << 23) != 0 {
        return None;
    }
    let divider = read(SYS_PLL + DFS_DIV + offset)?;
    // MCUX DFS clock = VCO / (MFI + MFN/5). The wrapper adjusts the
    // reserved encodings before applying the divider.
    let mut mfi = (divider >> 8) & 0xff;
    let mut mfn = divider & 7;
    if mfi < 2 {
        mfi += 2;
    }
    if mfn > 4 {
        mfi = (mfi + 1).min(255);
        mfn = 0;
    }
    let post_divider = if div2 { 2 } else { 1 };
    let (vco, _) = pll_vco(SYS_PLL, read)?;
    let scaled = vco.divide((5 * mfi + mfn) * post_divider);
    let rate = Frequency {
        numerator: scaled.numerator.checked_mul(5)?,
        denominator: scaled.denominator,
    }
    .divide(1);
    (read(SYS_PLL + DFS_CTRL + offset)? == control).then_some(rate)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root(instance: &str) -> &'static Root {
        CLOCK_ROOTS
            .iter()
            .find(|root| root.instance == instance)
            .unwrap()
    }

    #[test]
    fn lpit_uses_bus_aon_and_keeps_the_fraction() {
        let rate = root_rate(root("LPIT1"), |address| match address {
            0x4445_0300 => Some(0x202),
            0x4445_0304 => Some(0),
            // 24 MHz × (166 + 2/3) / 5 = 800 MHz, divided by two and then three.
            0x4448_1140 => Some(2 << 2),
            0x4448_1150 => Some(3),
            0x4448_1160 => Some((166 << 16) | (1 << 13)),
            0x4448_1190 => Some((1 << 31) | (1 << 29)),
            0x4448_11a0 => Some(5 << 8),
            _ => None,
        });
        assert_eq!(
            rate,
            Some(Frequency {
                numerator: 400_000_000,
                denominator: 3
            })
        );
    }

    #[test]
    fn pll_and_root_dividers_match_fractional_ccm_encoding() {
        let rate = root_rate(root("TPM2"), |address| match address {
            0x4445_0880 => Some(0x201),
            0x4445_0884 | AUDIO_PLL => Some(0),
            0x4448_1240 => Some(1 << 2),
            0x4448_1250 => Some(3),
            0x4448_1260 => Some((24 << 16) | (1 << 13) | 2),
            _ => None,
        });
        assert_eq!(rate.map(Frequency::whole_hz), Some(146_000_000));
    }

    /// Linux leaves the CM33's roots `OFF`; the rate is the one they run at once
    /// the secure stage's claim turns them on (FRDM-i.MX93, 2026-12-21).
    #[test]
    fn an_off_root_reports_its_configured_rate() {
        let rate = root_rate(root("LPI2C2"), |address| {
            Some(if address == CCM + 34 * 0x80 {
                1 << 24
            } else {
                0
            })
        });
        assert_eq!(rate.map(Frequency::whole_hz), Some(24_000_000));
    }

    #[test]
    fn busy_or_external_root_cannot_be_read() {
        assert!(root_rate(root("LPIT1"), |_| Some(1 << 28)).is_none());
        assert!(
            root_rate(root("TPM2"), |address| Some(if address == CCM + 0x880 {
                0x300
            } else {
                0
            }))
            .is_none()
        );
    }
}
