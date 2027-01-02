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

//! Times the firmware half of an RPMsg or memory transport echo with the Cortex-M cycle counter.
//!
//! Only time spent inside a poll of a send or receive counts, so waiting for Linux does
//! not. "report" returns and clears the totals. "micro" times the building blocks on
//! private buffers in the RAM the firmware runs from.
#![no_std]
#![no_main]

use consortium_core::{RecvTransport, SendTransport};
use consortium_hal_stm32mp2::rcc::{Clock, Clocks};
use consortium_ipc_memory::Transceiver;
use core::{
    future::{Future, poll_fn},
    hint::black_box,
    pin::pin,
};
use cortex_m::peripheral::DWT;
consortium_runtime_mcu::include_generated!();

const FRAME: usize = 495;
const REPORT: usize = 6;
const MICRO: usize = 7;

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    cortex_m::interrupt::disable();
    loop {
        cortex_m::asm::wfi()
    }
}

/// Await `f`. Also return the cycles spent polling it and the number of polls.
async fn active<F: Future>(f: F) -> (F::Output, u32, u32) {
    let mut f = pin!(f);
    let (mut cycles, mut polls) = (0u32, 0u32);
    let out = poll_fn(|cx| {
        let start = DWT::cycle_count();
        let poll = f.as_mut().poll(cx);
        cycles = cycles.wrapping_add(DWT::cycle_count().wrapping_sub(start));
        polls += 1;
        poll
    })
    .await;
    (out, cycles, polls)
}

/// The fastest of 16 runs, which excludes interrupts.
fn fastest(mut f: impl FnMut()) -> u32 {
    (0..16)
        .map(|_| {
            let start = DWT::cycle_count();
            f();
            DWT::cycle_count().wrapping_sub(start)
        })
        .min()
        .unwrap()
}

/// Byte loops like those the transport used before its word copies.
#[inline(never)]
fn write_bytes(dst: &mut [u8; 512], header: &[u8; 16], data: &[u8]) {
    for (byte, &value) in dst.iter_mut().zip(header.iter().chain(data)) {
        // SAFETY: `byte` is an exclusive reference.
        unsafe { core::ptr::write_volatile(byte, value) };
    }
}
#[inline(never)]
fn read_bytes(out: &mut [u8], src: &[u8; 512]) {
    for (byte, value) in out.iter_mut().zip(&src[16..]) {
        // SAFETY: `value` is a valid reference.
        *byte = unsafe { core::ptr::read_volatile(value) };
    }
}

/// The same bytes moved as aligned words, the last word padded.
#[inline(never)]
fn write_words(dst: &mut [u32; 128], src: &[u32; 128]) {
    for (word, &value) in dst.iter_mut().zip(src) {
        // SAFETY: `word` is an exclusive reference.
        unsafe { core::ptr::write_volatile(word, value) };
    }
}
#[inline(never)]
fn read_words(out: &mut [u32; 124], src: &[u32; 128]) {
    for (word, value) in out.iter_mut().zip(&src[4..]) {
        // SAFETY: `value` is a valid reference.
        *word = unsafe { core::ptr::read_volatile(value) };
    }
}

#[repr(align(4))]
struct Aligned([u8; 512]);

#[inline(never)]
fn micro() -> [u32; MICRO] {
    let mut shared = Aligned([0x5A; 512]);
    let mut words = [0x5A5A_5A5A; 128];
    let mut out = [0; FRAME];
    let mut out_words = [0; 124];
    let data = [0xA5; FRAME];
    let data_words = [0xA5A5_A5A5; 128];
    [
        fastest(|| write_bytes(black_box(&mut shared.0), &[1; 16], black_box(&data))),
        fastest(|| read_bytes(black_box(&mut out), black_box(&shared.0))),
        fastest(|| write_words(black_box(&mut words), black_box(&data_words))),
        fastest(|| read_words(black_box(&mut out_words), black_box(&words))),
        fastest(|| {
            black_box(crc32fast::hash(black_box(&data)));
        }),
        fastest(|| black_box(&mut out).copy_from_slice(black_box(&data))),
        // At least 10,000 cycles by contract. The excess shows slow instruction fetch.
        fastest(|| cortex_m::asm::delay(10_000)),
    ]
}

fn encode<const N: usize>(values: [u32; N], out: &mut [u8]) -> &[u8] {
    for (bytes, value) in out.chunks_exact_mut(4).zip(values) {
        bytes.copy_from_slice(&value.to_le_bytes());
    }
    &out[..4 * N]
}

fn enable_cycle_counter() {
    // SAFETY: nothing else in this firmware uses the debug and DWT blocks.
    let mut core = unsafe { cortex_m::Peripherals::steal() };
    core.DCB.enable_trace();
    assert!(DWT::has_cycle_counter());
    core.DWT.enable_cycle_counter();
}

#[consortium_runtime_mcu::main]
async fn main(_spawner: embassy_executor::Spawner) -> Result<(), ConsortiumError> {
    let (_, channels) = init(Config::default());
    enable_cycle_counter();
    let hz = Clocks::live().frequency(Clock::Flexgen(0));
    let link = Transceiver::connect(channels.ECHO).await?;
    let (tx, rx) = link.split();
    let (mut tx, _tx_buf) = tx.into_parts();
    let (mut rx, _rx_buf) = rx.into_parts();
    let mut bytes = [0; 496];
    let mut reply = [0; 4 * MICRO];
    // Frames, receive cycles and polls, send cycles and polls.
    let mut totals = [0u32; 5];
    // Restart the firmware between application runs. This does not reconnect.
    loop {
        let (len, recv_cycles, recv_polls) = active(rx.recv(&mut bytes)).await;
        match &bytes[..len.unwrap()] {
            b"report" => {
                let [frames, rc, rp, sc, sp] = core::mem::take(&mut totals);
                let report: [u32; REPORT] = [hz, frames, rc, rp, sc, sp];
                tx.send(encode(report, &mut reply)).await.unwrap();
            }
            b"micro" => tx.send(encode(micro(), &mut reply)).await.unwrap(),
            frame => {
                // The memory transport sends when `send` is called, not when it is polled.
                let send = async { tx.send(frame).await };
                let (sent, send_cycles, send_polls) = active(send).await;
                sent.unwrap();
                let add = [1, recv_cycles, recv_polls, send_cycles, send_polls];
                for (total, value) in totals.iter_mut().zip(add) {
                    *total = total.wrapping_add(value);
                }
            }
        }
    }
}
