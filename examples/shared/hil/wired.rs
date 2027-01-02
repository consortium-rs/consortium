// Copyright 2026-2027 Ethan Wu
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.
//
// SPDX-License-Identifier: Apache-2.0

use consortium_ipc_memory::{Instance, Peri, Transceiver};
use embassy_time::{Duration, Instant, with_timeout};
use probes::Rejection;

include!("sensor.rs");

#[consortium_runtime_mcu::main]
async fn main(spawner: embassy_executor::Spawner) -> Result<(), ConsortiumError> {
    let (_p, channels) = init(Config::default());
    hil::launched();
    exercise(spawner, channels, |_| {}).await
}

#[embassy_executor::task]
async fn wired(token: Peri<'static, channels::WIRE>) {
    // Give the AP time to start draining the debug ring.
    Timer::after_secs(3).await;
    match with_timeout(Duration::from_secs(30), run(token)).await {
        Ok(Ok(())) => {}
        Ok(Err(stage)) => defmt::error!("HIL W{=u8} FAIL unexpected wire result", stage),
        Err(_) => defmt::error!("HIL wired FAIL 30 s deadline"),
    }
}

async fn run(token: Peri<'static, channels::WIRE>) -> Result<(), u8> {
    let start = Instant::now();
    let link = Transceiver::connect(token).await.map_err(|_| 5)?;
    let delay = start.elapsed().as_millis();
    if delay < 400 {
        return Err(5);
    }
    defmt::info!("HIL W5 PASS staggered startup {=u64} ms", delay);
    let mut since = Instant::now();
    probes::exercise(
        link,
        channels::WIRE::FINGERPRINT,
        |tx, rx| consortium_core::log::unwrap!(channels::WIRE::reunite(tx, rx)),
        |error| match error {
            WireError::SchemaMismatch { expected, actual } => Rejection::Mismatch(expected, actual),
            WireError::PayloadTooLarge { payload_len, mtu } => {
                Rejection::Oversize(payload_len, mtu)
            }
            _ => Rejection::Other,
        },
        |stage| {
            let elapsed = since.elapsed().as_micros();
            defmt::info!("HIL W{=u8} PASS elapsed_us={=u64}", stage, elapsed);
            since = Instant::now();
        },
    )
    .await
}
