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

//! Run the external peer over pipes. Only the physical I/O is substituted.
#![cfg(target_os = "linux")]

#[path = "../hil/probes.rs"]
mod probes;

use std::{io, process::Stdio, time::Duration};

use consortium_core::{
    Chan, Connect, Secondary,
    codec::PostcardCodec,
    ipc::{Protocol, Transceiver, fingerprint},
};
use consortium_hal::bus::can::Frame;
use consortium_ipc_can::{
    CanErrorType, CanFrame, CanRx, CanTransport, CanTx,
    embedded_can::{Id, StandardId},
};
use consortium_ipc_uart::UartTransport;
use melt_pot_shared::{Command, SensorReading};
use probes::{MTU, Rejection};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::{ChildStdin, ChildStdout, Command as Process},
};

struct Sensor;

impl Protocol for Sensor {
    type Tx = SensorReading;
    type Rx = Command;
    type Codec = PostcardCodec;
}

// SocketCAN records over pipes. Use the real HAL frame builders and DLCs.
struct Bus<const N: usize, T>(T);

impl<const N: usize, T> CanErrorType for Bus<N, T> {
    type Error = io::Error;
}

impl<const N: usize> CanTx for Bus<N, ChildStdin> {
    type Frame = Frame<N>;
    const MAX_PAYLOAD: usize = N;

    async fn transmit(&mut self, frame: &Self::Frame) -> io::Result<()> {
        let Id::Standard(id) = frame.id() else {
            panic!("standard ID expected")
        };
        let mut packet = [0u8; 72];
        packet[..4].copy_from_slice(&u32::from(id.as_raw()).to_ne_bytes());
        packet[4] = frame.data().len() as u8;
        packet[5] = u8::from(frame.bit_rate_switch());
        packet[8..8 + frame.data().len()].copy_from_slice(frame.data());
        self.0.write_all(&packet[..8 + N]).await
    }
}

impl<const N: usize> CanRx for Bus<N, ChildStdout> {
    type Frame = Frame<N>;

    async fn receive(&mut self) -> io::Result<Self::Frame> {
        let mut packet = [0; 72];
        self.0.read_exact(&mut packet[..8 + N]).await?;
        let id = u32::from_ne_bytes(packet[..4].try_into().unwrap());
        let data = &packet[8..8 + packet[4] as usize];
        Ok(Frame::<N>::build(standard(id as u16), data).unwrap())
    }
}

fn standard(id: u16) -> Id {
    Id::Standard(StandardId::new(id).unwrap())
}

fn buf(size: usize) -> &'static mut [u8] {
    vec![0; size].leak()
}

async fn run<const N: usize>() {
    let mut child = Process::new("python3")
        .current_dir("../../scripts/hil")
        .args([
            "-c",
            r#"
import sys, wired
size = int(sys.argv[1])
read = sys.stdin.buffer.read
out = sys.stdout.buffer
def write(data):
    out.write(data)
    out.flush()
bus = wired.Can(read, write, size == 64) if size else wired.Uart(read, write)
sys.stdout = sys.stderr
wired.exercise(bus)
"#,
            &N.to_string(),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let input = child.stdin.take().unwrap();
    let output = child.stdout.take().unwrap();
    // SAFETY: channel 7 is valid for UART and a local label for CAN.
    let chan = unsafe { Chan::new_unchecked(7) };
    let fp = fingerprint::<Sensor, Secondary>(MTU);
    macro_rules! check {
        ($transport:expr, $reunite:path, $error:ident) => {{
            let mut transport = $transport.unwrap();
            transport.connect(fp).await.unwrap();
            let link =
                Transceiver::<Sensor, _>::split_from(transport, chan, chan, buf(MTU), buf(MTU));
            let mut stages = vec![];
            probes::exercise(
                link,
                fp,
                $reunite,
                |e| match e {
                    $error::SchemaMismatch { expected, actual } => {
                        Rejection::Mismatch(expected, actual)
                    }
                    $error::PayloadTooLarge { payload_len, mtu } => {
                        Rejection::Oversize(payload_len, mtu)
                    }
                    _ => Rejection::Other,
                },
                |id| stages.push(id),
            )
            .await
            .unwrap();
            assert_eq!(stages, [2, 1, 6, 3, 4, 7, 8, 9]);
        }};
    }
    if N == 0 {
        use consortium_ipc_uart::{Error, rx_buf_len, tx_buf_len};
        check!(
            UartTransport::new(
                chan,
                output,
                input,
                buf(rx_buf_len(MTU)),
                buf(tx_buf_len(MTU)),
                MTU
            ),
            UartTransport::reunite,
            Error
        );
    } else {
        use consortium_ipc_can::Error;
        check!(
            CanTransport::new(
                chan,
                standard(0x220),
                standard(0x221),
                Bus::<N, _>(input),
                Bus::<N, _>(output),
                buf(MTU),
                MTU
            ),
            CanTransport::reunite,
            Error
        );
    }
    assert!(child.wait().await.unwrap().success());
}

#[tokio::test]
async fn wired_peer() {
    tokio::time::timeout(Duration::from_secs(20), async {
        run::<0>().await;
        run::<8>().await;
        run::<64>().await;
    })
    .await
    .unwrap();
}
