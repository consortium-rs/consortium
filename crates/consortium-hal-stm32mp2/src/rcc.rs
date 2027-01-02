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

//! Live kernel-clock rates and peripheral gates on STM32MP2.
//!
//! The rate reader does not program the clock tree. The platform must keep a
//! driver's kernel clock stable while the driver is in use.

use core::cell::Cell;

use critical_section::Mutex;

use crate::pac::peripherals::rcc::{
    RCC, RCC_PLL4CFGR1, RCC_PLL4CFGR2, RCC_PLL4CFGR3, RCC_PLL4CFGR4,
};

/// An integer clock rate in hertz. Zero represents a stopped or unknown clock.
pub type Hertz = u32;

/// A node in the RCC clock tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Clock {
    Hsi,
    Hse,
    Msi,
    Lsi,
    Lse,
    Audio,
    Spdif,
    /// PLL2–8. PLL3 is absent on MP21. The A35's PLL1 is outside RCC.
    Pll(u8),
    Flexgen(u8),
    LsMcu,
    Apb(u8),
    Dts,
    Rtc,
    RtcHse,
    /// ADC1/ADC12 when false, ADC2/ADC3 when true (depending on the die).
    AdcKernel {
        second: bool,
    },
    /// Timer group 1 (APB1) or 2 (APB2).
    TimerGroup(u8),
    /// ADC root with FLEX46 and LS MCU as parents.
    AdcFirst(Gate),
    /// ADC root with FLEX47, LS MCU, and FLEX46 as parents.
    AdcSecond(Gate),
}

/// Board-specific inputs that cannot be inferred from the RCC registers.
#[derive(Clone, Copy, Debug)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Inputs {
    /// Fitted HSE crystal or bypass rate, or zero when unknown.
    pub hse: Hertz,
    /// Fitted LSE crystal or bypass rate.
    pub lse: Hertz,
    /// External audio input, or zero when unavailable.
    pub audio: Hertz,
    /// Recovered SPDIF clock, or zero when unavailable.
    pub spdif: Hertz,
}

impl Inputs {
    /// Standard 32.768 kHz LSE with no known HSE or audio input.
    pub const DEFAULT: Self = Self {
        hse: 0,
        lse: 32_768,
        audio: 0,
        spdif: 0,
    };
}

impl Default for Inputs {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// An active STM32MP2 PLL's source and programmed divisors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct PllConfig {
    pub source: Clock,
    pub frefdiv: u8,
    pub fbdiv: u16,
    pub frac: u32,
    pub postdiv1: u8,
    pub postdiv2: u8,
}

/// A live view of the RCC registers. Calls read only the selected parent chain.
pub struct Clocks {
    regs: RCC,
    inputs: Inputs,
}

impl Clocks {
    /// Use the built-in non-secure RCC mapping and installed board inputs.
    #[cfg(all(target_arch = "arm", target_os = "none"))]
    pub fn live() -> Self {
        let inputs = critical_section::with(|cs| {
            SNAPSHOT
                .borrow(cs)
                .get()
                .map_or(Inputs::DEFAULT, |s| s.inputs)
        });
        // SAFETY: The selected STM32MP2 chip provides this non-secure RCC mapping.
        unsafe { Self::from_ptr(crate::chip::RCC_BASE as *const u32, inputs) }
    }

    /// Read through a caller-provided RCC mapping.
    ///
    /// # Safety
    ///
    /// The mapping must support aligned volatile 32-bit reads covering the
    /// selected chip's RCC register block for as long as this view is used.
    pub const unsafe fn from_ptr(base: *const u32, inputs: Inputs) -> Self {
        Self {
            // SAFETY: The caller supplies the mapping. This view only reads it.
            regs: unsafe { RCC::from_ptr(base.cast_mut().cast()) },
            inputs,
        }
    }

    fn read(&self, offset: usize) -> u32 {
        // SAFETY: Callers use fixed RCC offsets or generated, validated gate offsets.
        unsafe {
            self.regs
                .as_ptr()
                .cast::<u32>()
                .wrapping_add(offset / 4)
                .read_volatile()
        }
    }

