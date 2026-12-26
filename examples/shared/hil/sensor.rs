// SPDX-License-Identifier: Apache-2.0

use embassy_time::Timer;
use melt_pot_shared::SensorReading;

async fn exercise(
    spawner: embassy_executor::Spawner,
    c: Channels,
    after_ring: fn(u32),
) -> Result<(), ConsortiumError> {
    spawner.spawn(consortium_core::log::unwrap!(hil::monitor()));

    #[cfg(feature = "wired")]
    spawner.spawn(consortium_core::log::unwrap!(wired(c.WIRE)));

    hil::connecting();
    let mut sensor = ::consortium_ipc_memory::Transceiver::connect(c.SENSOR)
        .await
        .inspect_err(|e| defmt::error!("HIL M6 FAIL Connect returned {}", e))?;
    hil::connected();

    let mut seq: u32 = 0;
    loop {
        let reading = SensorReading {
            temperature_mdc: simulated_temperature(seq),
            seq,
        };

        // Emit a defmt frame into the CDBG ring (decoded by the CA55).
        defmt::info!(
            "sensor seq={=u32} temp_mdc={=i32}",
            reading.seq,
            reading.temperature_mdc
        );

        // Ignore send errors: if the CA55 hasn't consumed the previous slot yet,
        // skip this sample rather than blocking.
        let sent = sensor.send(&reading).await;
        if matches!(
            sent,
            Err(consortium_core::ipc::ChannelError::Transport(
                consortium_ipc_memory::Error::PeerRestarted
            ))
        ) {
            sensor = consortium_ipc_memory::Transceiver::reconnect(sensor).await?;
            continue;
        }
        after_ring(seq);
        hil::sent(reading.seq, sent.is_ok());

        seq = seq.wrapping_add(1);

        Timer::after_secs(1).await;
    }
}

/// Sine-like walk between 20 °C and 30 °C for demo purposes.
fn simulated_temperature(seq: u32) -> i32 {
    25_000 + ((seq % 20) as i32 - 10) * 500
}
