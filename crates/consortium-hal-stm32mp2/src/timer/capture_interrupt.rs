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

//! Interrupt support shared by the two capture modes.

use core::{future::poll_fn, marker::PhantomData, task::Poll};

use embassy_sync::waitqueue::AtomicWaker;

use crate::hal::interrupt::typelevel::{Binding, Handler, Interrupt};
use crate::hal::line::Line;

use super::{Channel, Instance, Timer};
use crate::pac::peripherals::timer::TIM;

pub(crate) trait CaptureState {
    fn capture_waker() -> &'static AtomicWaker;
}

/// A timer with a hardware capture/compare interrupt.
#[allow(private_bounds)]
pub trait CaptureInstance: Instance + CaptureState {
    type CaptureInterrupt: Interrupt;
    const CAPTURE_LINE: Line;
    const CAPTURE_CHANNELS: usize;
}

/// Bind this handler to the timer's capture/compare vector, or its global
/// vector on timers with a single interrupt line.
pub struct CaptureInterruptHandler<T: CaptureInstance>(PhantomData<T>);

impl<T: CaptureInstance> Handler<T::CaptureInterrupt> for CaptureInterruptHandler<T> {
    unsafe fn on_interrupt() {
        if mask_pending(T::regs(), T::CAPTURE_CHANNELS) {
            T::capture_waker().wake();
        }
    }
}

fn mask_pending(regs: TIM, channels: usize) -> bool {
    let status = regs.SR().read();
    regs.DIER().modify(|enable| {
        let mut pending = false;
        for channel in 0..channels {
            if enable.CCIE(channel) && status.CCIF(channel) {
                enable.set_CCIE(channel, false);
                pending = true;
            }
        }
        pending
    })
}

pub(super) struct CaptureIrq {
    line: Line,
    regs: TIM,
    channel_count: usize,
}

impl CaptureIrq {
    pub(super) fn new<T: CaptureInstance>(
        timer: &Timer<'_, T>,
        _: impl Binding<T::CaptureInterrupt, CaptureInterruptHandler<T>>,
    ) -> Self {
        let irq = Self {
            line: T::CAPTURE_LINE,
            regs: timer.regs(),
            channel_count: T::CAPTURE_CHANNELS,
        };
        irq.disarm();
        irq
    }

    fn disarm(&self) {
        crate::interrupt::disable_line(self.line);
        self.regs.DIER().modify(|enable| {
            for channel in 0..self.channel_count {
                enable.set_CCIE(channel, false);
            }
        });
    }
}

impl Drop for CaptureIrq {
    fn drop(&mut self) {
        // Also clean up a capture future that was leaked with mem::forget.
        self.disarm();
    }
}

pub(super) async fn wait<T: CaptureInstance, R>(
    irq: &CaptureIrq,
    timer: &mut Timer<'_, T>,
    channels: &[Channel],
    mut read: impl FnMut(&mut Timer<'_, T>) -> Option<R>,
) -> R {
    for channel in channels {
        assert!(
            channel.index() < T::CAPTURE_CHANNELS,
            "timer lacks this capture channel"
        );
    }
    struct Disarm<'a>(&'a CaptureIrq);
    impl Drop for Disarm<'_> {
        fn drop(&mut self) {
            self.0.disarm();
        }
    }

    let _guard = Disarm(irq);
    // SAFETY: CaptureIrq::new took a binding for this line. The guard masks
    // the line on completion or cancellation, while the clock is still held.
    unsafe { crate::interrupt::enable_line(irq.line) };
    poll_fn(|cx| {
        T::capture_waker().register(cx.waker());
        critical_section::with(|_| {
            if let Some(value) = read(timer) {
                return Poll::Ready(value);
            }
            for &channel in channels {
                timer.set_capture_interrupt(channel, true);
            }
            // Any edge arriving after the read asserts the enabled interrupt.
            Poll::Pending
        })
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{interrupt::typelevel, peripherals};

    #[test]
    fn masks_only_enabled_pending_capture_sources() {
        let mut registers = [0u32; 256];
        // SAFETY: the register image covers the TIM block.
        let regs = unsafe { TIM::from_ptr(registers.as_mut_ptr().cast()) };
        regs.DIER().write(|enable| {
            enable.set_UIE(true);
            enable.set_CCIE(0, true);
            enable.set_CCIE(1, true);
        });
        regs.SR().write(|status| {
            status.set_UIF(true);
            status.set_CCIF(0, true);
            status.set_CCIF(2, true);
        });

        assert!(mask_pending(regs, 4));
        assert!(regs.DIER().read().UIE());
        assert!(!regs.DIER().read().CCIE(0));
        assert!(regs.DIER().read().CCIE(1));
        assert!(regs.SR().read().CCIF(0));
        assert!(regs.SR().read().CCIF(2));
        assert!(!mask_pending(regs, 4));
    }

    #[test]
    fn capture_uses_the_dedicated_or_global_vector() {
        fn uses_irq<T: CaptureInstance<CaptureInterrupt = I>, I: Interrupt>() {}
        uses_irq::<peripherals::TIM1, typelevel::TIM1_CC>();
        uses_irq::<peripherals::TIM3, typelevel::TIM3>();
    }
}
