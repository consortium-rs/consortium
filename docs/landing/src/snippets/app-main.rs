#[consortium_runtime_app::main]
async fn main() -> Result<(), ConsortiumError> {
    let (_p, c) = init(Config::default())?;
    let mut sensor = Transceiver::connect(c.SENSOR).await?;

    loop {
        // Wakes on the doorbell the manifest names.
        let reading = sensor.recv().await.expect("reading");
        println!("{} m°C", reading.temperature_mdc);
    }
}