    /// Read a node's current rate, or zero if it is stopped or cannot be resolved.
    pub fn frequency(&self, clock: Clock) -> Hertz {
        match clock {
            Clock::Hsi | Clock::Hse | Clock::Msi | Clock::Lsi | Clock::Lse => {
                self.oscillator(clock)
            }
            Clock::Audio => self.inputs.audio,
            Clock::Spdif => self.inputs.spdif,
            Clock::Pll(pll) => self.pll(pll),
            Clock::Flexgen(channel) => self.flexgen(channel),
            Clock::LsMcu => {
                self.flexgen(0) / (u32::from(self.regs.LSMCUDIVR().read().LSMCUDIV()) + 1)
            }
            Clock::Apb(bus) => match self.apb_div(bus) {
                Some(div) => self.frequency(Clock::LsMcu) >> div,
                None => 0,
            },
            Clock::Dts => match self.regs.DTSCFGR().read().DTSKERSEL() {
                0 => self.frequency(Clock::Hsi),
                1 => self.frequency(Clock::Hse),
                2 => self.frequency(Clock::Msi),
                _ => 0,
            },
            Clock::Rtc => {
                let bdcr = self.regs.BDCR().read();
                if !bdcr.RTCCKEN() {
                    return 0;
                }
                match bdcr.RTCSRC() {
                    1 => self.frequency(Clock::Lse),
                    2 => self.frequency(Clock::Lsi),
                    3 => self.frequency(Clock::RtcHse),
                    _ => 0,
                }
            }
            Clock::RtcHse => {
                self.frequency(Clock::Hse) / (u32::from(self.regs.RTCDIVR().read().RTCDIV()) + 1)
            }
            Clock::TimerGroup(group) => self.timer_group(group),
            Clock::AdcKernel { second } => {
                #[cfg(feature = "stm32mp21x")]
                let mux = if second {
                    self.regs.ADC2CFGR().read().ADC2KERSEL()
                } else {
                    u8::from(self.regs.ADC1CFGR().read().ADC1KERSEL())
                };
                #[cfg(not(feature = "stm32mp21x"))]
                let mux = if second {
                    self.regs.ADC3CFGR().read().ADC3KERSEL()
                } else {
                    u8::from(self.regs.ADC12CFGR().read().ADC12KERSEL())
                };
                self.adc_parent(mux, second)
            }
            Clock::AdcFirst(gate) => self.adc(gate, false),
            Clock::AdcSecond(gate) => self.adc(gate, true),
        }
    }

    // RM0457 and RM0506, RCC "Clock sources" and BDCR, D3DCR, OCRDYR and LSICR.
    fn oscillator(&self, clock: Clock) -> Hertz {
        match clock {
            Clock::Hsi if self.regs.OCRDYR().read().HSIRDY() => 64_000_000,
            Clock::Hse if self.regs.OCRDYR().read().HSERDY() => self.inputs.hse,
            Clock::Lse if self.regs.BDCR().read().LSERDY() => self.inputs.lse,
            #[cfg(feature = "stm32mp21x")]
            Clock::Lsi if self.regs.LSICR().read().LSIRDY() => 32_000,
            #[cfg(not(feature = "stm32mp21x"))]
            Clock::Lsi if self.regs.BDCR().read().LSIRDY() => 32_000,
            #[cfg(feature = "stm32mp21x")]
            Clock::Msi if self.regs.OCRDYR().read().MSIRDY() => 16_000_000,
            #[cfg(not(feature = "stm32mp21x"))]
            Clock::Msi if self.regs.D3DCR().read().MSIRDY() => {
                if self.regs.BDCR().read().MSIFREQSEL() {
                    16_000_000
                } else {
                    4_000_000
                }
            }
            _ => 0,
        }
    }

    // RM0457 §21.4.6, RM0506 RCC "PLL root clocks", MUXSELCFGR and PLLxCFGR1–7.
    // PLL2/3 and PLL4–8 use the same fields at two separate register ranges.
    fn pll_source(&self, pll: u8) -> Option<(usize, Clock)> {
        let (base, mux, mask) = match pll {
            2 => (0x590, 6, 3),
            #[cfg(not(feature = "stm32mp21x"))]
            3 => (0x5b8, 7, 3),
            4..=8 => (0x1360 + usize::from(pll - 4) * 0x28, pll - 4, 7),
            _ => return None,
        };
        let source = match (self.regs.MUXSELCFGR().read().0 >> (mux * 4)) & mask {
            0 => Clock::Hsi,
            1 => Clock::Hse,
            2 => Clock::Msi,
            _ => return None,
        };
        Some((base, source))
    }

    /// Read the live configuration of a locked, enabled PLL with bypass off.
    pub fn pll_config(&self, pll: u8) -> Option<PllConfig> {
        let (base, source) = self.pll_source(pll)?;
        self.read_pll_config(base, source, RCC_PLL4CFGR4(self.read(base + 0xc)))
    }

