// SPDX-License-Identifier: Apache-2.0

#[consortium_runtime_mcu::main]
async fn main(_spawner: embassy_executor::Spawner) -> Result<(), ConsortiumError> {
    let (_p, c) = init(Config::default());
    let mut sensor = consortium_ipc_memory::Transceiver::connect(c.SENSOR).await?;
    let mut seq = 0u32;
    loop {
        let reading = melt_pot_shared::SensorReading {
            seq,
            temperature_mdc: 25_000,
        };
        if sensor.send(&reading).await.is_err() {
            defmt::warn!("RPMsg send failed");
        }
        seq = seq.wrapping_add(1);
        embassy_time::Timer::after_secs(1).await;
    }
}
