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

//! Philips I²S over an I²S-capable SPI instance with circular DMA.

use embassy_hal_internal::Peri;

use super::{Instance, RxDma, TxDma, Word, abort};
use crate::dma::{
    DmaChannel, DmaNode, MAX_TRANSFER, ReadableRingBuffer, RingError, WritableRingBuffer,
};
use crate::mode::Async;
use crate::pac::peripherals::spi::{SPI, SPI_I2SCFGR};

/// Sample and slot width for each stereo channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum SampleFormat {
    /// 16-bit samples in 16-bit slots, transferred as `u16` words.
    #[default]
    Bits16,
    /// 24-bit samples in 32-bit slots, transferred as `u32` words.
    Bits24,
    /// 32-bit samples in 32-bit slots, transferred as `u32` words.
    Bits32,
}

/// I²S generates its serial clocks or takes them from an external controller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Clock {
    /// Generate CK and WS for the requested stereo sample rate.
    Controller {
        sample_rate: u32,
        /// Also output a master clock at 256 times the sample rate.
        master_clock: bool,
    },
    /// Receive CK and WS from the I²S controller.
    Target,
}

/// Philips I²S stereo format and clock source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Config {
    pub clock: Clock,
    pub format: SampleFormat,
}

/// I²S stream setup error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[non_exhaustive]
pub enum Error {
    Spi(super::ConfigError),
    /// The transfer word does not match the sample format or the ring sizes
    /// do not fit the DMA hardware.
    InvalidBuffer,
    Dma(RingError),
}

/// An exclusive I²S instance. One transmit or receive stream can run at a time.
pub struct I2s<'d, T: Instance> {
    regs: SPI,
    config: Config,
    divider: u16,
    _peri: Peri<'d, T>,
    _claim: crate::claim::Claim,
}

impl<'d, T: Instance> I2s<'d, T> {
    /// Open a platform-assigned I²S instance. Use `pin.ck`, `pin.ws`,
    /// `pin.sdo`, `pin.sdi` and, when generating MCK, `pin.mck` on its SPI
    /// peripheral assignment.
    pub fn new(
        peri: impl crate::IntoAssigned<Assigned = crate::Assigned<'d, T>>,
        config: Config,
    ) -> Result<Self, super::ConfigError>
    where
        T: 'd,
    {
        crate::claim::check::<T>().map_err(super::ConfigError::NotGranted)?;
        let (peri, _) = peri.into_assigned().into_parts();
        // SAFETY: The assignment proves the platform owns and routes this instance.
        unsafe { Self::new_raw(peri, T::frequency(), config) }
    }

    /// Claim an SPI instance for I²S.
    ///
    /// # Safety
    /// Configure the instance's I²S CK, WS and SDO or SDI pins and grant its
    /// clock before calling. Configure MCK when enabling the master clock.
    /// `clock_hz` must be the actual I²S kernel clock.
    pub unsafe fn new_raw(
        peri: Peri<'d, T>,
        clock_hz: u32,
        config: Config,
    ) -> Result<Self, super::ConfigError> {
        let divider = divider(clock_hz, config)?;
        let claim = crate::claim::enable::<T>().map_err(super::ConfigError::NotGranted)?;
        let regs = T::regs();
        if regs.HWCFGR1().read().I2SCFG() == 0 {
            return Err(super::ConfigError::NoI2s);
        }
        abort(regs);
        Ok(Self {
            regs,
            config,
            divider,
            _peri: peri,
            _claim: claim,
        })
    }

    /// Start a circular transmitter, primed with one ring of interleaved
    /// stereo samples.
    ///
    /// # Safety
    /// The buffer and link node must be DMA-reachable and coherent. The
    /// caller must drop the running stream before reusing them.
    pub unsafe fn start_tx<'a, D: TxDma<T>, W: Word>(
        &'a mut self,
        dma: &'a mut DmaChannel<'_, D, Async>,
        buffer: &'a mut [W],
        node: &'a mut DmaNode,
        initial: &[W],
    ) -> Result<Transmitter<'a, W>, Error> {
        self.check_buffer::<W>(buffer.len())?;
        if initial.len() != buffer.len() {
            return Err(Error::InvalidBuffer);
        }
        self.prepare(true);
        // SAFETY: The request matches TXDR. The caller provides DMA memory.
        let mut ring = unsafe {
            dma.write_circular(buffer, self.regs.TXDR().as_ptr().cast(), D::REQUEST, node)
        };
        ring.write_immediate(initial).map_err(Error::Dma)?;
        ring.start();
        self.start(true);
        Ok(Transmitter {
            regs: self.regs,
            ring,
        })
    }

    /// Start a circular receiver of interleaved stereo samples.
    ///
    /// # Safety
    /// The buffer and link node must be DMA-reachable and coherent. The
    /// caller must drop the running stream before reusing them.
    pub unsafe fn start_rx<'a, D: RxDma<T>, W: Word>(
        &'a mut self,
        dma: &'a mut DmaChannel<'_, D, Async>,
        buffer: &'a mut [W],
        node: &'a mut DmaNode,
    ) -> Result<Receiver<'a, W>, Error> {
        self.check_buffer::<W>(buffer.len())?;
        self.prepare(false);
        // SAFETY: The request matches RXDR. The caller provides DMA memory.
        let mut ring = unsafe {
            dma.read_circular(self.regs.RXDR().as_ptr().cast(), buffer, D::REQUEST, node)
        };
        ring.start();
        self.start(false);
        Ok(Receiver {
            regs: self.regs,
            ring,
        })
    }

    fn check_buffer<W: Word>(&self, len: usize) -> Result<(), Error> {
        let bytes = core::mem::size_of::<W>();
        let expected = if self.config.format == SampleFormat::Bits16 {
            2
        } else {
            4
        };
        if bytes != expected || len < 2 || !len.is_multiple_of(2) || len > MAX_TRANSFER / bytes {
            return Err(Error::InvalidBuffer);
        }
        Ok(())
    }

    fn prepare(&self, tx: bool) {
        abort(self.regs);
        self.regs.CR2().write(|w| w.set_TSIZE(0));
        self.regs.CFG1().write(|w| {
            w.set_DSIZE(if self.config.format == SampleFormat::Bits16 {
                15
            } else {
                31
            });
        });
        self.regs.CFG2().write(|w| w.set_AFCNTR(true));
        self.regs
            .I2SCFGR()
            .write_value(register_image(self.config, self.divider, tx));
    }

    fn start(&self, tx: bool) {
        self.regs.CFG1().modify(|w| {
            w.set_TXDMAEN(tx);
            w.set_RXDMAEN(!tx);
        });
        self.regs.CR1().modify(|w| w.set_SPE(true));
        self.regs.CR1().modify(|w| w.set_CSTART(true));
    }
}

