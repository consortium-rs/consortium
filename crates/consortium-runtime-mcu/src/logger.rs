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

//! One global defmt encoder. The producer performs a single synchronous
//! submission, with no dependency on the liveness of the console.
use consortium_core::TrySendTransport;
use core::cell::{Cell, RefCell};
use critical_section::Mutex;
use defmt::{Encoder, Logger};

const LIMIT: usize = 255;
struct Frame {
    bytes: [u8; LIMIT],
    len: usize,
    oversized: bool,
}
impl Frame {
    fn append(&mut self, bytes: &[u8]) {
        let Some(dest) = self.bytes.get_mut(self.len..self.len + bytes.len()) else {
            self.oversized = true;
            return;
        };
        dest.copy_from_slice(bytes);
        self.len += bytes.len();
    }
}

/// Backend-specific signals stay out of the transport contract.
pub trait Signals {
    fn writing(&mut self, _active: bool) {}
    fn overflow(&mut self);
    fn panic(&mut self);
    fn epoch(&self) -> u16 {
        0
    }
}
trait Sink: Signals + Send {
    fn submit(&mut self, frame: &[u8]);
}
impl<T: TrySendTransport + Signals + Send> Sink for T {
    fn submit(&mut self, frame: &[u8]) {
        let _ = self.try_send(frame);
    }
}
struct State {
    encoder: Encoder,
    frame: Frame,
    sink: Option<&'static mut dyn Sink>,
}
static STATE: Mutex<RefCell<State>> = Mutex::new(RefCell::new(State {
    encoder: Encoder::new(),
    frame: Frame {
        bytes: [0; LIMIT],
        len: 0,
        oversized: false,
    },
    sink: None,
}));
static DEPTH: Mutex<Cell<usize>> = Mutex::new(Cell::new(0));

#[defmt::global_logger]
pub struct ConsortiumLogger;
impl ConsortiumLogger {
    /// Install exactly once, before enabling logging tasks.
    pub fn install<T: Signals + TrySendTransport + Send + 'static>(writer: &'static mut T) {
        critical_section::with(|cs| {
            let mut state = STATE.borrow_ref_mut(cs);
            assert!(state.sink.is_none());
            state.sink = Some(writer);
        });
    }
    pub fn epoch() -> u16 {
        critical_section::with(|cs| STATE.borrow_ref(cs).sink.as_ref().map_or(0, |s| s.epoch()))
    }
}
pub fn panic_hook() {
    critical_section::with(|cs| {
        if let Ok(mut state) = STATE.borrow(cs).try_borrow_mut()
            && let Some(sink) = state.sink.as_mut()
        {
            sink.panic()
        }
    })
}

// SAFETY: on the controller all callbacks are serialized by critical sections.
// Nested interrupts and recursive calls skip the entire nested record. The
// backend copies bytes synchronously and cannot retain a staging-buffer borrow.
unsafe impl Logger for ConsortiumLogger {
    fn acquire() {
        critical_section::with(|cs| {
            let depth = DEPTH.borrow(cs);
            let level = depth.get();
            depth.set(level + 1);
            if level != 0 {
                return;
            }
            let State {
                encoder,
                frame,
                sink,
            } = &mut *STATE.borrow_ref_mut(cs);
            if let Some(writer) = sink {
                writer.writing(true)
            }
            frame.len = 0;
            frame.oversized = false;
            encoder.start_frame(|bytes| frame.append(bytes));
        })
    }
    unsafe fn write(bytes: &[u8]) {
        critical_section::with(|cs| {
            if DEPTH.borrow(cs).get() != 1 {
                return;
            }
            let State { encoder, frame, .. } = &mut *STATE.borrow_ref_mut(cs);
            encoder.write(bytes, |chunk| frame.append(chunk));
        })
    }
    unsafe fn release() {
        critical_section::with(|cs| {
            let depth = DEPTH.borrow(cs);
            if depth.get() == 1 {
                let State {
                    encoder,
                    frame,
                    sink,
                } = &mut *STATE.borrow_ref_mut(cs);
                encoder.end_frame(|bytes| frame.append(bytes));
                if let Some(writer) = sink {
                    if frame.oversized {
                        writer.overflow()
                    } else {
                        writer.submit(&frame.bytes[..frame.len]);
                    }
                    writer.writing(false);
                }
            }
            depth.set(depth.get() - 1);
        })
    }
    // No synchronous delivery guarantee. A stalled peer cannot stall a panic.
    unsafe fn flush() {}
}

