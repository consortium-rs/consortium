// SPDX-License-Identifier: Apache-2.0

use embassy_time::Timer;
use melt_pot_shared::SensorReading;

async fn publish(
    token: consortium_ipc_memory::Peri<'static, channels::SENSOR>,
) -> Result<(), ConsortiumError> {
    let mut sensor = consortium_ipc_memory::Transceiver::connect(token).await?;
    let mut seq = 0u32;
    loop {
        let reading = SensorReading {
            temperature_mdc: 25_000 + ((seq % 20) as i32 - 10) * 500,
            seq,
        };
        defmt::info!(
            "sensor seq={=u32} temp_mdc={=i32}",
            seq,
            reading.temperature_mdc
        );
        let result = sensor.send(&reading).await;
        if matches!(
            result,
            Err(consortium_core::ipc::ChannelError::Transport(
                consortium_ipc_memory::Error::PeerRestarted
            ))
        ) {
            sensor = consortium_ipc_memory::Transceiver::reconnect(sensor).await?;
            continue;
        }
        if result.is_err() {
            defmt::warn!("sensor send failed");
        }
        seq = seq.wrapping_add(1);
        Timer::after_secs(1).await;
    }
}
