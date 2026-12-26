// SPDX-License-Identifier: Apache-2.0
//! HWCHK-E1.5. Internal loopback of classic bursts and 2 Mbit/s CAN FD.

#[cfg(feature = "imx9")]
use consortium_hal_imx9::{self as hal, peripherals::CAN1 as CanInstance};
#[cfg(feature = "stm32mp2")]
use consortium_hal_stm32mp2::{self as hal, peripherals::FDCAN1 as CanInstance};
use embassy_time::{Duration, Timer, with_timeout};
use hal::Assigned;
use hal::can::{self, Can, Config, FdConfig, Filters};
use hal::hal::bus::can::{CanFrame, CanRx, CanTx, Id, StandardId};

#[cfg(feature = "imx9")]
const BURST: usize = 16;
#[cfg(feature = "stm32mp2")]
const BURST: usize = 8;

pub async fn run(mut peri: Assigned<'static, CanInstance>) {
    if let Err(stage) = check(&mut peri).await {
        defmt::error!("HIL E15 FAIL {}", stage);
        return;
    }
    defmt::info!("HIL E15 PASS 1000 classic and 1000 FD frames in order");
}

async fn check(peri: &mut Assigned<'static, CanInstance>) -> Result<(), &'static str> {
    let first = Id::Standard(StandardId::new(0x200).unwrap());
    let earlier_priority = Id::Standard(StandardId::new(0x100).unwrap());
    let rejected = Id::Standard(StandardId::new(0x300).unwrap());
    let mut config = Config::default();
    config.loopback = true;
    config.tx_buffers = 7;
    config.filters = Filters::from_ids(&[first, earlier_priority]).unwrap();

    let classic = Can::new(peri.reborrow(), crate::Irqs, config).map_err(|_| "classic setup")?;
    let (tx, rx) = classic.split();
    burst(tx, rx, [first, earlier_priority, rejected], 8).await?;

    let fd = Can::new_fd(peri.reborrow(), crate::Irqs, config, FdConfig::default())
        .map_err(|_| "FD setup")?;
    let (tx, rx) = fd.split();
    burst(tx, rx, [first, earlier_priority, rejected], 64).await
}

async fn burst<T, R>(mut tx: T, mut rx: R, ids: [Id; 3], len: usize) -> Result<(), &'static str>
where
    T: CanTx<Error = can::Error>,
    R: CanRx<Frame = T::Frame, Error = can::Error>,
{
    let [first, earlier_priority, rejected] = ids;
    for start in (0u16..1000).step_by(BURST) {
        let end = (start + BURST as u16).min(1000);
        let foreign = T::Frame::build(rejected, &[0; 8]).unwrap();
        with_timeout(Duration::from_millis(100), tx.transmit(&foreign))
            .await
            .map_err(|_| "foreign TX timeout")?
            .map_err(|_| "foreign TX error")?;
        for sequence in start..end {
            let id = if sequence % 2 == 0 {
                first
            } else {
                earlier_priority
            };
            let mut data = [0xA5; 64];
            data[..2].copy_from_slice(&sequence.to_le_bytes());
            let frame = T::Frame::build(id, &data[..len]).unwrap();
            with_timeout(Duration::from_millis(100), tx.transmit(&frame))
                .await
                .map_err(|_| "TX timeout")?
                .map_err(|_| "TX error")?;
        }
        // Allow the whole burst to reach the controller before we drain it.
        Timer::after_millis(10).await;
        for sequence in start..end {
            let id = if sequence % 2 == 0 {
                first
            } else {
                earlier_priority
            };
            let frame = with_timeout(Duration::from_millis(100), rx.receive())
                .await
                .map_err(|_| "RX timeout")?
                .map_err(|_| "RX overrun or bus error")?;
            let mut expected = [0xA5; 64];
            expected[..2].copy_from_slice(&sequence.to_le_bytes());
            if frame.id() != id || frame.data() != &expected[..len] {
                defmt::error!("E15 RX mismatch at sequence {=u16}", sequence);
                return Err("acceptance, FIFO order or payload");
            }
        }
    }
    Ok(())
}
