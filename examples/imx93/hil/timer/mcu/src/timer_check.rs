// SPDX-License-Identifier: Apache-2.0
//! HWCHK-E1.6. GPIO loopback through the TPM4 quadrature decoder.

use consortium_hal_imx9::Assigned;
use consortium_hal_imx9::gpio::{self, Output, OutputMode};
use consortium_hal_imx9::pac::peripherals::tpm::TPM;
use consortium_hal_imx9::peripherals::TPM4;
use consortium_hal_imx9::timer::{
    CaptureEdge, Channel, InputCapture, InputFilter, OnePulse, Qei, Timer,
};
use embassy_time::Timer as Delay;

/// TPM4 as the CM33 sees it, for diagnostics after a failure.
const TPM4_BASE: usize = 0x424f_0000;

/// Toggle one output and return the capture flags of channels 0 and 1.
async fn edges(tpm: TPM, output: &mut Output<'_>) -> u32 {
    // Write-one-to-clear flags of every channel and the overflow.
    let status = tpm.STATUS().as_ptr().cast::<u32>();
    // SAFETY: the caller holds TPM4 with its clock enabled.
    unsafe { status.write_volatile(0x1ff) };
    output.set_high();
    Delay::after_millis(2).await;
    output.set_low();
    Delay::after_millis(2).await;
    // SAFETY: as above.
    unsafe { status.read_volatile() & 0b11 }
}

pub async fn run(
    timer: Assigned<'static, TPM4>,
    a: gpio::Assigned<'static, OutputMode>,
    b: gpio::Assigned<'static, OutputMode>,
) {
    let mut a = Output::new(a);
    let mut b = Output::new(b);
    let Ok(timer) = Timer::new(timer) else {
        defmt::error!("HIL E16 FAIL TPM4 claim");
        return;
    };
    let qei = Qei::new(timer, u32::MAX, InputFilter::NONE);
    let start = qei.count();
    a.set_high();
    Delay::after_millis(2).await;
    b.set_high();
    Delay::after_millis(2).await;
    a.set_low();
    Delay::after_millis(2).await;
    b.set_low();
    Delay::after_millis(2).await;
    let delta = qei.count().wrapping_sub(start) as i32;
    if delta.unsigned_abs() != 4 {
        // SAFETY: `qei` holds TPM4 with its clock enabled until the end of this block.
        let tpm = unsafe { TPM::from_ptr(TPM4_BASE as *mut ()) };
        defmt::error!(
            "E16 SC={=u32:#x} QDCTRL={=u32:#x} CNT={=u32:#x}",
            tpm.SC().read().0,
            tpm.QDCTRL().read().0,
            tpm.CNT().read().0
        );
        // Without the decoder, each phase must raise only its own channel's flag.
        // A missing flag points at the jumper, pad or GPIO, not the decoder.
        let mut capture = InputCapture::new(qei.free());
        capture.configure_channel(Channel::Ch0, CaptureEdge::Both);
        capture.configure_channel(Channel::Ch1, CaptureEdge::Both);
        let phase_a = edges(tpm, &mut a).await;
        let phase_b = edges(tpm, &mut b).await;
        defmt::error!(
            "E16 capture flags: phase A={=u32:#x} (expect 0x1), phase B={=u32:#x} (expect 0x2)",
            phase_a,
            phase_b
        );
        defmt::error!("HIL E16 FAIL quadrature delta={=i32}", delta);
        return;
    }

    let timer = qei.free();
    let ticks_per_ms = timer.clock_hz() / 1_000;
    let mut pulse = OnePulse::new(timer, 0, Channel::Ch2, ticks_per_ms, ticks_per_ms);
    pulse.trigger();
    Delay::after_millis(10).await;
    if !pulse.is_complete() {
        defmt::error!("HIL E16 FAIL one-pulse overflow missing");
        return;
    }
    defmt::info!("HIL E16 PASS quadrature and one-pulse overflow");
}
