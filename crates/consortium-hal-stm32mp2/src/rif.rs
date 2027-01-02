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

//! Live CID filtering for the STM32MP2 resource isolation framework.

#[cfg(any(test, all(target_arch = "arm", target_os = "none")))]
use crate::pac::peripherals::{dma_channel::DMA_Channel, rifsc::RISC};

/// A peripheral protected by a RIFSC RISUP entry.
pub trait Peripheral: sealed::Peripheral {
    /// Index in the RIFSC peripheral table.
    const RIFSC_INDEX: u8;
}

pub(crate) mod sealed {
    pub trait Peripheral {}
}

macro_rules! impl_peripheral {
    ($instance:ident, $index:literal) => {
        impl $crate::rif::sealed::Peripheral for $instance {}
        impl $crate::rif::Peripheral for $instance {
            const RIFSC_INDEX: u8 = $index;
        }
    };
}

pub(crate) use impl_peripheral;

/// The live compartment filter for a peripheral or DMA channel.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum CidFilter {
    /// Compartment filtering is disabled.
    Disabled,
    /// Only the configured static CID can access this resource.
    Static(u8),
    /// Access requires ownership of a hardware semaphore.
    Semaphore,
}

#[cfg(any(test, all(target_arch = "arm", target_os = "none")))]
impl CidFilter {
    fn from_fields(enabled: bool, semaphore: bool, cid: u8) -> Self {
        match (enabled, semaphore) {
            (false, _) => Self::Disabled,
            (true, false) => Self::Static(cid),
            (true, true) => Self::Semaphore,
        }
    }

    fn require(self, cid: u8) -> Result<(), NotOwned> {
        match self {
            Self::Disabled => {
                #[cfg(feature = "defmt")]
                defmt::warn!("RIF compartment filtering is disabled for this resource");
                Ok(())
            }
            Self::Static(owner) if owner == cid => Ok(()),
            Self::Static(_) | Self::Semaphore => Err(NotOwned),
        }
    }
}

/// The resource has no static grant for this core.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct NotOwned;

impl core::fmt::Display for NotOwned {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("resource is not owned by this core")
    }
}

impl core::error::Error for NotOwned {}

/// Read a peripheral's live CID filter through the non-secure RIFSC mapping.
///
/// Returns `None` for indices outside the RISUP table.
#[cfg(all(target_arch = "arm", target_os = "none"))]
pub fn cid_of(index: u8) -> Option<CidFilter> {
    // SAFETY: the selected chip's CMSIS-derived address is the non-secure
    // RIFSC window. The probe only reads the peripheral configuration.
    let regs = unsafe { RISC::from_ptr(crate::chip::RIFSC_BASE as *mut ()) };
    read_cid(regs, index)
}

#[cfg(any(test, all(target_arch = "arm", target_os = "none")))]
fn read_cid(regs: RISC, index: u8) -> Option<CidFilter> {
    if index >= 128 {
        return None;
    }
    let config = regs.PER(index as usize).CIDCFGR().read();
    Some(CidFilter::from_fields(
        config.CFEN(),
        config.SEMEN(),
        config.SCID(),
    ))
}

// STM32MP2 M33 targets have pointer-width CAS. The MP25 CM0+ target does not.
#[cfg(all(target_arch = "arm", target_os = "none"))]
const CORE_CID: u8 = if cfg!(target_has_atomic = "ptr") {
    2
} else {
    3
};

pub(crate) fn require_peripheral<T: Peripheral>() -> Result<(), NotOwned> {
    let index = T::RIFSC_INDEX;
    #[cfg(all(target_arch = "arm", target_os = "none"))]
    {
        cid_of(index).ok_or(NotOwned)?.require(CORE_CID)
    }
    #[cfg(not(all(target_arch = "arm", target_os = "none")))]
    {
        let _ = index;
        Ok(())
    }
}

