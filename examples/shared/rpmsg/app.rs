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

use consortium_core::RecvTransport;
#[cfg(not(hil = "memory"))]
use consortium_core::SendTransport;
#[cfg(hil = "memory")]
use consortium_core::TrySendTransport as SendTransport;
use consortium_ipc_memory::Transceiver;
use std::time::{Duration, Instant};
consortium_runtime_app::include_generated!();

fn packet(seq: u64) -> [u8; 495] {
    let mut p = [seq as u8; 495];
    p[..8].copy_from_slice(&seq.to_le_bytes());
    p
}

/// Send one frame, waiting while the transport is full.
#[cfg(not(hil = "memory"))]
async fn send(tx: &mut impl SendTransport, frame: &[u8]) {
    tx.send(frame).await.ok().expect("echo send");
}

/// The memory transport holds one frame per direction and its `send` fails when that
/// slot is still occupied, so yield to the receiver until the peer frees it.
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

async fn exercise(tx: &mut impl SendTransport, rx: &mut impl RecvTransport, seconds: u64) {
    let mut buf = [0; 496];
    let max = if cfg!(hil = "openamp") { 496 } else { 495 };
    for n in [1, 255, max] {
        let p = core::array::from_fn::<_, 496, _>(|i| i as u8);
        send(tx, &p[..n]).await;
        let len = rx.recv(&mut buf).await.ok().expect("echo receive");
        assert_eq!(&buf[..len], &p[..n]);
    }
    let start = Instant::now();
    for seq in 0..100 {
        send(tx, &packet(seq)).await;
        let n = rx.recv(&mut buf).await.ok().unwrap();
        assert_eq!(&buf[..n], packet(seq));
    }
    println!(
        "R1 PASS lengths=1,255,{max} mean_rtt_us={}",
        start.elapsed().as_micros() / 100
    );
    if seconds == 0 {
        return;
    }
    let start = Instant::now();
    let (done, mut finished) = tokio::sync::oneshot::channel();
    let load = async {
        let mut n = 0;
        while start.elapsed() < Duration::from_secs(seconds) {
            send(tx, &packet(n)).await;
            n += 1;
        }
        done.send(n).unwrap();
    };
    let recv = async {
        let mut n = 0;
        let mut total = None;
        while total != Some(n) {
            tokio::select! {
                count=&mut finished, if total.is_none()=>total=Some(count.unwrap()),
                result=rx.recv(&mut buf)=>{
                    let len=result.ok().expect("load receive");
                    assert_eq!(&buf[..len],packet(n),"sequence {n}");
                    n+=1;
                }
            }
        }
        assert!(n > 0);
        println!(
            "R2 PASS packets={n} bytes_per_second_each_direction={}",
            (n as f64 * 495.0 / start.elapsed().as_secs_f64()) as u64
        );
    };
    tokio::join!(load, recv);
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let seconds = std::env::args()
        .nth(1)
        .unwrap_or_default()
        .parse()
        .unwrap_or(0);
    let config = Config::default();
    #[cfg(trace)]
    consortium_runtime_app::init_tracing();
    #[cfg(hil = "debug")]
    let config = {
        consortium_runtime_app::init_tracing();
        Config {
            dbg_console: std::env::var_os("NO_CONSOLE").is_none(),
            ..config
        }
    };
    let (_resources, c) = init(config).unwrap();
    macro_rules! open {
        ($token:expr) => {{
            let (tx, rx) = Transceiver::connect($token).await.unwrap().split();
            (tx.into_parts().0, rx.into_parts().0)
        }};
    }
    let (mut tx, mut rx) = open!(c.ECHO);
    #[cfg(hil = "debug")]
    if std::env::var_os("HIL_PANIC").is_some() {
        tokio::time::sleep(Duration::from_secs(2)).await;
        tx.send(b"panic!").await.unwrap();
        tokio::time::sleep(Duration::from_secs(1)).await;
        return;
    }
    #[cfg(any(hil = "pair", hil = "debug"))]
    {
        let (mut probe, mut replies) = open!(c.PROBE);
        exercise(&mut probe, &mut replies, 0).await;
        if seconds > 0 {
            probe.send(b"pause").await.unwrap();
            let mut buf = [0; 495];
            let n = replies.recv(&mut buf).await.unwrap();
            assert_eq!(&buf[..n], b"paused");
            let stall = async {
                let start = Instant::now();
                let ((), ()) = tokio::join!(
                    async {
                        for n in 0..64 {
                            probe.send(&packet(n)).await.unwrap();
                        }
                    },
                    async {
                        for n in 0..64 {
                            let len = replies.recv(&mut buf).await.unwrap();
                            assert_eq!(&buf[..len], packet(n));
                        }
                    }
                );
                assert!(start.elapsed() >= Duration::from_secs(1));
                println!("R3 PASS resumed");
            };
            tokio::join!(stall, exercise(&mut tx, &mut rx, seconds));
            return;
        }
    }
    exercise(&mut tx, &mut rx, seconds).await;
}
