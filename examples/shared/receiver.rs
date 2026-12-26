// SPDX-License-Identifier: Apache-2.0

consortium_runtime_app::include_generated!();

#[consortium_runtime_app::main]
async fn main() -> Result<(), ConsortiumError> {
    let (_resources, channels) = init(Config::default())?;
    let mut sensor = consortium_ipc_memory::Transceiver::connect(channels.SENSOR).await?;
    loop {
        let reading = sensor.recv().await.expect("receive sensor reading");
        println!("sample {}: {} m°C", reading.seq, reading.temperature_mdc);
    }
}
