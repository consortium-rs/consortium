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

// Only the equality branch matters for the copy bound.
fn arbitrary_crc(_: &[u8]) -> u32 {
    kani::any()
}

#[kani::proof]
#[kani::stub(crc32fast::hash, arbitrary_crc)]
#[kani::unwind(10)]
fn slot_bounds() {
    // Exactly one allocation, with no following slot or alignment padding
    // that could conceal an out-of-bounds read from the verifier.
    const MTU: usize = 32;
    const SIZE: usize = SLOT_HEADER + MTU;
    let mut words: [u32; SIZE / 4] = kani::any();
    let base = words.as_mut_ptr().cast::<u8>();
    let mut out = [0; MTU + 8];
    let n: usize = kani::any();
    kani::assume(n <= out.len());
    // SAFETY: words owns SIZE aligned bytes for the duration of the read.
    let region = unsafe { consortium_core::UncachedRegion::new(base, SIZE) };
    // SAFETY: the slot is live, disjoint from out, and has no competing writer.
    let result = unsafe { read_channel_slot(base, SIZE, &mut out[..n], &region) };
    if let ReadOutcome::Delivered { len, .. } = result {
        assert!(len <= n && len <= MTU && len == words[0] as usize);
    }
}