impl<T: Instance> Drop for I2s<'_, T> {
    fn drop(&mut self) {
        stop(self.regs);
    }
}

/// Active circular I²S transmission.
pub struct Transmitter<'a, W: Word> {
    regs: SPI,
    ring: WritableRingBuffer<'a, W>,
}

impl<W: Word> Transmitter<'_, W> {
    /// Refill the DMA ring as space becomes available.
    pub async fn write(&mut self, samples: &[W]) -> Result<usize, RingError> {
        self.ring.write_exact(samples).await
    }
}

impl<W: Word> Drop for Transmitter<'_, W> {
    fn drop(&mut self) {
        stop(self.regs);
    }
}

/// Active circular I²S reception.
pub struct Receiver<'a, W: Word> {
    regs: SPI,
    ring: ReadableRingBuffer<'a, W>,
}

impl<W: Word> Receiver<'_, W> {
    /// Read the requested number of samples from the DMA ring.
    pub async fn read(&mut self, samples: &mut [W]) -> Result<usize, RingError> {
        self.ring.read_exact(samples).await
    }
}

impl<W: Word> Drop for Receiver<'_, W> {
    fn drop(&mut self) {
        stop(self.regs);
    }
}

fn stop(regs: SPI) {
    // I²S runs continuously with TSIZE zero. Clear SPE to stop the audio
    // stream, then clear peripheral requests before the DMA ring is dropped.
    regs.CR1().modify(|w| w.set_SPE(false));
    regs.CFG1().modify(|w| {
        w.set_TXDMAEN(false);
        w.set_RXDMAEN(false);
    });
    regs.I2SCFGR().write(|w| w.set_I2SMOD(false));
}

fn divider(clock_hz: u32, config: Config) -> Result<u16, super::ConfigError> {
    let Clock::Controller {
        sample_rate,
        master_clock,
    } = config.clock
    else {
        return Ok(4);
    };
    let clock_ratio = if master_clock {
        256
    } else if config.format == SampleFormat::Bits16 {
        32
    } else {
        64
    };
    let requested = u64::from(sample_rate) * clock_ratio;
    if requested == 0 {
        return Err(super::ConfigError::FrequencyOutOfRange);
    }
    let div = (u64::from(clock_hz) + requested / 2) / requested;
    if !(4..=511).contains(&div) {
        return Err(super::ConfigError::FrequencyOutOfRange);
    }
    Ok(div as u16)
}

fn register_image(config: Config, divider: u16, tx: bool) -> SPI_I2SCFGR {
    let mut value = SPI_I2SCFGR(0);
    let controller = matches!(config.clock, Clock::Controller { .. });
    value.set_I2SMOD(true);
    value.set_I2SCFG(u8::from(!tx) | (u8::from(controller) << 1));
    value.set_DATLEN(match config.format {
        SampleFormat::Bits16 => 0,
        SampleFormat::Bits24 => 1,
        SampleFormat::Bits32 => 2,
    });
    value.set_CHLEN(config.format != SampleFormat::Bits16);
    value.set_I2SDIV((divider / 2) as u8);
    value.set_ODD(!(divider.is_multiple_of(2)));
    value.set_MCKOE(matches!(
        config.clock,
        Clock::Controller {
            master_clock: true,
            ..
        }
    ));
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_48khz_controller_and_target_modes() {
        let config = Config {
            clock: Clock::Controller {
                sample_rate: 48_000,
                master_clock: true,
            },
            format: SampleFormat::Bits24,
        };
        let value = register_image(config, divider(49_152_000, config).unwrap(), true);
        assert!(value.I2SMOD() && value.MCKOE() && value.CHLEN());
        assert_eq!(value.I2SCFG(), 2);
        assert_eq!(value.DATLEN(), 1);
        assert_eq!(value.I2SDIV(), 2);
        assert!(!value.ODD());

        let target = Config {
            clock: Clock::Target,
            format: SampleFormat::Bits16,
        };
        let value = register_image(target, divider(0, target).unwrap(), false);
        assert_eq!(value.I2SCFG(), 1);
        assert!(!value.MCKOE() && !value.CHLEN());
    }
}
