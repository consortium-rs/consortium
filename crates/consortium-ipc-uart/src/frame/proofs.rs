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

use super::*;

#[kani::proof]
fn deframer_step() {
    let mut storage: [u8; 32] = kani::any();
    let capacity: usize = kani::any();
    kani::assume(capacity <= storage.len());
    let mut rx = Deframer {
        len: kani::any(),
        overflow: kani::any(),
    };
    // The transport reuses the same accumulator for every push.
    kani::assume(rx.len <= capacity);
    let byte: u8 = kani::any();
    let full = rx.len == capacity;
    let result = rx.push(&mut storage[..capacity], byte);
    assert!(rx.len <= capacity);
    if byte == 0 {
        assert!(rx.len == 0 && !rx.overflow);
    } else if full {
        assert!(rx.overflow);
    }
    if let Push::Frame { len } = result {
        assert!(len > 0 && len <= capacity);
    }
}

// One unconstrained trailer shared by encoder and decoder. Payload equality
// is checked independently, so a CRC collision cannot hide a framing error.
use core::sync::atomic::{AtomicU32, Ordering};
static TRAILER: AtomicU32 = AtomicU32::new(0);

fn symbolic_crc(_: u8, _: &[u8]) -> u32 {
    TRAILER.load(Ordering::Relaxed)
}

#[kani::proof]
#[kani::stub(crc, symbolic_crc)]
#[kani::unwind(9)]
fn arbitrary_decode() {
    TRAILER.store(kani::any(), Ordering::Relaxed);
    let mut wire: [u8; 8] = kani::any();
    let n: usize = kani::any();
    kani::assume(n <= wire.len());
    if let Ok(Body::Data(len) | Body::Control(len)) = decode_frame(&mut wire[..n], kani::any()) {
        assert!(len + FRAME_OVERHEAD <= n);
    }
}

#[kani::proof]
#[kani::stub(crc, symbolic_crc)]
#[kani::unwind(9)]
fn uart_round_trip() {
    const MTU: usize = 2;
    round_trip::<MTU>(&mut [0; inner_len(MTU)], &mut [0; max_frame_len(MTU)], true);
}

// Check the wrapper at a larger bound separately. Below one COBS block,
// a reversible codec with one byte of overhead models the length contract.
// The small proof above still executes the dependency's actual codec.
fn encode_model(source: &[u8], dest: &mut [u8]) -> usize {
    dest[..source.len()].copy_from_slice(source);
    dest[source.len()] = 1;
    source.len() + 1
}

fn decode_model(buf: &mut [u8]) -> Result<usize, cobs::DecodeError> {
    assert!(buf[buf.len() - 1] == 1);
    Ok(buf.len() - 1)
}

#[kani::proof]
#[kani::stub(crc, symbolic_crc)]
#[kani::stub(cobs::encode, encode_model)]
#[kani::stub(cobs::decode_in_place, decode_model)]
fn uart_wrapper_round_trip() {
    const MTU: usize = 32;
    round_trip::<MTU>(
        &mut [0; inner_len(MTU)],
        &mut [0; max_frame_len(MTU)],
        false,
    );
}

fn round_trip<const MTU: usize>(inner: &mut [u8], wire: &mut [u8], check_encoding: bool) {
    TRAILER.store(kani::any(), Ordering::Relaxed);
    let chan: u8 = kani::any();
    let bytes: [u8; MTU] = kani::any();
    let n: usize = kani::any();
    kani::assume(n <= MTU);
    let used = encode_frame(
        chan,
        &bytes[..n],
        &mut inner[..inner_len(n)],
        &mut wire[..max_frame_len(n)],
    );
    assert!(used <= max_frame_len(n));
    assert!(wire[used - 1] == 0);
    let body = &mut wire[..used - 1];
    let i: usize = kani::any();
    if check_encoding && i < body.len() {
        assert!(body[i] != 0);
    }
    assert!(decode_frame(body, chan) == Ok(Body::Data(n)));
    if i < n {
        assert!(body[1 + i] == bytes[i]);
    }
}
