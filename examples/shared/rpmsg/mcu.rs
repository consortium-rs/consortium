// Copyright 2026 Ethan Wu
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

#![no_std]
#![no_main]

use consortium_core::{RecvTransport, SendTransport};
use consortium_ipc_memory::Transceiver;
consortium_runtime_mcu::include_generated!();

#[cfg(not(hil = "debug"))]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    cortex_m::interrupt::disable();
    loop {
        cortex_m::asm::wfi()
    }
}

macro_rules! serve {
    ($token:expr, $marker:ty) => {
        async {
            let link = Transceiver::connect($token).await.unwrap();
            let mut bytes = [0; 496];
            {
                let (tx, rx) = link.split();
                let (mut tx, _tx_buf) = tx.into_parts();
                let (mut rx, _rx_buf) = rx.into_parts();

                loop {
                    loop {
                        let len = match rx.recv(&mut bytes).await {
                            Ok(len) => len,
                            #[cfg(not(hil = "memory"))]
                            Err(consortium_ipc_rpmsg::remote::Error::PeerRestarted) => break,
                            Err(_) => panic!("unexpected receive failure"),
                        };
                        #[cfg(any(hil = "pair", hil = "debug"))]
                        if &bytes[..len] == b"pause" {
                            tx.send(b"paused").await.unwrap();
                            embassy_time::Timer::after_secs(2).await;
                            continue;
                        }
                        #[cfg(hil = "debug")]
                        {
                            if &bytes[..len] == b"panic!" {
                                panic!("HIL RPMsg panic")
                            }
                            defmt::info!("HIL RPMsg echo {=usize}", len);
                        }
                        tx.send(&bytes[..len]).await.unwrap();
                    }
                    #[cfg(not(hil = "memory"))]
                    {
                        let mut channel =
                            consortium_ipc_rpmsg::remote::Channel::reunite(tx, rx).unwrap();
                        consortium_core::Connect::connect(&mut channel, params::<$marker>())
                            .await
                            .unwrap();
                        (tx, rx) = consortium_core::Split::split(channel);
                    }
                }
            }
        }
    };
}
#[cfg(not(hil = "memory"))]
fn params<T: consortium_ipc_memory::Instance>() -> consortium_ipc_rpmsg::Params {
    if cfg!(hil = "tty") {
        consortium_ipc_rpmsg::Params::Foreign
    } else {
        consortium_ipc_rpmsg::Params::Consortium(T::FINGERPRINT)
    }
}

#[consortium_runtime_mcu::main]
async fn main(_spawner: embassy_executor::Spawner) -> Result<(), ConsortiumError> {
    #[cfg(hil = "debug")]
    let (_, channels) = init(Config::default(), _spawner);
    #[cfg(not(hil = "debug"))]
    let (_, channels) = init(Config::default());
    let echo = serve!(channels.ECHO, channels::ECHO);
    #[cfg(any(hil = "pair", hil = "debug"))]
    embassy_futures::join::join(echo, serve!(channels.PROBE, channels::PROBE)).await;
    #[cfg(not(any(hil = "pair", hil = "debug")))]
    echo.await;
    Ok(())
}