#[cfg(any(test, all(target_arch = "arm", target_os = "none")))]
pub(crate) fn dma_cid(channel: DMA_Channel) -> CidFilter {
    let config = channel.CCIDCFGR().read();
    CidFilter::from_fields(config.CFEN(), config.SEMEN(), config.SCID())
}

#[cfg(all(target_arch = "arm", target_os = "none"))]
pub(crate) fn require_dma(channel: DMA_Channel) -> Result<(), NotOwned> {
    dma_cid(channel).require(CORE_CID)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_rifsc_index_and_filter() {
        let mut image = [0u32; 0x500 / 4];
        image[(0x100 + 35 * 8) / 4] = 0x21;
        image[(0x100 + 36 * 8) / 4] = 0x71;
        image[(0x100 + 37 * 8) / 4] = 0x23;
        // SAFETY: the test image covers the entire RISUP register array.
        let regs = unsafe { RISC::from_ptr(image.as_mut_ptr().cast()) };
        assert_eq!(read_cid(regs, 34).unwrap().require(2), Ok(()));
        assert_eq!(read_cid(regs, 35).unwrap().require(2), Ok(()));
        assert_eq!(read_cid(regs, 35).unwrap().require(3), Err(NotOwned));
        assert_eq!(read_cid(regs, 36), Some(CidFilter::Static(7)));
        assert_eq!(read_cid(regs, 37).unwrap().require(2), Err(NotOwned));
        assert_eq!(read_cid(regs, 128), None);
    }

    #[test]
    fn checks_dma_channel_cid_at_its_own_register() {
        let mut image = [0u32; 32];
        image[1] = 0x31;
        // SAFETY: the register image is one complete, aligned channel page.
        let channel = unsafe { DMA_Channel::from_ptr(image.as_mut_ptr().cast()) };
        assert_eq!(dma_cid(channel).require(2), Err(NotOwned));
        assert_eq!(dma_cid(channel).require(3), Ok(()));
    }

    #[test]
    fn pac_addresses_the_nested_firewall_registers() {
        use crate::pac::peripherals::{iac::IAC, risab::RISAB, risaf::RISAF};

        let mut image = [0u32; 0x2000 / 4];
        let base = image.as_mut_ptr().cast();
        // SAFETY: the aligned test image covers each modeled register offset.
        let rifsc = unsafe { RISC::from_ptr(base) };
        // SAFETY: the aligned test image covers each modeled register offset.
        let risaf = unsafe { RISAF::from_ptr(base) };
        // SAFETY: the aligned test image covers each modeled register offset.
        let risab = unsafe { RISAB::from_ptr(base) };
        // SAFETY: the aligned test image covers each modeled register offset.
        let iac = unsafe { IAC::from_ptr(base) };
        let offset = |reg: *mut ()| reg as usize - base as usize;
        assert_eq!(offset(rifsc.CR().as_ptr().cast()), 0);
        assert_eq!(offset(rifsc.RIMC().CR().as_ptr().cast()), 0xc00);
        assert_eq!(offset(rifsc.ID().PPSR0().as_ptr().cast()), 0xfb0);
        assert_eq!(offset(risaf.IAR(1).IADDR().as_ptr().cast()), 0x2c);
        assert_eq!(offset(risaf.KEYR(0).as_ptr().cast()), 0x30);
        assert_eq!(offset(risaf.REG(14).BNESTR().as_ptr().cast()), 0x3ec);
        assert_eq!(offset(risab.CID(6).WRCFGR().as_ptr().cast()), 0x8d0);
        assert_eq!(offset(iac.ICR(5).as_ptr().cast()), 0x114);
    }

    #[test]
    fn maps_chip_specific_vendor_indices() {
        use crate::peripherals::{IWDG3, TIM2, UART5};

        assert_eq!(TIM2::RIFSC_INDEX, 1);
        assert_eq!(UART5::RIFSC_INDEX, 35);
        assert_eq!(
            IWDG3::RIFSC_INDEX,
            if cfg!(feature = "stm32mp21x") {
                102
            } else {
                100
            }
        );
    }
}
