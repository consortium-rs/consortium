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

#![no_std]
#![no_main]

use consortium_core::RecvTransport;
#[cfg(not(hil = "memory"))]
use consortium_core::SendTransport;
#[cfg(hil = "memory")]
use consortium_core::TrySendTransport as SendTransport;
use consortium_ipc_memory::Transceiver;
consortium_runtime_mcu::include_generated!();

/// Reports panics and hard faults in the i.MX 93 debug ring.
#[cfg(trace)]
#[path = "../../imx93/shared/fault.rs"]
mod fault;

#[cfg(not(any(hil = "debug", trace)))]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    cortex_m::interrupt::disable();
    loop {
        cortex_m::asm::wfi()
    }
}

#[cfg(not(hil = "memory"))]
async fn send(tx: &mut impl SendTransport, frame: &[u8]) {
    tx.send(frame).await.ok().unwrap();
}

/// The memory transport holds one frame per direction, so wait for the peer to free it.
#[cfg(hil = "memory")]
async fn send(tx: &mut impl SendTransport, frame: &[u8]) {
    loop {
        match tx.try_send(frame) {
            Ok(()) => return,
            Err(consortium_core::TryError::WouldBlock) => consortium_core::wait::yield_now().await,
            Err(consortium_core::TryError::Fail(_)) => panic!("echo send"),
        }
    }
}

/// What this side of the link sees: the vdev that Linux negotiated, and MU1 side A.
#[cfg(trace)]
#[embassy_executor::task]
async fn report() {
    loop {
        match __rpmsg_secure_driver() {
            Some(d) => defmt::info!(
                "HIL vdev features={=u32:#x} rings={=u32:#010x},{=u32:#010x}",
                d.features,
                d.rings[0],
                d.rings[1]
            ),
            None => defmt::info!("HIL vdev waiting for DRIVER_OK"),
        }
        // SAFETY: aligned reads of MU1_MUA TCR, TSR, RCR and RSR, which `init`
        // clocked. None of them has a read side effect.
        let [tcr, tsr, rcr, rsr] = [0x120, 0x124, 0x128, 0x12C]
            .map(|offset| unsafe { ((0x4422_0000 + offset) as *const u32).read_volatile() });
        defmt::info!(
            "HIL MU1_A tcr={=u32:#x} tsr={=u32:#x} rcr={=u32:#x} rsr={=u32:#x}",
            tcr,
            tsr,
            rcr,
            rsr
        );
        embassy_time::Timer::after_secs(5).await;
    }
}

macro_rules! serve {
    ($token:expr, $marker:ty) => {
        async {
            let link = Transceiver::connect($token).await.unwrap();
            #[cfg(trace)]
            defmt::info!("HIL {=str} linked", stringify!($token));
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
                        send(&mut tx, &bytes[..len]).await;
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
    #[cfg(trace)]
    _spawner.spawn(report().unwrap());
    let echo = serve!(channels.ECHO, channels::ECHO);
    #[cfg(any(hil = "pair", hil = "debug"))]
    embassy_futures::join::join(echo, serve!(channels.PROBE, channels::PROBE)).await;
    #[cfg(not(any(hil = "pair", hil = "debug")))]
    echo.await;
    Ok(())
}
