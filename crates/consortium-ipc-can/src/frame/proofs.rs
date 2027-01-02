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

fn valid(state: State, mtu: usize) -> bool {
    match state {
        State::Idle => true,
        State::Collecting {
            total,
            got,
            next_seq,
        } => got < total && total <= mtu && next_seq < SEQ_WRAP,
    }
}

#[kani::proof]
fn reassembly_step() {
    let mut acc: [u8; 96] = kani::any();
    let mtu: usize = kani::any();
    kani::assume(mtu <= acc.len());
    let state = if kani::any() {
        State::Idle
    } else {
        State::Collecting {
            total: kani::any(),
            got: kani::any(),
            next_seq: kani::any(),
        }
    };
    kani::assume(valid(state, mtu));
    let mut rx = Reassembler { state };
    let frame: [u8; FD_PAYLOAD] = kani::any();
    let n: usize = kani::any();
    kani::assume(n <= frame.len());
    let result = rx.push(&mut acc[..mtu], mtu, &frame[..n]);
    assert!(valid(rx.state, mtu));
    if let Ok(Push::Message { len }) = result {
        assert!(len <= mtu && rx.state == State::Idle);
    }
    if let State::Collecting { next_seq, .. } = state
        && n > HEADER_LEN
        && frame[0] >> KIND_SHIFT == 0b10
        && frame[0] & LOW_MASK != next_seq
    {
        assert!(
            result
                == Err(FrameError::SeqGap {
                    expected: next_seq,
                    got: frame[0] & LOW_MASK
                }),
            "sequence gap accepted"
        );
        assert!(rx.state == State::Idle);
    }
}

fn round_trip<const N: usize>(width: usize) {
    let len: usize = kani::any();
    kani::assume(len <= N);
    let payload: [u8; N] = kani::any();
    let mut tx = Segmenter::new(&payload[..len], width);
    let mut rx = Reassembler::default();
    let mut acc = [0; N];
    let count = frames_for(len, width);
    for index in 0..count {
        // The final DLC can include arbitrary bytes after the frame body.
        let mut frame: [u8; FD_PAYLOAD] = kani::any();
        let used = tx.next(&mut frame[..width]).unwrap();
        assert!(used <= width);
        let data = &frame[..padded_len(used)];
        let result = rx.push(&mut acc, N, data).unwrap();
        if index + 1 == count {
            assert!(result == Push::Message { len });
        } else {
            assert!(result == Push::Consumed);
        }
    }
    assert!(tx.next(&mut [0; FD_PAYLOAD]).is_none());
    // Quantify over positions without introducing a second (memcmp) loop.
    let i: usize = kani::any();
    if i < len {
        assert!(acc[i] == payload[i]);
    }
}

#[kani::proof]
#[kani::unwind(6)]
fn classic_round_trip() {
    round_trip::<32>(CLASSIC_PAYLOAD);
}

#[kani::proof]
#[kani::unwind(3)]
fn fd_round_trip() {
    round_trip::<72>(FD_PAYLOAD);
}
