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
/// Decoding the result (ARMv8-M ARM, B3.2):
///
/// - `CFSR[15:8]` is the BusFault status. `PRECISERR` (bit 9) with
///   `BFARVALID` (bit 15) means `bfar` is the faulting address and `pc` the
///   faulting instruction; `IMPRECISERR` (bit 10) means a buffered write
///   faulted later and `bfar` is meaningless.
/// - `CFSR[7:0]` is MemManage (`mmfar` valid with `MMARVALID`, bit 7);
///   `CFSR[31:16]` is UsageFault.
/// - `HFSR.FORCED` (bit 30) means one of the above escalated, because those
///   handlers are not enabled.
/// - `SFSR`/`SFAR` report a SecureFault; they read as zero from Non-secure.
#[exception]
unsafe fn HardFault(ef: &ExceptionFrame) -> ! {
    cortex_m::interrupt::disable();

    // SAFETY: these are architecturally defined, always-readable System
    // Control Space registers (ARMv8-M ARM, B3.2); reading them has no side
    // effects, and the core is about to park, so nothing else touches them.
    let (cfsr, hfsr, mmfar, bfar, sfsr, sfar) = unsafe {
        (
            core::ptr::read_volatile(0xE000_ED28 as *const u32),
            core::ptr::read_volatile(0xE000_ED2C as *const u32),
            core::ptr::read_volatile(0xE000_ED34 as *const u32),
            core::ptr::read_volatile(0xE000_ED38 as *const u32),
            core::ptr::read_volatile(0xE000_EDE4 as *const u32),
            core::ptr::read_volatile(0xE000_EDE8 as *const u32),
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
        "hardfault: cfsr={=u32:#010x} hfsr={=u32:#010x} mmfar={=u32:#010x} bfar={=u32:#010x} sfsr={=u32:#010x} sfar={=u32:#010x}",
        cfsr,
        hfsr,
        mmfar,
        bfar,
        sfsr,
        sfar
    );
    // SUP-C2 prototype breadcrumb: before `init()` the debug ring's header is not a
    // live ring yet, so record the fault where the AP's HIL trace prints it
    // (word 0 = 0x5EC00BAD, write/read = PC low/high half, flags = CFSR low half).
    // SAFETY: aligned writes into this core's debug-ring window, which nothing
    // else uses until the logger initializes it; the core parks right after.
    unsafe {
        const DBG: usize = 0x2048_4000;
        if core::ptr::read_volatile(DBG as *const u32) != u32::from_be_bytes(*b"CDBG") {
            core::ptr::write_volatile((DBG + 6) as *mut u16, ef.pc() as u16);
            core::ptr::write_volatile((DBG + 8) as *mut u16, (ef.pc() >> 16) as u16);
            core::ptr::write_volatile((DBG + 12) as *mut u16, cfsr as u16);
            core::ptr::write_volatile(DBG as *mut u32, 0x5EC0_0BAD);
        }
    }
    park()
}

/// Sleeps forever with interrupts masked.
fn park() -> ! {
    loop {
        cortex_m::asm::wfi();
    }
}