    fn read_pll_config(
        &self,
        base: usize,
        source: Clock,
        output: RCC_PLL4CFGR4,
    ) -> Option<PllConfig> {
        if output.BYPASS() || !output.FOUTPOSTDIVEN() || !RCC_PLL4CFGR1(self.read(base)).PLLRDY() {
            return None;
        }

        let feedback = RCC_PLL4CFGR2(self.read(base + 4));
        let mode = RCC_PLL4CFGR3(self.read(base + 8));
        Some(PllConfig {
            source,
            frefdiv: feedback.FREFDIV(),
            fbdiv: feedback.FBDIV(),
            frac: if output.DSMEN() && mode.SSCGDIS() {
                mode.FRACIN()
            } else {
                0
            },
            postdiv1: (self.read(base + 0x18) & 7) as u8,
            postdiv2: (self.read(base + 0x1c) & 7) as u8,
        })
    }

    fn pll(&self, pll: u8) -> Hertz {
        let Some((base, source)) = self.pll_source(pll) else {
            return 0;
        };
        let reference = self.oscillator(source);
        let output = RCC_PLL4CFGR4(self.read(base + 0xc));
        if output.BYPASS() {
            return reference;
        }
        let Some(config) = self.read_pll_config(base, source, output) else {
            return 0;
        };
        let multiplier = (u64::from(config.fbdiv) << 24) + u64::from(config.frac);
        let denominator =
            (u64::from(config.frefdiv) * u64::from(config.postdiv1) * u64::from(config.postdiv2))
                << 24;
        u64::from(reference)
            .checked_mul(multiplier)
            .and_then(|numerator| numerator.checked_div(denominator))
            .and_then(|hz| hz.try_into().ok())
            .unwrap_or(0)
    }

    // RM0457 and RM0506, RCC "Root clock generation" (XBARxCFGR, PREDIVxCFGR,
    // FINDIVxCFGR). PREDIV permits only /1, /2, /4 and /1024.
    fn flexgen(&self, channel: u8) -> Hertz {
        if channel >= 64 {
            return 0;
        }
        let channel = usize::from(channel);
        // Both dies have the same layout. The MP21 PAC models these two
        // registers as raw words and MP23/25 use typed register values.
        let xbar = self.read(0x1018 + channel * 4);
        let pre_div = self.read(0x1118 + channel * 4);
        let final_div = self.regs.FINDIVxCFGR(channel).read();
        if xbar & (1 << 6) == 0 || !final_div.FINDIVxEN() {
            return 0;
        }
        let parent = match (xbar & 0xf) as u8 {
            pll @ 0..=4 => Clock::Pll(pll + 4),
            5 | 8 => Clock::Hsi,
            6 | 9 => Clock::Hse,
            7 | 10 => Clock::Msi,
            11 => Clock::Spdif,
            12 => Clock::Audio,
            13 => Clock::Lsi,
            14 => Clock::Lse,
            _ => return 0,
        };
        let pre = match pre_div & 0x3ff {
            div @ (0 | 1 | 3 | 1023) => div + 1,
            _ => return 0,
        };
        self.frequency(parent) / (pre * (u32::from(final_div.FINDIVx()) + 1))
    }

    fn apb_div(&self, bus: u8) -> Option<u8> {
        let div = match bus {
            1 => self.regs.APB1DIVR().read().APB1DIV(),
            2 => self.regs.APB2DIVR().read().APB2DIV(),
            3 => self.regs.APB3DIVR().read().APB3DIV(),
            4 => self.regs.APB4DIVR().read().APB4DIV(),
            _ => return None,
        };
        (div <= 4).then_some(div)
    }

    // RM0457 and RM0506, RCC "Peripheral clock distribution for TIMs".
    fn timer_group(&self, group: u8) -> Hertz {
        let Some(apb) = self.apb_div(group) else {
            return 0;
        };
        let timpre = match group {
            1 => self.regs.TIMG1PRER().read().TIMG1PRE(),
            2 => self.regs.TIMG2PRER().read().TIMG2PRE(),
            _ => return 0,
        };
        self.frequency(Clock::LsMcu) >> apb.saturating_sub(1 + u8::from(timpre))
    }

