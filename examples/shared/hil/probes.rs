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

//! The MCU side also runs on the host against the real peer and transports.
use consortium_core::{
    Connect, RecvTransport, SendTransport, Split,
    codec::PostcardCodec,
    ipc::{Protocol, Transceiver},
};
use melt_pot_shared::{Command, SensorReading};

pub const MTU: usize = 128;

pub enum Rejection {
    Mismatch(u64, u64),
    Oversize(usize, usize),
    Other,
}

/// Keep one transport throughout. Only take it out of the typed channels
/// after W2, so the deliberately failed negotiation cannot lose the singleton.
pub async fn exercise<P, T>(
    mut link: Transceiver<P, T>,
    fingerprint: u64,
    reunite: impl FnOnce(T::Tx, T::Rx) -> T,
    rejection: impl Fn(T::Error) -> Rejection,
    mut pass: impl FnMut(u8),
) -> Result<(), u8>
where
    P: Protocol<Tx = SensorReading, Rx = Command, Codec = PostcardCodec>,
    T: Split + Connect<Params = u64> + SendTransport + RecvTransport,
    T::Tx: SendTransport,
    T::Rx: RecvTransport,
{
    for seq in 0..16 {
        let command = link.recv().await.map_err(|_| 2)?;
        let temperature_mdc = (seq as i32 - 8) * 1001;
        if command.set_point_mdc != temperature_mdc {
            return Err(2);
        }
        link.send(&SensorReading {
            temperature_mdc,
            seq,
        })
        .await
        .map_err(|_| 2)?;
    }
    pass(2);

    let (tx, rx) = link.split();
    let mut wire = reunite(tx.into_parts().0, rx.into_parts().0);
    match wire.connect(fingerprint).await.map_err(&rejection) {
        Err(Rejection::Mismatch(expected, actual))
            if expected == fingerprint && actual == (fingerprint ^ 1) =>
        {
            pass(1)
        }
        _ => return Err(1),
    }

    // The peer discards our next hello and initiates its own exchange.
    wire.connect(fingerprint).await.map_err(|_| 6)?;
    pass(6);

    let mut buf = [0u8; MTU];
    for len in [0, 1, 7, 8, 9, 63, 64, 127, MTU] {
        let n = wire.recv(&mut buf).await.map_err(|_| 3)?;
        if n != len || buf[..n].iter().enumerate().any(|(i, &v)| v != i as u8) {
            return Err(3);
        }
        wire.send(&buf[..n]).await.map_err(|_| 3)?;
    }
    match wire.send(&[0; MTU + 1]).await.map_err(rejection) {
        Err(Rejection::Oversize(129, MTU)) => pass(3),
        _ => return Err(3),
    }

    // No sleeps or per-frame acknowledgements. Require confirmation of
    // the entire burst before declaring the backpressure test complete.
    for seq in 0..=u8::MAX {
        buf.fill(seq);
        wire.send(&buf).await.map_err(|_| 4)?;
    }
    for stage in [4, 7, 8, 9] {
        if stage == 9 {
            wire.connect(fingerprint).await.map_err(|_| stage)?;
        }
        let n = wire.recv(&mut buf).await.map_err(|_| stage)?;
        if buf[..n] != [stage] {
            return Err(stage);
        }
        wire.send(&[stage]).await.map_err(|_| stage)?;
        // Do not let the board pass if the final reply never reached the peer.
        if stage == 9 {
            let n = wire.recv(&mut buf).await.map_err(|_| stage)?;
            if &buf[..n] != b"done" {
                return Err(stage);
            }
        }
        pass(stage);
    }
    Ok(())
}
