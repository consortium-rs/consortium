// SPDX-License-Identifier: Apache-2.0

#![no_std]
#![no_main]

#[path = "../../../../shared/fault.rs"]
mod fault;
consortium_runtime_mcu::include_generated!();
#[path = "../../../../shared/mcu_hil.rs"]
mod hil;
include!("../../../../../shared/hil/sensor.rs");

#[consortium_runtime_mcu::main]
async fn main(spawner: embassy_executor::Spawner) -> Result<(), ConsortiumError> {
    let (p, c) = init(Config::default());
    hil::launched();
    evaluate(p.ELE_MU5_MUA);
    exercise(spawner, c, |_| {}).await
}

use consortium_hal_imx9::{self as hal, uid};
hal::bind_interrupts!(struct EleIrqs {
    ELE_MU5_MUA => uid::InterruptHandler;
});

fn evaluate(mailbox: hal::Peri<'static, hal::peripherals::ELE_MU5_MUA>) {
    const BASE: u32 = 0x8830_6000;
    const POLLS: u32 = 5_000_000;
    if cortex_m::peripheral::SCB::dcache_enabled()
        || hal::nvic::is_enabled(hal::Interrupt::ELE_MU5_MUA)
    {
        defmt::error!("HIL D3 FAIL expected D-cache off and IRQ 26 masked");
        return;
    }
    // SAFETY: The UID suite requires a cold boot with mx95frdmrpmsg and a
    // no-map ELE_INFO reservation checked by run.sh. No other code uses
    // this page or MU5's ELE window. DDR has identical CPU and bus addresses.
    let mut reader = match unsafe { uid::Reader::new(mailbox, BASE as *mut u32, BASE) } {
        Ok(reader) => reader,
        Err(e) => {
            defmt::error!("HIL D3 FAIL setup {}", defmt::Debug2Format(&e));
            return;
        }
    };
    defmt::info!("HIL D3 polling ELE MU5");
    let first = match reader.read(POLLS) {
        Ok(id) if uid::uid() == Ok(id) => id,
        Ok(_) => {
            defmt::error!("HIL D3 FAIL cache mismatch");
            return;
        }
        Err(e) => {
            defmt::error!("HIL D3 FAIL poll {}", defmt::Debug2Format(&e));
            return;
        }
    };
    let serial = first.serial();
    if let Ok(s) = core::str::from_utf8(&serial) {
        defmt::info!("HIL D3 PASS uid={=str}", s);
    }
    defmt::info!("HIL D3I arming IRQ 26");
    match reader.read_interrupt(EleIrqs, POLLS) {
        Ok(second) if first == second && !hal::nvic::is_enabled(hal::Interrupt::ELE_MU5_MUA) => {
            defmt::info!("HIL D3I PASS irq=26 entries=1 matching UID")
        }
        Ok(_) => defmt::error!("HIL D3I FAIL UID mismatch or IRQ left enabled"),
        Err(e) => defmt::error!("HIL D3I FAIL {}", defmt::Debug2Format(&e)),
    }
}