    // RM0457 ADC12CFGR/ADC3CFGR and RM0506 ADC1CFGR/ADC2CFGR, KERSEL mux.
    fn adc(&self, gate: Gate, second: bool) -> Hertz {
        let mux = (self.read(usize::from(gate.offset)) >> 12) & if second { 3 } else { 1 };
        self.adc_parent(mux as u8, second)
    }

    fn adc_parent(&self, mux: u8, second: bool) -> Hertz {
        let parent = match mux {
            0 => Clock::Flexgen(if second { 47 } else { 46 }),
            1 => Clock::LsMcu,
            2 => Clock::Flexgen(46),
            _ => return 0,
        };
        self.frequency(parent)
    }
}

pub use consortium_hal::ClockCheck;

/// Immutable rates and board inputs for generated platform initialization.
/// Nodes absent from `rates` are read from the live tree on demand.
pub struct Snapshot {
    pub inputs: Inputs,
    pub rates: &'static [(Clock, Hertz)],
}

static SNAPSHOT: Mutex<Cell<Option<&'static Snapshot>>> = Mutex::new(Cell::new(None));

/// Install the clock data once, before constructing drivers.
pub fn install_snapshot(snapshot: &'static Snapshot) {
    critical_section::with(|cs| {
        let slot = SNAPSHOT.borrow(cs);
        assert!(slot.get().is_none(), "RCC snapshot already installed");
        slot.set(Some(snapshot));
    });
}

fn frequency(clock: Clock) -> Hertz {
    let snapshot = critical_section::with(|cs| SNAPSHOT.borrow(cs).get());
    if let Some((_, rate)) = snapshot.and_then(|s| s.rates.iter().find(|(node, _)| *node == clock))
    {
        return *rate;
    }
    #[cfg(all(target_arch = "arm", target_os = "none"))]
    {
        Clocks::live().frequency(clock)
    }
    #[cfg(not(all(target_arch = "arm", target_os = "none")))]
    {
        0
    }
}

pub(crate) trait SealedGate {}

/// A HAL singleton with an RCC gate.
#[allow(private_bounds)]
pub trait Gated: SealedGate {
    const RCC: Gate;
}

/// A HAL singleton with a kernel or bus clock.
pub trait Clocked: Gated {
    /// Kernel or bus clock node used by this singleton.
    const CLOCK: Clock;

    /// The installed rate, or the live rate when the snapshot has no entry.
    fn frequency() -> Hertz {
        frequency(Self::CLOCK)
    }
}

/// The RCC gate shared by all singletons at the same RCC register offset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Gate {
    index: usize,
    offset: u16,
    enable_bit: u8,
    low_power_enable_bit: Option<u8>,
    reset_bit: Option<u8>,
}

impl Gate {
    pub(crate) const fn new(
        index: usize,
        offset: u16,
        enable_bit: u8,
        low_power_enable_bit: Option<u8>,
        reset_bit: Option<u8>,
    ) -> Self {
        Self {
            index,
            offset,
            enable_bit,
            low_power_enable_bit,
            reset_bit,
        }
    }

    /// Index in the chip's gate table, shared by every instance behind this gate.
    pub const fn index(self) -> usize {
        self.index
    }
    pub const fn offset(self) -> u16 {
        self.offset
    }
    pub const fn enable_bit(self) -> u8 {
        self.enable_bit
    }
    pub const fn low_power_enable_bit(self) -> Option<u8> {
        self.low_power_enable_bit
    }
    pub const fn reset_bit(self) -> Option<u8> {
        self.reset_bit
    }
}

macro_rules! impl_gate {
    ($instance:ty, $gate:expr $(, $clock:expr)?) => {
        impl $crate::rcc::SealedGate for $instance {}
        impl $crate::rcc::Gated for $instance {
            const RCC: $crate::rcc::Gate = $gate;
        }
        impl $instance {
            /// RCC gate for this instance.
            pub const RCC: $crate::rcc::Gate = <Self as $crate::rcc::Gated>::RCC;
        }
        $(
            impl $crate::rcc::Clocked for $instance {
                const CLOCK: $crate::rcc::Clock = $clock;
            }
            impl $instance {
                /// Installed or live clock rate, in Hz.
                pub fn frequency() -> $crate::rcc::Hertz {
                    <Self as $crate::rcc::Clocked>::frequency()
                }
            }
        )?
    };
}

pub(crate) use impl_gate;

#[cfg(any(test, all(target_arch = "arm", target_os = "none")))]
mod gates;

#[cfg(all(target_arch = "arm", target_os = "none"))]
pub use gates::{disable, enable, reset};

#[cfg(test)]
mod tests;
