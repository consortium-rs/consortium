// SPDX-License-Identifier: Apache-2.0

// These links use an off-board peer. Keep the Linux sensor stream independent.
#[embassy_executor::task]
async fn serial(token: consortium_ipc_memory::Peri<'static, channels::SERIAL>) {
    let mut link =
        consortium_core::log::unwrap!(consortium_ipc_memory::Transceiver::connect(token).await);
    let mut seq = 0u32;
    loop {
        let command = consortium_core::log::unwrap!(link.recv().await);
        let reply = melt_pot_shared::SensorReading {
            temperature_mdc: command.set_point_mdc,
            seq,
        };
        consortium_core::log::unwrap!(link.send(&reply).await);
        seq = seq.wrapping_add(1);
    }
}
