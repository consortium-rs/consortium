// SPDX-License-Identifier: Apache-2.0

use core::panic::PanicInfo;
use cortex_m_rt::{ExceptionFrame, exception};

#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    cortex_m::interrupt::disable();
    defmt::error!("panic: {}", defmt::Display2Format(info));
    park()
}

/// Reports the faulting context and the fault status registers into the CDBG
/// ring, then parks the core.
///
/// Decoding the result (ARMv7-M ARM, B3.2.15-B3.2.18):
///
/// - `CFSR[15:8]` is the BusFault status. `PRECISERR` (bit 9) with
///   `BFARVALID` (bit 15) means `bfar` is the faulting address and `pc` the
///   faulting instruction; `IMPRECISERR` (bit 10) means a buffered write
///   faulted later and `bfar` is meaningless.
/// - `CFSR[7:0]` is MemManage (`mmfar` valid with `MMARVALID`, bit 7);
///   `CFSR[31:16]` is UsageFault.
/// - `HFSR.FORCED` (bit 30) means one of the above escalated, because those
///   handlers are not enabled.
///
/// A bus error on the IPC window or the defmt ring (`PRECISERR` with `bfar` in
/// `0x8830_0000..`) means the System Manager config does not grant the M7 that
/// DDR range.
#[exception]
unsafe fn HardFault(ef: &ExceptionFrame) -> ! {
    cortex_m::interrupt::disable();

    // SAFETY: these are architecturally defined, always-readable System
    // Control Space registers (ARMv7-M ARM, B3.2); reading them has no side
    // effects, and the core is about to park, so nothing else touches them.
    let (cfsr, hfsr, mmfar, bfar) = unsafe {
        (
            core::ptr::read_volatile(0xE000_ED28 as *const u32),
            core::ptr::read_volatile(0xE000_ED2C as *const u32),
            core::ptr::read_volatile(0xE000_ED34 as *const u32),
            core::ptr::read_volatile(0xE000_ED38 as *const u32),
        )
    };

    defmt::error!(
        "hardfault: pc={=u32:#010x} lr={=u32:#010x} xpsr={=u32:#010x}",
        ef.pc(),
        ef.lr(),
        ef.xpsr()
    );
    defmt::error!(
        "hardfault: r0={=u32:#010x} r1={=u32:#010x} r2={=u32:#010x} r3={=u32:#010x} r12={=u32:#010x}",
        ef.r0(),
        ef.r1(),
        ef.r2(),
        ef.r3(),
        ef.r12()
    );
    defmt::error!(
        "hardfault: cfsr={=u32:#010x} hfsr={=u32:#010x} mmfar={=u32:#010x} bfar={=u32:#010x}",
        cfsr,
        hfsr,
        mmfar,
        bfar
    );
    park()
}

/// Sleeps forever with interrupts masked.
fn park() -> ! {
    loop {
        cortex_m::asm::wfi();
    }
}
