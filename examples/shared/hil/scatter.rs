// SPDX-License-Identifier: Apache-2.0
//! HWCHK-E1.4. Three descriptor segments gather into one DMA-visible buffer.

#[cfg(feature = "imx9")]
use consortium_hal_imx9::{self as hal, peripherals::DMA3_CH23 as MainChannel};
#[cfg(feature = "stm32mp2")]
use consortium_hal_stm32mp2::{self as hal, peripherals::HPDMA3_Channel0 as MainChannel};

use core::mem::MaybeUninit;
use hal::{
    Assigned,
    dma::{AnyDmaChannel, DmaNode, Priority, ScatterGatherBuilder, TransferOptions},
    mode::Blocking,
};

#[cfg(feature = "imx9")]
const SCRATCH: usize = 0x2048_3C00;
#[cfg(feature = "stm32mp2")]
const SCRATCH: usize = 0x2006_7C00;
#[cfg(feature = "stm32mp2")]
const LP_SCRATCH: usize = 0x200C_7C00;

const EXPECTED: [u32; 9] = [16, 4, 26, 2, 18, 8, 71, 13, 91];

#[repr(C, align(64))]
struct Scratch {
    nodes: [DmaNode; 3],
    source: [[u32; 3]; 3],
    output: [u32; 9],
}

unsafe fn scratch(address: usize) -> &'static mut Scratch {
    // SAFETY: each caller owns the unused tail of its manifest's shared window.
    let memory = unsafe { &mut *(address as *mut MaybeUninit<Scratch>) };
    memory.write(Scratch {
        nodes: [const { DmaNode::new() }; 3],
        source: [[16, 4, 26], [2, 18, 8], [71, 13, 91]],
        output: [0; 9],
    })
}

fn run_list(
    channel: &mut AnyDmaChannel<'_, Blocking>,
    memory: &'static mut Scratch,
) -> Result<(), &'static str> {
    let mut options = TransferOptions::default();
    options.priority = Some(Priority::High);
    channel.set_transfer_options(options);
    let Scratch {
        nodes,
        source,
        output,
    } = memory;
    {
        let mut builder = ScatterGatherBuilder::new(nodes);
        for (src, dst) in source.iter().zip(output.chunks_exact_mut(3)) {
            builder.push(src, dst).map_err(|_| "descriptor segment")?;
        }
        // SAFETY: the manifest reserves this non-cached memory for the firmware
        // and its DMA controller. The transfer remains live until completion.
        let transfer = unsafe { builder.start(channel) }.map_err(|_| "descriptor placement")?;
        transfer.wait_blocking().map_err(|_| "DMA transfer")?;
    }
    if *output != EXPECTED {
        return Err("gathered payload");
    }
    Ok(())
}

fn check_main(peri: Assigned<'static, MainChannel>) -> Result<(), &'static str> {
    let mut channel = AnyDmaChannel::new_blocking(peri).map_err(|_| "DMA claim")?;
    // SAFETY: this is the DMA-visible tail of the sensor channel's memory window.
    run_list(&mut channel, unsafe { scratch(SCRATCH) })
}

#[cfg(feature = "imx9")]
pub fn run(peri: Assigned<'static, MainChannel>) {
    match check_main(peri) {
        Ok(()) => defmt::info!("HIL E14 PASS eDMA three-segment gather"),
        Err(stage) => defmt::error!("HIL E14 FAIL {}", stage),
    }
}

#[cfg(feature = "stm32mp2")]
pub fn run(
    peri: Assigned<'static, MainChannel>,
    lp: Assigned<'static, hal::peripherals::LPDMA_Channel0>,
) {
    let result = check_main(peri).and_then(|()| {
        let mut channel = AnyDmaChannel::new_blocking(lp).map_err(|_| "LPDMA claim")?;
        // SAFETY: the dma_scratch channel reserves this tail in LPSRAM3.
        run_list(&mut channel, unsafe { scratch(LP_SCRATCH) })
    });
    match result {
        Ok(()) => defmt::info!("HIL E14 PASS HPDMA and LPDMA three-segment gathers"),
        Err(stage) => defmt::error!("HIL E14 FAIL {}", stage),
    }
}
