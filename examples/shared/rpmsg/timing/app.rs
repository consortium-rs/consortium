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

//! Splits an RPMsg or memory transport round trip into firmware time and everything else.

use consortium_core::{RecvTransport, SendTransport};
use consortium_ipc_memory::Transceiver;
use std::time::{Duration, Instant};
consortium_runtime_app::include_generated!();

const FRAMES: u32 = 500;
const MICRO: [&str; 7] = [
    "write 16+495 B as bytes",
    "read 495 B as bytes",
    "write 512 B as words",
    "read 496 B as words",
    "CRC-32 of 495 B",
    "private copy of 495 B",
    "delay(10000), ideal 10000",
];

async fn ask<const N: usize>(
    tx: &mut impl SendTransport,
    rx: &mut impl RecvTransport,
    command: &[u8],
) -> [u32; N] {
    let mut buf = [0; 496];
    tx.send(command).await.ok().expect("send command");
    let len = rx.recv(&mut buf).await.ok().expect("receive reply");
    assert_eq!(len, 4 * N, "reply length");
    core::array::from_fn(|i| u32::from_le_bytes(buf[4 * i..][..4].try_into().unwrap()))
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let (_resources, c) = init(Config::default()).unwrap();
    let (tx, rx) = Transceiver::connect(c.ECHO).await.unwrap().split();
    let (mut tx, mut rx) = (tx.into_parts().0, rx.into_parts().0);
    let mut buf = [0; 496];
    let _: [u32; 6] = ask(&mut tx, &mut rx, b"report").await;
    let mut hz = 0;
    for size in [1, 64, 255, 495] {
        let mut frame = vec![0xC3; size];
        let (mut total, mut min, mut max) = (Duration::ZERO, Duration::MAX, Duration::ZERO);
        for seq in 0..FRAMES {
            frame[0] = seq as u8;
            let start = Instant::now();
            tx.send(&frame).await.expect("echo send");
            let len = rx.recv(&mut buf).await.expect("echo receive");
            let took = start.elapsed();
            assert_eq!(&buf[..len], frame);
            total += took;
            min = min.min(took);
            max = max.max(took);
        }
        let [core, frames, rc, rp, sc, sp] = ask(&mut tx, &mut rx, b"report").await;
        assert!(core > 0, "unknown M33 clock");
        assert_eq!(frames, FRAMES);
        hz = core;
        let per = |cycles: u32| f64::from(cycles) * 1e6 / f64::from(hz) / f64::from(frames);
        let rtt = total.as_secs_f64() * 1e6 / f64::from(frames);
        let (recv, send) = (per(rc), per(sc));
        assert!(recv > 0.0 && send > 0.0, "the cycle counter is not running");
        assert!(recv + send < rtt, "firmware time exceeds the round trip");
        println!(
            "T1 size={size} rtt_us={rtt:.1} min_us={} max_us={} m33_recv_us={recv:.1} \
             m33_send_us={send:.1} other_us={:.1} recv_polls={:.2} send_polls={:.2}",
            min.as_micros(),
            max.as_micros(),
            rtt - recv - send,
            f64::from(rp) / f64::from(frames),
            f64::from(sp) / f64::from(frames),
        );
    }
    let micro: [u32; 7] = ask(&mut tx, &mut rx, b"micro").await;
    for (name, cycles) in MICRO.iter().zip(micro) {
        println!(
            "T2 {name}: cycles={cycles} us={:.1}",
            f64::from(cycles) * 1e6 / f64::from(hz)
        );
    }
    println!("T PASS core_hz={hz}");
}
