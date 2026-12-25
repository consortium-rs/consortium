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

use std::sync::mpsc;

use consortium_dbg::{
    descriptor::{DESCRIPTOR_SIZE, Descriptor, Flags},
    logger::ConsortiumLogger,
};

const REGION_LEN: usize = 256;

#[test]
fn logger_descriptor_round_trips_frames_over_heap_region_between_host_threads() {
    let backing = vec![0; REGION_LEN].into_boxed_slice();
    let backing = Box::leak(backing);
    let base_addr = backing.as_mut_ptr() as usize;
    let (written_tx, written_rx) = mpsc::channel();

    let producer = std::thread::spawn(move || {
        let base = base_addr as *mut u8;

        // SAFETY: `base` points to the leaked heap-backed test region.
        unsafe { ConsortiumLogger::acquire_shared_memory(base, REGION_LEN as u16) };

        // SAFETY: the producer initialized the descriptor at `base` above.
        let descriptor = unsafe { Descriptor::from_raw_ptr(base) };
        assert!(descriptor.check());
        assert_eq!(descriptor.capacity, REGION_LEN as u16);
        assert_eq!(descriptor.read_ptr, DESCRIPTOR_SIZE as u16);
        assert_eq!(descriptor.write_ptr, DESCRIPTOR_SIZE as u16);
        assert!(descriptor.flags.contains(Flags::Writing));

        // SAFETY: `base` points to the initialized debug ring.
        unsafe { ConsortiumLogger::write_shared_memory(base, b"alpha") };
        // SAFETY: `base` points to the initialized debug ring.
        unsafe { ConsortiumLogger::write_shared_memory(base, b"beta") };
        // SAFETY: `base` points to the initialized debug ring.
        unsafe { ConsortiumLogger::write_shared_memory(base, b"gamma") };
        // SAFETY: `base` points to the initialized debug ring.
        unsafe { ConsortiumLogger::release_shared_memory(base) };

        written_tx.send(()).expect("signal written frames");
    });

    let consumer = std::thread::spawn(move || {
        written_rx.recv().expect("wait for producer");
        let base = base_addr as *mut u8;

        // SAFETY: producer initialized the descriptor and signaled completion.
        let descriptor = unsafe { Descriptor::from_raw_ptr(base) };
        assert!(!descriptor.flags.contains(Flags::Writing));
        assert!(descriptor.flags.is_empty());

        // SAFETY: producer initialized the descriptor and signaled completion.
        let mut reader = unsafe { Descriptor::from_raw_ptr(base) };
        // SAFETY: `base` points to the initialized debug ring.
        let frames = unsafe { reader.read_bulk_frames(base) };
        // SAFETY: `base` points to the initialized debug ring.
        unsafe { ConsortiumLogger::flush_shared_memory(base) };
        frames
    });

    producer.join().expect("producer completes");
    let frames = consumer.join().expect("consumer completes");

    assert_eq!(
        frames,
        vec![b"alpha".to_vec(), b"beta".to_vec(), b"gamma".to_vec()]
    );
}

#[test]
fn warm_init_increments_epoch_and_skips_zero() {
    let mut backing = [0u16; REGION_LEN / 2];
    let base = backing.as_mut_ptr().cast();
    assert_eq!(DESCRIPTOR_SIZE, 16);
    for (previous, expected) in [(0, 1), (1, 2), (u16::MAX, 1)] {
        backing[7] = previous;
        // SAFETY: the aligned array covers the ring; there is no concurrent access.
        unsafe { ConsortiumLogger::force_init_shared_memory(base, REGION_LEN as u16) };
        assert_eq!(backing[7], expected);
    }
}
