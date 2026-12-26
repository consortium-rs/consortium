// SPDX-License-Identifier: Apache-2.0

#[embassy_executor::task]
async fn bus(token: consortium_ipc_memory::Peri<'static, channels::BUS>) {
    let mut link =
        consortium_core::log::unwrap!(consortium_ipc_memory::Transceiver::connect(token).await);
    loop {
        let command = melt_pot_shared::Command {
            set_point_mdc: 25_000,
        };
        consortium_core::log::unwrap!(link.send(&command).await);
        let reply = consortium_core::log::unwrap!(link.recv().await);
        defmt::info!(
            "CAN sample {=u32}: {=i32} mC",
            reply.seq,
            reply.temperature_mdc
        );
        embassy_time::Timer::after_secs(1).await;
    }
}
