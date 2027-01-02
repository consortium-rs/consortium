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

//! Memory region abstractions for transport buffers and frame buffers.

/// Describes a contiguous memory area.
/// Does not imply ownership - just describes what exists.
///
/// Implementations:
///   UncachedRegion - non-cacheable mapping, cache ops are noops
///   CachedRegion   - cacheable mapping, architecture-specific cache ops
pub trait Region {
    /// Raw pointer to the start of the region.
    ///
    /// # Safety
    /// Caller must ensure no aliasing and correct lifetime.
    unsafe fn as_ptr(&self) -> *mut u8;

    /// Length in bytes.
    fn len(&self) -> usize;

    /// Write back dirty cache lines to memory.
    /// Noop on coherent regions (SRAM).
    fn flush(&self);

    /// Invalidate stale cache lines.
    /// Noop on coherent regions (SRAM).
    fn invalidate(&self);

    /// Returns true if this region is always cache-coherent.
    /// Allows Transport impls to skip cache ops at compile time
    /// via monomorphization rather than runtime branching.
    fn is_coherent(&self) -> bool;

    fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Copy `src` into shared memory.
///
/// Linux maps the window as Device memory, where an unaligned or `DC ZVA` access
/// raises `SIGBUS`, so `memcpy` cannot be used. This makes only naturally aligned
/// volatile stores: words, with single bytes at either end. Words also cost firmware
/// far fewer uncached accesses than a byte loop.
///
/// # Safety
///
/// `dst` must be valid for writes of `src.len()` bytes and must not overlap `src`.
pub unsafe fn copy_to_shared(dst: *mut u8, src: &[u8]) {
    let (head, rest) = src.split_at(unaligned_head(dst, src.len()));
    let words = rest.chunks_exact(4);
    let tail_at = src.len() - words.remainder().len();
    for (i, &byte) in head.iter().enumerate() {
        // SAFETY: `i` is within the `src.len()` writable bytes at `dst`.
        unsafe { dst.wrapping_add(i).write_volatile(byte) };
    }
    for (i, &byte) in words.remainder().iter().enumerate() {
        // SAFETY: the tail ends at `src.len()`, within the writable bytes at `dst`.
        unsafe { dst.wrapping_add(tail_at + i).write_volatile(byte) };
    }
    for (i, word) in words.enumerate() {
        let word = u32::from_ne_bytes([word[0], word[1], word[2], word[3]]);
        // SAFETY: the word is within `dst`'s writable bytes, and `head` aligned it.
        unsafe {
            dst.wrapping_add(head.len() + 4 * i)
                .cast::<u32>()
                .write_volatile(word)
        };
    }
}

/// Copy out of shared memory into `dst`, with the access rules of [`copy_to_shared`].
///
/// # Safety
///
/// `src` must be valid for reads of `dst.len()` bytes and must not overlap `dst`.
pub unsafe fn copy_from_shared(src: *const u8, dst: &mut [u8]) {
    let len = dst.len();
    let (head, rest) = dst.split_at_mut(unaligned_head(src, len));
    let words_at = head.len();
    for (i, byte) in head.iter_mut().enumerate() {
        // SAFETY: `i` is within the `len` readable bytes at `src`.
        *byte = unsafe { src.wrapping_add(i).read_volatile() };
    }
    let mut words = rest.chunks_exact_mut(4);
    for (i, word) in words.by_ref().enumerate() {
        // SAFETY: the word is within `src`'s readable bytes, and `head` aligned it.
        let value = unsafe {
            src.wrapping_add(words_at + 4 * i)
                .cast::<u32>()
                .read_volatile()
        };
        word.copy_from_slice(&value.to_ne_bytes());
    }
    let tail = words.into_remainder();
    let tail_at = len - tail.len();
    for (i, byte) in tail.iter_mut().enumerate() {
        // SAFETY: the tail ends at `len`, within the readable bytes at `src`.
        *byte = unsafe { src.wrapping_add(tail_at + i).read_volatile() };
    }
}

/// Bytes before the first word boundary at or after `ptr`, at most `len`.
fn unaligned_head(ptr: *const u8, len: usize) -> usize {
    (ptr.addr().wrapping_neg() & 3).min(len)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Debug builds reject an unaligned volatile access, so this also checks alignment.
    #[test]
    fn copies_every_length_at_every_alignment() {
        const GUARD: u8 = 0xA5;
        let src: [u8; 134] = core::array::from_fn(|i| i as u8 ^ 0x5A);
        for shared_at in 0..4 {
            for private_at in 0..4 {
                for len in 0..=130 {
                    let mut shared = [u32::from_ne_bytes([GUARD; 4]); 36];
                    let base = shared.as_mut_ptr().cast::<u8>();
                    let data = &src[private_at..][..len];
                    let mut out = [GUARD; 136];
                    let at = base.wrapping_add(shared_at);
                    // SAFETY: `shared` holds 144 bytes, at most 3 + 130 are used, and `data`
                    // is a separate array.
                    unsafe { copy_to_shared(at, data) };
                    // SAFETY: as above, and `out` is a separate array.
                    unsafe { copy_from_shared(at, &mut out[private_at..][..len]) };
                    let after = (0..shared_at)
                        .chain(shared_at + len..144)
                        // SAFETY: `i` is below the 144 bytes of `shared`.
                        .all(|i| unsafe { base.wrapping_add(i).read_volatile() } == GUARD);
                    assert_eq!(&out[private_at..][..len], data);
                    assert!(after, "wrote outside {shared_at}+{len}");
                    assert!(out[..private_at].iter().all(|&b| b == GUARD));
                    assert!(out[private_at + len..].iter().all(|&b| b == GUARD));
                }
            }
        }
    }
}
