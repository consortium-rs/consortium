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

use loom::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering, fence},
    },
    thread,
};

#[test]
fn rearming_cannot_miss_publication() {
    // Model indivisible shared words with relaxed atomics. Both directions
    // use this same store/barrier/load sequence in publish and notifications.
    loom::model(|| {
        let words = Arc::new((AtomicBool::new(false), AtomicBool::new(false)));
        let peer = Arc::clone(&words);
        let publisher = thread::spawn(move || {
            peer.0.store(true, Ordering::Relaxed); // advance index
            fence(Ordering::SeqCst);
            peer.1.load(Ordering::Relaxed) // notification requested?
        });
        words.1.store(true, Ordering::Relaxed); // clear suppression
        fence(Ordering::SeqCst);
        let pending = words.0.load(Ordering::Relaxed);
        assert!(publisher.join().unwrap() || pending);
    });
}