#[cfg(feature = "dbg")]
mod memory {
    use super::*;
    use consortium_core::UncachedRegion;
    use consortium_dbg_memory::ring::RingWriter;
    type Writer = RingWriter<UncachedRegion>;
    impl Signals for Writer {
        fn writing(&mut self, active: bool) {
            self.set_writing(active)
        }
        fn overflow(&mut self) {
            self.mark_overflow()
        }
        fn panic(&mut self) {
            self.mark_panic()
        }
        fn epoch(&self) -> u16 {
            self.snapshot().epoch
        }
    }
    impl ConsortiumLogger {
        /// # Safety
        /// The exclusive coherent ring mapping must live for the firmware lifetime.
        pub unsafe fn init(base: *mut u8, len: u16) {
            static WRITER: static_cell::StaticCell<Writer> = static_cell::StaticCell::new();
            // SAFETY: the generated caller owns this mapping for the whole boot.
            let region = unsafe { UncachedRegion::new(base, len.into()) };
            // SAFETY: the caller guarantees exclusive access to the write cursor.
            let writer = unsafe { Writer::init(region) }.expect("invalid debug ring");
            Self::install(WRITER.init(writer));
        }
    }
}

#[cfg(feature = "dbg-rpmsg")]
impl<T: consortium_dbg_rpmsg::Output> Signals for &consortium_dbg_rpmsg::Queue<T> {
    fn overflow(&mut self) {
        consortium_dbg_rpmsg::Queue::overflow(self)
    }
    fn panic(&mut self) {
        consortium_dbg_rpmsg::Queue::panic(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    static SUBMITS: AtomicUsize = AtomicUsize::new(0);
    static LOST: AtomicUsize = AtomicUsize::new(0);
    struct Fake;
    impl consortium_core::TransportError for Fake {
        type Error = ();
    }
    impl TrySendTransport for Fake {
        fn try_send(&mut self, bytes: &[u8]) -> Result<(), consortium_core::TryError<()>> {
            assert!(!bytes.is_empty() && bytes.len() <= LIMIT);
            if SUBMITS.fetch_add(1, SeqCst) == 0 {
                assert!(bytes.windows(5).any(|window| window == b"hello"));
                return Ok(());
            }
            record(b"nested");
            Err(consortium_core::TryError::WouldBlock)
        }
        fn max_send_size(&self) -> usize {
            LIMIT
        }
    }
    impl Signals for Fake {
        fn overflow(&mut self) {
            LOST.fetch_add(1, SeqCst);
        }
        fn panic(&mut self) {}
    }
    fn record(data: &[u8]) {
        ConsortiumLogger::acquire();
        // SAFETY: all three operations are paired with this acquisition.
        #[allow(clippy::multiple_unsafe_ops_per_block)]
        unsafe {
            ConsortiumLogger::write(data);
            ConsortiumLogger::flush();
            ConsortiumLogger::release();
        }
    }
    #[test]
    fn preinit_nested_oversize_and_refusal_are_bounded() {
        static SINK: static_cell::StaticCell<Fake> = static_cell::StaticCell::new();
        record(b"early");
        ConsortiumLogger::install(SINK.init(Fake));
        record(b"hello");
        record(&[1; 512]);
        record(b"next");
        record(b"retry");
        assert_eq!(SUBMITS.load(SeqCst), 3);
        assert_eq!(LOST.load(SeqCst), 1);
    }
}
