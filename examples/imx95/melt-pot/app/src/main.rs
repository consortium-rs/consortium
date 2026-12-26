// SPDX-License-Identifier: Apache-2.0

consortium_runtime_app::include_generated!();

#[consortium_runtime_app::main]
async fn main() -> Result<(), ConsortiumError> {
    let (_resources, channels) = init(Config::default())?;
    let mut sensor = consortium_ipc_memory::Transceiver::connect(channels.SENSOR).await?;
    let mut context = optee_teec::Context::new().expect("open OP-TEE");
    let uuid = optee_teec::Uuid::parse_str(env!("CONSORTIUM_TEE_UUID")).expect("TA UUID");
    let mut session = context.open_session(uuid).expect("open temperature TA");
    loop {
        let reading = sensor.recv().await.expect("receive sensor reading");
        let ok = melt_pot_imx95_ta::call_check_temperature(&mut session, reading.temperature_mdc)
            .expect("temperature check");
        println!(
            "sample {}: {} m°C, within limits: {ok}",
            reading.seq, reading.temperature_mdc
        );
    }
}
