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

//! The SCMI agent against a scripted platform.
//!
//! The channel is a heap-backed `UncachedRegion`. The fake doorbell plays the
//! platform: ringing it decodes the request straight out of the window, asks the
//! test's script for a reply, and writes that reply back the way a platform
//! would. Tests can defer the reply until the agent has tried to receive it.

use std::{
    cell::UnsafeCell,
    collections::VecDeque,
    sync::{Arc, Mutex},
    task::{Context, Poll},
};

use consortium_core::{
    Chan, Doorbell, MaybeSend, TryError, TryRecvTransport, TrySendTransport, UncachedRegion,
};
use consortium_hal::{
    claim::{ClaimBackend, ClaimError, Claims, ClockKey},
    pinctrl::{IomuxcLayout, Mux, PadApplier, PadError, PadId},
    pmi::{
        ClockId, ClockProvider, FunctionId, PinConfig, PinId, PinctrlProvider, PowerDomainId,
        PowerProvider, PowerState, ResetId, ResetProvider,
    },
    timeout::Timeout,
};
use consortium_pmi_scmi::{
    Client, Completion, Error, MessageHeader, MessageType, ProtocolError, ProtocolId, SharedClient,
    Smt, SmtCheck, SmtError, SmtTransport, Status,
    client::pinctrl::{configs_per_message, settings_messages},
    iomuxc,
    smt::{
        CHANNEL_STATUS, FLAG_COMPLETION_IRQ, FLAGS, IMP_CRC, IMP_STATUS, LENGTH, MSG_HEADER,
        MSG_PAYLOAD, STATUS_ERROR, STATUS_FREE,
    },
};

// ── the shared window ───────────────────────────────────────────────────────

/// Heap memory standing in for the mailbox window; `u32`s for alignment.
struct Window {
    words: Box<[UnsafeCell<u32>]>,
}

impl Window {
    fn new(len: usize) -> Self {
        let window = Self {
            words: (0..len.div_ceil(4)).map(|_| UnsafeCell::new(0)).collect(),
        };
        window.raw().put(CHANNEL_STATUS, STATUS_FREE);
        window
    }

    fn len(&self) -> usize {
        self.words.len() * 4
    }

    fn ptr(&self) -> *mut u8 {
        UnsafeCell::raw_get(self.words.as_ptr()).cast()
    }

    fn raw(&self) -> Raw {
        Raw(self.ptr() as usize)
    }

    fn region(&self) -> UncachedRegion {
        // SAFETY: the window outlives every client a test builds on it, and the
        // fake platform only touches it between a ring and the client's next read.
        unsafe { UncachedRegion::new(self.ptr(), self.len()) }
    }

    fn snapshot(&self) -> Vec<u32> {
        let window = self.raw();
        (0..self.len())
            .step_by(4)
            .map(|offset| window.get(offset))
            .collect()
    }
}

/// A raw window pointer shared by the fake platform and test harness.
#[derive(Clone, Copy)]
struct Raw(usize);

impl Raw {
    fn get(self, offset: usize) -> u32 {
        // SAFETY: `offset` is a 4-aligned field offset inside the window.
        u32::from_le(unsafe { ((self.0 + offset) as *const u32).read_volatile() })
    }

    fn put(self, offset: usize, value: u32) {
        // SAFETY: as in `get`.
        unsafe { ((self.0 + offset) as *mut u32).write_volatile(value.to_le()) }
    }

    fn byte(self, offset: usize) -> u8 {
        // SAFETY: `offset` is inside the window.
        unsafe { ((self.0 + offset) as *const u8).read_volatile() }
    }

    fn put_byte(self, offset: usize, value: u8) {
        // SAFETY: `offset` is inside the window.
        unsafe { ((self.0 + offset) as *mut u8).write_volatile(value) }
    }

    fn crc32(self) -> u32 {
        let len = self.get(LENGTH) as usize;
        let msg: Vec<_> = (0..len).map(|i| self.byte(MSG_HEADER + i)).collect();
        crc32fast::hash(&msg)
    }
}

// ── the scripted platform ───────────────────────────────────────────────────

/// One request as the platform saw it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Seen {
    header: MessageHeader,
    payload: Vec<u8>,
    completion_irq: bool,
}

impl Seen {
    fn words(&self) -> Vec<u32> {
        self.payload
            .chunks_exact(4)
            .map(|c| u32::from_le_bytes(c.try_into().unwrap()))
            .collect()
    }
}

/// How the platform answers one request.
#[derive(Clone, Debug)]
enum Reply {
    /// Status plus return values, echoing the request header.
    Ok(i32, Vec<u8>),
    /// As `Ok(0, ..)`, but with the token off by one.
    WrongToken,
    /// Set the channel's error bit.
    ChannelError,
    /// Take the request and never answer: the channel stays with the platform.
    Silent,
}

enum CrcFault {
    Kind,
    LastByte,
}

fn ok(ret: &[u32]) -> Reply {
    Reply::Ok(0, ret.iter().flat_map(|w| w.to_le_bytes()).collect())
}

#[derive(Default)]
struct Platform {
    replies: VecDeque<Reply>,
    seen: Vec<Seen>,
    /// Answer only when the test releases the pending request.
    defer: bool,
    pending: Option<Chan>,
    /// Completion rung back to the agent and not yet consumed.
    completion: Option<Chan>,
    check: SmtCheck,
    crc_fault: Option<CrcFault>,
}

#[derive(Clone)]
struct FakeBell {
    window: Raw,
    platform: Arc<Mutex<Platform>>,
}

#[derive(Debug)]
struct FakeError;

impl core::fmt::Display for FakeError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("fake doorbell")
    }
}

impl core::error::Error for FakeError {}

fn answer(window: Raw, platform: &Mutex<Platform>, line: Chan) {
    let mut p = platform.lock().unwrap();
    if p.check == SmtCheck::Crc32 {
        assert_eq!(window.get(IMP_STATUS), 3);
        assert_eq!(window.get(IMP_CRC), window.crc32());
    }
    let header = MessageHeader::from_raw(window.get(MSG_HEADER));
    let len = window.get(LENGTH) as usize - 4;
    let payload = (0..len).map(|i| window.byte(MSG_PAYLOAD + i)).collect();
    let completion_irq = window.get(FLAGS) & FLAG_COMPLETION_IRQ != 0;
    p.seen.push(Seen {
        header,
        payload,
        completion_irq,
    });
    let reply = p.replies.pop_front().expect("unscripted request");
    let status = match reply {
        Reply::Ok(status, ret) => {
            write_reply(window, header.raw(), status, &ret);
            STATUS_FREE
        }
        Reply::WrongToken => {
            let bad = MessageHeader::new(
                header.protocol(),
                header.message(),
                MessageType::Command,
                header.token().wrapping_add(1),
            );
            write_reply(window, bad.raw(), 0, &[]);
            STATUS_FREE
        }
        Reply::ChannelError => STATUS_FREE | STATUS_ERROR,
        Reply::Silent => return,
    };
    if p.check == SmtCheck::Crc32 && status == STATUS_FREE {
        window.put(IMP_STATUS, 3);
        window.put(IMP_CRC, window.crc32());
        match p.crc_fault.take() {
            Some(CrcFault::Kind) => window.put(IMP_STATUS, 0),
            Some(CrcFault::LastByte) => {
                let last = MSG_HEADER + window.get(LENGTH) as usize - 1;
                window.put_byte(last, window.byte(last) ^ 1);
            }
            None => {}
        }
    }
    window.put(CHANNEL_STATUS, status);
    if completion_irq {
        p.completion = Some(line);
    }
}

fn answer_pending(window: Raw, platform: &Mutex<Platform>) {
    let line = platform.lock().unwrap().pending.take().unwrap();
    answer(window, platform, line);
}

fn write_reply(window: Raw, header: u32, status: i32, ret: &[u8]) {
    window.put(MSG_HEADER, header);
    window.put(LENGTH, 8 + ret.len() as u32);
    window.put(MSG_PAYLOAD, status as u32);
    for (i, b) in ret.iter().enumerate() {
        window.put_byte(MSG_PAYLOAD + 4 + i, *b);
    }
}

impl Doorbell for FakeBell {
    type Error = FakeError;

    fn ring(&self, ch: Chan) -> Result<(), FakeError> {
        let mut platform = self.platform.lock().unwrap();
        if platform.defer {
            assert!(platform.pending.replace(ch).is_none());
        } else {
            drop(platform);
            answer(self.window, &self.platform, ch);
        }
        Ok(())
    }

    fn wait(&self, ch: Chan) -> impl Future<Output = Result<Chan, FakeError>> + MaybeSend {
        let platform = Arc::clone(&self.platform);
        core::future::poll_fn(move |_cx| {
            let mut p = platform.lock().unwrap();
            if p.completion == Some(ch) {
                p.completion = None;
                Poll::Ready(Ok(ch))
            } else {
                Poll::Pending
            }
        })
    }
}

// ── harness ─────────────────────────────────────────────────────────────────

/// Drive `fut` to completion, spinning; the fakes need no real wakeups.
fn block_on<F: Future>(fut: F) -> F::Output {
    let mut fut = std::pin::pin!(fut);
    let mut cx = Context::from_waker(std::task::Waker::noop());
    for _ in 0..1_000_000 {
        if let Poll::Ready(out) = fut.as_mut().poll(&mut cx) {
            return out;
        }
        std::thread::yield_now();
    }
    panic!("future never completed");
}

const A2P: u8 = 0;

fn chan(id: u8) -> Chan {
    // SAFETY: the fake doorbell accepts any line.
    unsafe { Chan::new_unchecked(id) }
}

struct Rig {
    window: Window,
    platform: Arc<Mutex<Platform>>,
    client: Client<UncachedRegion, FakeBell>,
}

fn rig_with(len: usize, completion: Completion, replies: Vec<Reply>) -> Rig {
    rig_with_check(len, completion, SmtCheck::None, replies)
}

fn rig_with_check(len: usize, completion: Completion, check: SmtCheck, replies: Vec<Reply>) -> Rig {
    let window = Window::new(len);
    let platform = Arc::new(Mutex::new(Platform {
        replies: replies.into(),
        check,
        ..Platform::default()
    }));
    let bell = FakeBell {
        window: window.raw(),
        platform: Arc::clone(&platform),
    };
    let smt = Smt::with_check(window.region(), check).unwrap();
    let client = Client::new(smt, bell, chan(A2P), completion);
    Rig {
        window,
        platform,
        client,
    }
}

/// A bare transport (no client) over a fresh window, for the frame-trait view.
fn transport_rig(replies: Vec<Reply>) -> (Window, SmtTransport<UncachedRegion, FakeBell>) {
    let r = rig(replies);
    let (smt, bell) = r.client.into_parts();
    let transport = SmtTransport::new(smt, bell, chan(A2P), Completion::Doorbell(chan(A2P)));
    (r.window, transport)
}

fn rig(replies: Vec<Reply>) -> Rig {
    rig_with(128, Completion::Doorbell(chan(A2P)), replies)
}

impl Rig {
    fn seen(&self) -> Vec<Seen> {
        self.platform.lock().unwrap().seen.clone()
    }
}

// ── channel and exchange ────────────────────────────────────────────────────

#[test]
fn smt_rejects_short_and_misaligned_windows() {
    let w = Window::new(64);
    // SAFETY: `w` outlives both regions and only the length/alignment are inspected.
    let short = unsafe { UncachedRegion::new(w.ptr(), 31) };
    assert!(matches!(
        Smt::new(short),
        Err(SmtError::TooSmall { len: 31 })
    ));
    // SAFETY: as above; one byte past the start stays inside the allocation.
    let skewed = unsafe { UncachedRegion::new(w.ptr().wrapping_add(1), 40) };
    assert!(matches!(Smt::new(skewed), Err(SmtError::Misaligned)));
}

#[test]
fn base_version_round_trips_and_tokens_advance() {
    let mut r = rig(vec![ok(&[0x0002_0001]), ok(&[0x0003_0000])]);
    let v = block_on(r.client.protocol_version(ProtocolId::BASE)).unwrap();
    assert_eq!((v.major(), v.minor()), (2, 1));
    block_on(r.client.protocol_version(ProtocolId::CLOCK)).unwrap();

    let seen = r.seen();
    assert_eq!(seen[0].header.protocol(), ProtocolId::BASE);
    assert_eq!(seen[0].header.message(), 0);
    assert_eq!(seen[0].header.kind(), Some(MessageType::Command));
    assert!(seen[0].payload.is_empty());
    assert!(
        seen[0].completion_irq,
        "doorbell completion asks for the interrupt"
    );
    assert_eq!(seen[1].header.token(), seen[0].header.token() + 1);
}

#[test]
fn discover_vendor_reads_sixteen_bytes() {
    let mut name = *b"NXP\0\0\0\0\0\0\0\0\0\0\0\0\0";
    name[3] = 0;
    let mut r = rig(vec![Reply::Ok(0, name.to_vec())]);
    assert_eq!(&block_on(r.client.discover_vendor()).unwrap()[..3], b"NXP");
}

#[test]
fn base_protocol_list_carries_only_the_returned_page() {
    const DISCOVER_LIST_PROTOCOLS: u8 = 0x6;
    // DEN0056F §3.2.2.8: one count word, then four protocol IDs per word.
    let mut r = rig_with_check(
        128,
        Completion::Poll,
        SmtCheck::Crc32,
        vec![ok(&[5, 0x1514_1311, 0x16]), ok(&[1, 0x18])],
    );
    let mut out = [0xa5; 20];
    for (skip, page) in [
        (
            0u32,
            &[5, 0, 0, 0, 0x11, 0x13, 0x14, 0x15, 0x16, 0, 0, 0][..],
        ),
        (5, &[1, 0, 0, 0, 0x18, 0, 0, 0][..]),
    ] {
        out.fill(0xa5);
        let len = block_on(r.client.call(
            ProtocolId::BASE,
            DISCOVER_LIST_PROTOCOLS,
            &skip.to_le_bytes(),
            &mut out,
        ))
        .unwrap();
        assert_eq!(len, page.len());
        assert_eq!(&out[..len], page);
        assert!(out[len..].iter().all(|&byte| byte == 0xa5));
    }
    for (request, skip) in r.seen().iter().zip([0, 5]) {
        assert_eq!(request.header.protocol(), ProtocolId::BASE);
        assert_eq!(request.header.message(), DISCOVER_LIST_PROTOCOLS);
        assert_eq!(request.words(), [skip]);
    }
}

#[test]
fn error_status_is_reported() {
    let mut r = rig(vec![Reply::Ok(-4, vec![])]);
    let err = block_on(r.client.rate(ClockId(9))).unwrap_err();
    assert!(matches!(err, Error::Status(Status::NotFound)), "{err:?}");
}

#[test]
fn power_state_get_accepts_a_status_only_error_reply() {
    let mut r = rig_with_check(
        128,
        Completion::Poll,
        SmtCheck::Crc32,
        vec![Reply::Ok(-4, vec![])],
    );
    assert!(matches!(
        block_on(r.client.state(PowerDomainId(9))),
        Err(Error::Status(Status::NotFound))
    ));
    // DEN0056F §3.3.2.7: protocol 0x11, command 0x5, one domain ID word.
    let requests = r.seen();
    assert_eq!(requests[0].header.protocol().0, 0x11);
    assert_eq!(requests[0].header.message(), 0x5);
    assert_eq!(requests[0].words(), [9]);
    assert_eq!(r.window.raw().get(LENGTH), 8);
}

#[test]
fn busy_channel_is_refused_without_ringing() {
    let mut r = rig(vec![]);
    r.window.raw().put(CHANNEL_STATUS, 0);
    let err = block_on(r.client.protocol_version(ProtocolId::BASE)).unwrap_err();
    assert!(matches!(err, Error::ChannelBusy), "{err:?}");
    assert!(r.seen().is_empty());
}

#[test]
fn channel_error_bit_is_reported() {
    let mut r = rig(vec![Reply::ChannelError]);
    let err = block_on(r.client.protocol_version(ProtocolId::BASE)).unwrap_err();
    assert!(matches!(err, Error::ChannelError), "{err:?}");
}

#[test]
fn mismatched_token_is_a_protocol_error() {
    let mut r = rig(vec![Reply::WrongToken]);
    let err = block_on(r.client.protocol_version(ProtocolId::BASE)).unwrap_err();
    assert!(
        matches!(err, Error::Protocol(ProtocolError::HeaderMismatch { .. })),
        "{err:?}"
    );
}

#[test]
fn short_response_is_a_protocol_error() {
    let mut r = rig(vec![ok(&[])]);
    let err = block_on(r.client.protocol_version(ProtocolId::BASE)).unwrap_err();
    assert!(
        matches!(
            err,
            Error::Protocol(ProtocolError::ShortResponse { len: 0 })
        ),
        "{err:?}"
    );
}

#[test]
fn oversized_request_is_refused() {
    let mut r = rig_with(40, Completion::Poll, vec![]);
    let request = [0u8; 16]; // capacity is 40 - 0x1c = 12
    let err = block_on(r.client.call(ProtocolId::BASE, 0, &request, &mut [])).unwrap_err();
    assert!(
        matches!(
            err,
            Error::Protocol(ProtocolError::RequestTooLarge {
                len: 16,
                capacity: 12
            })
        ),
        "{err:?}"
    );
}

#[test]
fn smt_window_accepts_length_104_and_refuses_108_without_writing() {
    let sent = [0x5a; 100];
    let reply = [0x2d; 96];
    let mut r = rig_with_check(
        128,
        Completion::Poll,
        SmtCheck::Crc32,
        vec![Reply::Ok(0, reply.to_vec())],
    );
    let mut out = [0; 96];
    assert_eq!(
        block_on(r.client.call(ProtocolId::BASE, 0, &sent, &mut out)).unwrap(),
        96
    );
    assert_eq!(r.seen()[0].payload, sent);
    assert_eq!(r.window.raw().get(LENGTH), 104);
    assert_eq!(out, reply);

    let before = r.window.snapshot();
    let oversized = [0xa5; 104];
    assert!(matches!(
        block_on(r.client.call(ProtocolId::BASE, 0, &oversized, &mut [])),
        Err(Error::Protocol(ProtocolError::RequestTooLarge {
            len: 104,
            capacity: 100,
        }))
    ));
    assert_eq!(r.window.snapshot(), before);
    assert_eq!(r.seen().len(), 1);

    let (smt, _) = r.client.into_parts();
    r.window.raw().put(LENGTH, 108);
    let mut out = [0xa5; 4];
    assert_eq!(
        smt.read_response(&mut out),
        Err(ProtocolError::OversizedResponse { len: 108 })
    );
    assert_eq!(out, [0xa5; 4]);
}

#[test]
fn crc32_matches_nxp_vectors_for_word_padded_messages() {
    let payload = [0x11, 0x22, 0x33, 0x44, 0x55];
    let mut r = rig_with_check(
        128,
        Completion::Poll,
        SmtCheck::Crc32,
        vec![Reply::Ok(0, payload.to_vec())],
    );
    r.platform.lock().unwrap().defer = true;
    r.window.raw().put(MSG_PAYLOAD + 4, u32::MAX);
    let mut out = [0; 3];
    {
        let mut call = std::pin::pin!(r.client.call(ProtocolId::BASE, 0, &payload, &mut out));
        let mut cx = Context::from_waker(std::task::Waker::noop());
        assert!(call.as_mut().poll(&mut cx).is_pending());

        let window = r.window.raw();
        assert_eq!(window.get(LENGTH), 9);
        assert_eq!(window.get(MSG_PAYLOAD + 4), 0x55);
        // Computed by the pinned imx-sm CRC_Crc32 in components/crc/sm_crc.c.
        assert_eq!(window.get(IMP_CRC), 0x3116_7b77);
        answer_pending(window, &r.platform);
        assert_eq!(window.get(LENGTH), 13);
        assert_eq!(window.get(IMP_CRC), 0xc195_5c46);
        assert!(matches!(call.poll(&mut cx), Poll::Ready(Ok(5))));
    }
    assert_eq!(out, payload[..3]);
}

#[test]
fn crc32_refuses_bad_kind_and_corruption_beyond_the_output_buffer() {
    for fault in [CrcFault::Kind, CrcFault::LastByte] {
        let mut r = rig_with_check(
            128,
            Completion::Poll,
            SmtCheck::Crc32,
            vec![ok(&[1, 2]), ok(&[3])],
        );
        let bad_kind = matches!(fault, CrcFault::Kind);
        r.platform.lock().unwrap().crc_fault = Some(fault);
        let mut out = [0xa5];
        let result = block_on(r.client.call(ProtocolId::BASE, 0, &[], &mut out));
        if bad_kind {
            assert!(matches!(
                result,
                Err(Error::Protocol(ProtocolError::SmtCheckMismatch {
                    received: 0
                }))
            ));
        } else {
            assert!(matches!(
                result,
                Err(Error::Protocol(ProtocolError::SmtCrcMismatch { .. }))
            ));
        }
        assert_eq!(out, [0xa5]);
        assert_eq!(
            block_on(r.client.call(ProtocolId::BASE, 0, &[], &mut out)).unwrap(),
            4
        );
        assert_eq!(out, [3]);
    }
}

#[test]
fn crc32_channel_reports_the_platforms_crc_error_status() {
    let mut r = rig_with_check(
        128,
        Completion::Poll,
        SmtCheck::Crc32,
        vec![Reply::Ok(-129, vec![])],
    );
    assert!(matches!(
        block_on(r.client.protocol_version(ProtocolId::BASE)),
        Err(Error::Status(Status::CrcError))
    ));
}

#[test]
fn platform_rings_the_request_line_only_for_doorbell_completion() {
    for completion in [Completion::Poll, Completion::Doorbell(chan(A2P))] {
        let mut r = rig_with(128, completion, vec![ok(&[0x0001_0000])]);
        r.platform.lock().unwrap().defer = true;
        let mut call = std::pin::pin!(r.client.protocol_version(ProtocolId::BASE));
        let mut cx = Context::from_waker(std::task::Waker::noop());
        assert!(call.as_mut().poll(&mut cx).is_pending());

        let window = r.window.raw();
        answer_pending(window, &r.platform);
        let expected_edge = match completion {
            Completion::Poll => None,
            Completion::Doorbell(line) => Some(line),
        };
        assert_eq!(r.platform.lock().unwrap().completion, expected_edge);
        let Poll::Ready(Ok(version)) = call.poll(&mut cx) else {
            panic!("reply was not received with {completion:?}");
        };
        assert_eq!(version.major(), 1);
        assert!(r.platform.lock().unwrap().completion.is_none());
    }
}

// ── blocking calls ──────────────────────────────────────────────────────────

const BASE_VERSION: u8 = 0x0;

#[test]
fn blocking_call_answers_without_consulting_the_deadline() {
    let mut r = rig(vec![ok(&[0x0002_0001])]);
    let mut out = [0u8; 4];
    let len = r
        .client
        .blocking_call(ProtocolId::BASE, BASE_VERSION, &[], &mut out, || {
            panic!("an immediate reply never needs the deadline")
        })
        .unwrap();
    assert_eq!(len, 4);
    assert_eq!(u32::from_le_bytes(out), 0x0002_0001);
}

#[test]
fn blocking_call_spins_until_a_late_platform_answers() {
    for completion in [Completion::Poll, Completion::Doorbell(chan(A2P))] {
        let mut r = rig_with_check(128, completion, SmtCheck::Crc32, vec![ok(&[0x0001_0000])]);
        r.platform.lock().unwrap().defer = true;
        let window = r.window.raw();
        let mut polls = 0;
        let mut out = [0u8; 4];
        r.client
            .blocking_call(ProtocolId::BASE, BASE_VERSION, &[], &mut out, || {
                polls += 1;
                answer_pending(window, &r.platform);
                false
            })
            .unwrap();
        assert_eq!(u32::from_le_bytes(out), 0x0001_0000, "{completion:?}");
        assert_eq!(polls, 1);
    }
}

#[test]
fn blocking_call_times_out_and_leaves_the_channel_busy() {
    let mut r = rig(vec![Reply::Silent]);
    let mut budget = 100;
    let err = r
        .client
        .blocking_call(ProtocolId::BASE, BASE_VERSION, &[], &mut [0u8; 4], || {
            budget -= 1;
            budget == 0
        })
        .unwrap_err();
    assert!(matches!(err, Error::TimedOut), "{err:?}");
    assert_eq!(budget, 0);

    // The platform still holds the request, so the next call is refused unsent.
    let err = block_on(r.client.protocol_version(ProtocolId::BASE)).unwrap_err();
    assert!(matches!(err, Error::ChannelBusy), "{err:?}");
    assert_eq!(r.seen().len(), 1);
}

#[test]
fn async_and_blocking_calls_share_the_token_sequence() {
    let mut r = rig(vec![ok(&[1]), ok(&[2])]);
    block_on(r.client.protocol_version(ProtocolId::BASE)).unwrap();
    r.client
        .blocking_call(ProtocolId::BASE, BASE_VERSION, &[], &mut [0u8; 4], || false)
        .unwrap();
    let seen = r.seen();
    assert_eq!(seen[1].header.token(), seen[0].header.token() + 1);
}

// ── the frame-trait view ────────────────────────────────────────────────────

/// One exchange through nothing but the byte-frame traits, as any code generic
/// over a try transport would drive it.
fn exchange<T: TrySendTransport + TryRecvTransport>(
    transport: &mut T,
    frame: &[u8],
    buf: &mut [u8],
) -> Result<usize, TryError<T::Error>> {
    transport.try_send(frame)?;
    transport.try_recv(buf)
}

#[test]
fn frames_carry_the_header_then_status_and_return_values() {
    let (_window, mut transport) = transport_rig(vec![ok(&[0x0003_0000])]);
    let header = MessageHeader::new(ProtocolId::BASE, BASE_VERSION, MessageType::Command, 5);
    let mut buf = [0u8; 16];

    let n = exchange(&mut transport, &header.raw().to_le_bytes(), &mut buf).unwrap();
    assert_eq!(n, 12);
    assert_eq!(&buf[..4], &header.raw().to_le_bytes());
    assert_eq!(&buf[4..8], &0i32.to_le_bytes(), "status word");
    assert_eq!(&buf[8..12], &0x0003_0000u32.to_le_bytes());
}

#[test]
fn try_recv_would_block_until_a_request_is_outstanding() {
    let (_window, mut transport) = transport_rig(vec![]);
    // The free bit is set, but nothing has been sent: there is no reply to read.
    assert!(matches!(
        transport.try_recv(&mut [0u8; 16]),
        Err(TryError::WouldBlock)
    ));
}

#[test]
fn try_send_would_block_while_the_platform_owns_the_channel() {
    let (_window, mut transport) = transport_rig(vec![Reply::Silent]);
    let header = MessageHeader::new(ProtocolId::BASE, BASE_VERSION, MessageType::Command, 0);
    transport.try_send(&header.raw().to_le_bytes()).unwrap();

    assert!(matches!(
        transport.try_send(&header.raw().to_le_bytes()),
        Err(TryError::WouldBlock)
    ));
    assert!(matches!(
        transport.try_recv(&mut [0u8; 16]),
        Err(TryError::WouldBlock)
    ));
}

#[test]
fn frames_shorter_than_their_prefix_are_refused() {
    let (_window, mut transport) = transport_rig(vec![ok(&[])]);
    assert!(matches!(
        transport.try_send(&[0u8; 3]),
        Err(TryError::Fail(Error::Protocol(
            ProtocolError::FrameTooShort { len: 3 }
        )))
    ));

    let header = MessageHeader::new(ProtocolId::BASE, BASE_VERSION, MessageType::Command, 0);
    transport.try_send(&header.raw().to_le_bytes()).unwrap();
    assert!(matches!(
        transport.try_recv(&mut [0u8; 7]),
        Err(TryError::Fail(Error::Protocol(
            ProtocolError::FrameTooShort { len: 7 }
        )))
    ));
    // The refusal did not consume the reply.
    assert_eq!(transport.try_recv(&mut [0u8; 8]).unwrap(), 8);
}

// ── providers ───────────────────────────────────────────────────────────────

#[test]
fn clock_config_set_follows_the_platform_clock_version() {
    // v3: query once, then the 12-byte layout for both calls.
    let mut r = rig(vec![ok(&[0x0003_0000]), ok(&[]), ok(&[])]);
    block_on(r.client.enable(ClockId(5))).unwrap();
    block_on(r.client.disable(ClockId(5))).unwrap();
    let seen = r.seen();
    assert_eq!(seen.len(), 3, "version is asked once");
    assert_eq!(
        (seen[0].header.protocol(), seen[0].header.message()),
        (ProtocolId::CLOCK, 0)
    );
    assert_eq!(seen[1].header.message(), 0x7);
    assert_eq!(seen[1].words(), [5, 1, 0]);
    assert_eq!(seen[2].words(), [5, 0, 0]);

    // v2: the 8-byte layout.
    let mut r = rig(vec![ok(&[0x0002_0000]), ok(&[])]);
    block_on(r.client.enable(ClockId(5))).unwrap();
    assert_eq!(r.seen()[1].words(), [5, 1]);
}

#[test]
fn clock_rates_are_split_into_words() {
    let hz: u64 = 0x1_2345_6789;
    let mut r = rig(vec![ok(&[]), ok(&[hz as u32, (hz >> 32) as u32])]);
    block_on(r.client.set_rate(ClockId(3), hz)).unwrap();
    assert_eq!(block_on(r.client.rate(ClockId(3))).unwrap(), hz);
    let seen = r.seen();
    assert_eq!(seen[0].header.message(), 0x5);
    assert_eq!(seen[0].words(), [0, 3, hz as u32, (hz >> 32) as u32]);
    assert_eq!((seen[1].header.message(), seen[1].words()), (0x6, vec![3]));
}

#[test]
fn pinctrl_function_select_sets_the_function_bit() {
    let mut r = rig(vec![ok(&[])]);
    block_on(r.client.set_function(PinId(40), FunctionId(2))).unwrap();
    let seen = &r.seen()[0];
    assert_eq!(
        (seen.header.protocol(), seen.header.message()),
        (ProtocolId::PINCTRL, 0x6)
    );
    assert_eq!(seen.words(), [40, 2, 1 << 10]);
}

#[test]
fn pinctrl_configs_are_paired_and_chunked_to_the_channel() {
    // capacity 0x40 - 0x1c = 36 bytes: 3 fixed words + 3 pairs would be 36 → 3 per message.
    let configs = [
        PinConfig::PullUp,
        PinConfig::DriveStrength(6),
        PinConfig::InputSchmitt(true),
        PinConfig::SlewRate(1),
        PinConfig::Vendor {
            kind: 200,
            value: 7,
        },
    ];
    let mut r = rig_with(0x40, Completion::Poll, vec![ok(&[]), ok(&[])]);
    block_on(r.client.set_config(PinId(8), &configs)).unwrap();
    let seen = r.seen();
    assert_eq!(seen.len(), 2);
    assert_eq!(
        seen[0].words(),
        [8, 0xffff_ffff, 3 << 2, 4, 1, 10, 6, 15, 1]
    );
    assert_eq!(seen[1].words(), [8, 0xffff_ffff, 2 << 2, 20, 1, 200, 7]);
}

#[test]
fn power_states_map_to_the_generic_encodings() {
    let mut r = rig(vec![ok(&[]), ok(&[1 << 30]), ok(&[0x42])]);
    block_on(r.client.set_state(PowerDomainId(4), PowerState::On)).unwrap();
    assert_eq!(
        block_on(r.client.state(PowerDomainId(4))).unwrap(),
        PowerState::Off
    );
    assert_eq!(
        block_on(r.client.state(PowerDomainId(4))).unwrap(),
        PowerState::Other(0x42)
    );
    let seen = r.seen();
    assert_eq!(
        (seen[0].header.protocol(), seen[0].header.message()),
        (ProtocolId::POWER, 0x4)
    );
    assert_eq!(seen[0].words(), [0, 4, 0]);
    assert_eq!((seen[1].header.message(), seen[1].words()), (0x5, vec![4]));
}

#[test]
fn reset_flags_select_assert_release_and_pulse() {
    let mut r = rig(vec![ok(&[]), ok(&[]), ok(&[])]);
    block_on(r.client.assert(ResetId(1))).unwrap();
    block_on(r.client.deassert(ResetId(1))).unwrap();
    block_on(r.client.reset(ResetId(1))).unwrap();
    let seen = r.seen();
    assert_eq!(
        (seen[0].header.protocol(), seen[0].header.message()),
        (ProtocolId::RESET, 0x4)
    );
    assert_eq!(seen[0].words(), [1, 1 << 1, 0]);
    assert_eq!(seen[1].words(), [1, 0, 0]);
    assert_eq!(seen[2].words(), [1, 1 << 0, 0]);
}

// ── the shared client (SUP-C3.1) ────────────────────────────────────────────

/// A rig whose client is shared, leaked for `'static` as generated `init()`'s
/// `StaticCell` holds it.
struct SharedRig {
    window: Window,
    platform: Arc<Mutex<Platform>>,
    shared: &'static SharedClient<UncachedRegion, FakeBell>,
}

fn shared_rig(replies: Vec<Reply>) -> SharedRig {
    // The record's completion: the platform rings the request line back.
    let r = rig_with_check(
        128,
        Completion::Doorbell(chan(A2P)),
        SmtCheck::Crc32,
        replies,
    );
    SharedRig {
        window: r.window,
        platform: r.platform,
        shared: Box::leak(Box::new(SharedClient::new(r.client))),
    }
}

impl SharedRig {
    fn seen(&self) -> Vec<Seen> {
        self.platform.lock().unwrap().seen.clone()
    }
}

#[test]
fn blocking_protocol_version_is_the_bring_up_probe() {
    let mut r = rig_with_check(
        128,
        Completion::Poll,
        SmtCheck::Crc32,
        vec![ok(&[0x0002_0001])],
    );
    let version = r
        .client
        .blocking_protocol_version(ProtocolId::BASE, || false)
        .unwrap();
    assert_eq!((version.major(), version.minor()), (2, 1));
    let seen = &r.seen()[0];
    assert_eq!(
        (seen.header.protocol(), seen.header.message()),
        (ProtocolId::BASE, 0)
    );
    assert!(!seen.completion_irq);

    // A platform that never answers is a timeout, which `init()` turns into a panic.
    let mut r = rig(vec![Reply::Silent]);
    let mut deadline = Timeout::polls(10).start();
    let err = r
        .client
        .blocking_protocol_version(ProtocolId::BASE, || deadline.tick().is_err())
        .unwrap_err();
    assert!(matches!(err, Error::TimedOut), "{err:?}");
}

#[test]
fn claims_enable_and_disable_clocks_polled_then_restore_the_completion() {
    let r = shared_rig(vec![ok(&[0x0003_0000]), ok(&[]), ok(&[]), ok(&[7, 0])]);
    let mut claims = r.shared.claims(Timeout::DEFAULT);
    claims.clock_enable(ClockKey(43)).unwrap();
    claims.clock_disable(ClockKey(43)).unwrap();
    // The provider still completes by the doorbell afterwards.
    let mut platform = r.shared.platform();
    assert_eq!(block_on(platform.rate(ClockId(43))).unwrap(), 7);

    let seen = r.seen();
    assert_eq!(seen.len(), 4, "the clock version is asked once");
    assert_eq!(
        (seen[0].header.protocol(), seen[0].header.message()),
        (ProtocolId::CLOCK, 0)
    );
    assert_eq!(
        (seen[1].header.message(), seen[1].words()),
        (0x7, vec![43, 1, 0])
    );
    assert_eq!(
        (seen[2].header.message(), seen[2].words()),
        (0x7, vec![43, 0, 0])
    );
    assert!(
        seen[..3].iter().all(|seen| !seen.completion_irq),
        "blocking claims poll"
    );
    assert_eq!(seen[3].header.message(), 0x6);
    assert!(seen[3].completion_irq, "the provider keeps the doorbell");
}

#[test]
fn claims_report_refusals_timeouts_and_busy_channels() {
    let r = shared_rig(vec![ok(&[0x0003_0000]), Reply::Ok(-3, Vec::new())]);
    let mut claims = r.shared.claims(Timeout::DEFAULT);
    assert_eq!(
        claims.clock_enable(ClockKey(9)),
        Err(ClaimError::Denied(-3))
    );

    let r = shared_rig(vec![ok(&[0x0003_0000]), Reply::Silent]);
    let mut claims = r.shared.claims(Timeout::polls(100));
    assert_eq!(claims.clock_enable(ClockKey(9)), Err(ClaimError::TimedOut));
    // The platform still holds the timed-out request.
    assert_eq!(claims.clock_enable(ClockKey(9)), Err(ClaimError::Busy));

    let r = shared_rig(vec![]);
    let mut claims = r.shared.claims(Timeout::DEFAULT);
    let lease = r.shared.lease().unwrap();
    assert_eq!(claims.clock_enable(ClockKey(9)), Err(ClaimError::Busy));
    let mut platform = r.shared.platform();
    assert!(matches!(
        block_on(platform.rate(ClockId(9))),
        Err(Error::ChannelBusy)
    ));
    drop(lease);
    assert!(r.shared.lease().is_some(), "the lease went back on drop");
    assert!(r.seen().is_empty(), "a refused request writes nothing");
}

#[test]
fn claims_read_rates_polled_for_the_snapshot() {
    // BUSAON (43) is shared: the snapshot reads it, and nothing gates it.
    let hz: u64 = 133_333_333;
    let r = shared_rig(vec![
        ok(&[hz as u32, (hz >> 32) as u32]),
        Reply::Ok(-2, Vec::new()),
        ok(&[0x1_0000_0000u64 as u32, 1]),
    ]);
    let claims = r.shared.claims(Timeout::DEFAULT);
    assert_eq!(claims.clock_rate(ClockId(43)), Ok(hz));
    assert_eq!(claims.clock_rate(ClockId(999)), Err(ClaimError::Denied(-2)));
    assert_eq!(claims.clock_rate(ClockId(142)), Ok(1 << 32));

    let seen = r.seen();
    assert_eq!(seen.len(), 3, "a rate read needs no clock version");
    for (seen, id) in seen.iter().zip([43, 999, 142]) {
        assert_eq!(
            (seen.header.protocol(), seen.header.message(), seen.words()),
            (ProtocolId::CLOCK, 0x6, vec![id])
        );
        assert!(!seen.completion_irq, "the snapshot is polled");
    }

    // A short answer is a broken exchange, not a rate.
    let r = shared_rig(vec![ok(&[7])]);
    let claims = r.shared.claims(Timeout::DEFAULT);
    assert_eq!(claims.clock_rate(ClockId(43)), Err(ClaimError::Failed));

    // A silent platform times out.
    let r = shared_rig(vec![Reply::Silent]);
    let claims = r.shared.claims(Timeout::polls(100));
    assert_eq!(claims.clock_rate(ClockId(43)), Err(ClaimError::TimedOut));
}

// ── pads over SCMI (SUP-C3.2) ───────────────────────────────────────────────

/// i.MX 95's daisy base, with the HAL's pad-control bits for the settings the
/// tests use.
const IMX95: IomuxcLayout = IomuxcLayout {
    daisy_base: 0x408,
    pad_control: |configs| {
        let mut mask = 0;
        let mut value = 0;
        for config in configs {
            let (field, bits) = match config {
                PinConfig::PullUp => (0x600, 0x200),
                PinConfig::OpenDrain => (0x800, 0x800),
                other => return Err(PadError::UnsupportedConfig(*other)),
            };
            mask |= field;
            value = (value & !field) | bits;
        }
        Ok((mask, value))
    },
};

const GPIO_IO15: PadId = PadId {
    name: "GPIO_IO15",
    bank: None,
};

/// LPUART3 RX on GPIO_IO15, as i.MX 95's generated map routes it.
const LPUART3_RX: Mux = Mux::Iomuxc {
    mux: 0x4c,
    mode: 1,
    input: Some((0x558, 1)),
    config: 0x250,
    sion: false,
};

const SETTINGS_GET: u8 = 0x5;
const SETTINGS_CONFIGURE: u8 = 0x6;

#[test]
fn claims_route_iomuxc_pads_with_the_oem_types() {
    // The pad-control word comes back with DSE and APC bits set, and the pull
    // down on: the pull-up replaces the pull, and the rest is kept.
    let r = shared_rig(vec![ok(&[0xffff_ffff, 1, 193, 0xff00_051e]), ok(&[])]);
    let mut claims = r.shared.claims(Timeout::DEFAULT).with_iomuxc(IMX95);
    // SAFETY: the fake applier touches no hardware.
    unsafe { claims.apply(GPIO_IO15, LPUART3_RX, &[PinConfig::PullUp]) }.unwrap();

    let seen = r.seen();
    assert_eq!(seen.len(), 2);
    assert_eq!(
        (seen[0].header.protocol(), seen[0].header.message()),
        (ProtocolId::PINCTRL, SETTINGS_GET)
    );
    // Pin 0x4c / 4; one type (flag 0), selector PIN, type CONFIG.
    assert_eq!(seen[0].words(), [19, 193]);
    assert_eq!(seen[1].header.message(), SETTINGS_CONFIGURE);
    assert_eq!(
        seen[1].words(),
        [
            19,
            0xffff_ffff,
            4 << 2,
            iomuxc::CONFIG,
            0xff00_031e,
            iomuxc::DAISY_ID,
            (0x558 - 0x408) / 4,
            iomuxc::DAISY_CFG,
            1,
            iomuxc::MUX,
            1,
        ]
    );
    assert!(
        seen.iter().all(|seen| !seen.completion_irq),
        "pads are claimed polled"
    );
}

#[test]
fn claims_leave_the_pad_control_alone_without_settings() {
    let r = shared_rig(vec![ok(&[])]);
    let mut claims = r.shared.claims(Timeout::DEFAULT).with_iomuxc(IMX95);
    let gpio = Mux::Iomuxc {
        mux: 0x4c,
        mode: 5,
        input: None,
        config: 0x250,
        sion: true,
    };
    // SAFETY: the fake applier touches no hardware.
    unsafe { claims.apply(GPIO_IO15, gpio, &[]) }.unwrap();
    let seen = r.seen();
    assert_eq!(seen.len(), 1, "nothing to read back");
    assert_eq!(
        seen[0].words(),
        [19, 0xffff_ffff, 1 << 2, iomuxc::MUX, 0x15]
    );
}

#[test]
fn claims_report_pad_refusals_timeouts_and_busy_channels() {
    // Without the chip's layout the backend routes nothing.
    let r = shared_rig(vec![]);
    let mut claims = r.shared.claims(Timeout::DEFAULT);
    // SAFETY: the fake applier touches no hardware.
    let result = unsafe { claims.apply(GPIO_IO15, LPUART3_RX, &[]) };
    assert_eq!(result, Err(PadError::NoApplier));

    // A route that is not IOMUXC, or a setting the layout cannot encode, is
    // refused before anything is written.
    let mut claims = claims.with_iomuxc(IMX95);
    // SAFETY: the fake applier touches no hardware.
    let result = unsafe { claims.apply(GPIO_IO15, Mux::Af(3), &[]) };
    assert_eq!(result, Err(PadError::UnsupportedMux));
    // SAFETY: the fake applier touches no hardware.
    let result = unsafe { claims.apply(GPIO_IO15, LPUART3_RX, &[PinConfig::PullDown]) };
    assert_eq!(
        result,
        Err(PadError::UnsupportedConfig(PinConfig::PullDown))
    );
    assert!(r.seen().is_empty());

    // The System Manager's DENIED (-3) for a pad the agent has no rights to.
    let r = shared_rig(vec![Reply::Ok(-3, Vec::new())]);
    let mut claims = r.shared.claims(Timeout::DEFAULT).with_iomuxc(IMX95);
    // SAFETY: the fake applier touches no hardware.
    let result = unsafe { claims.apply(GPIO_IO15, LPUART3_RX, &[]) };
    assert_eq!(result, Err(PadError::Denied(-3)));

    let r = shared_rig(vec![Reply::Silent]);
    let mut claims = r.shared.claims(Timeout::polls(100)).with_iomuxc(IMX95);
    // SAFETY: the fake applier touches no hardware.
    let result = unsafe { claims.apply(GPIO_IO15, LPUART3_RX, &[]) };
    assert_eq!(result, Err(PadError::TimedOut));
    // SAFETY: the fake applier touches no hardware.
    let result = unsafe { claims.apply(GPIO_IO15, LPUART3_RX, &[]) };
    assert_eq!(
        result,
        Err(PadError::ApplierBusy),
        "the platform still holds it"
    );

    let r = shared_rig(vec![]);
    let mut claims = r.shared.claims(Timeout::DEFAULT).with_iomuxc(IMX95);
    let lease = r.shared.lease().unwrap();
    // SAFETY: the fake applier touches no hardware.
    let result = unsafe { claims.apply(GPIO_IO15, LPUART3_RX, &[]) };
    assert_eq!(result, Err(PadError::ApplierBusy));
    drop(lease);
    assert!(r.seen().is_empty());
}

/// `n` distinct pairs that are not daisy ids.
fn pairs(n: u32) -> Vec<(u32, u32)> {
    (0..n).map(|i| (iomuxc::CONFIG, i)).collect()
}

#[test]
fn pin_settings_fill_a_104_byte_message_and_split_at_108() {
    // The System Manager's buffer: 100 payload bytes, so 11 pairs.
    assert_eq!(configs_per_message(100), 11);

    // 11 pairs: 12 + 88 = 100 payload bytes, a 104-byte message. One message.
    let r = shared_rig(vec![ok(&[])]);
    let mut client = r.shared.lease().unwrap();
    client.set_completion(Completion::Poll);
    client
        .blocking_pin_configure(PinId(3), &pairs(11), || false)
        .unwrap();
    drop(client);
    let seen = r.seen();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].payload.len(), 100);
    assert_eq!(seen[0].words()[2], 11 << 2);

    // 12 pairs would be a 108-byte message: 11, then 1.
    let r = shared_rig(vec![ok(&[]), ok(&[])]);
    let mut client = r.shared.lease().unwrap();
    client.set_completion(Completion::Poll);
    client
        .blocking_pin_configure(PinId(3), &pairs(12), || false)
        .unwrap();
    drop(client);
    let seen = r.seen();
    let counts: Vec<_> = seen.iter().map(|seen| seen.words()[2] >> 2).collect();
    assert_eq!(counts, [11, 1]);
    assert_eq!(
        seen[1].words(),
        [3, 0xffff_ffff, 1 << 2, iomuxc::CONFIG, 11]
    );
}

#[test]
fn a_daisy_id_stays_with_its_daisy_cfg() {
    // A DAISY_ID that would end the first message moves to the second.
    let mut list = pairs(10);
    list.extend([(iomuxc::DAISY_ID, 84), (iomuxc::DAISY_CFG, 1)]);
    let split: Vec<_> = settings_messages(&list, 11).map(<[_]>::len).collect();
    assert_eq!(split, [10, 2]);
    // Anywhere else the split is plain.
    let split: Vec<_> = settings_messages(&pairs(23), 11).map(<[_]>::len).collect();
    assert_eq!(split, [11, 11, 1]);
    assert_eq!(settings_messages(&[], 11).count(), 0);

    // A window too small for the pair is refused before anything is sent.
    let mut r = rig_with(0x2c, Completion::Poll, vec![]);
    let err = r
        .client
        .blocking_pin_configure(PinId(3), &list[10..], || false)
        .unwrap_err();
    assert!(
        matches!(err, Error::Protocol(ProtocolError::RequestTooLarge { .. })),
        "{err:?}"
    );
    assert!(r.seen().is_empty());
}

#[test]
fn a_pin_setting_answer_must_be_the_type_asked_for() {
    let mut r = rig(vec![ok(&[0xffff_ffff, 1, 192, 5])]);
    let err = r
        .client
        .blocking_pin_setting(PinId(19), iomuxc::CONFIG, || false)
        .unwrap_err();
    assert!(
        matches!(
            err,
            Error::Protocol(ProtocolError::UnexpectedSetting {
                requested: 193,
                received: 192
            })
        ),
        "{err:?}"
    );
}

#[test]
fn a_cancelled_provider_call_returns_the_client() {
    let r = shared_rig(vec![ok(&[1, 0]), ok(&[2, 0])]);
    r.platform.lock().unwrap().defer = true;
    let mut platform = r.shared.platform();
    {
        let mut call = std::pin::pin!(platform.rate(ClockId(1)));
        let mut cx = Context::from_waker(std::task::Waker::noop());
        assert!(call.as_mut().poll(&mut cx).is_pending());
        assert!(r.shared.lease().is_none(), "the call holds the lease");
    }
    // Dropped mid-call: the client is home, and the platform still owns the
    // channel until it answers.
    let mut claims = r.shared.claims(Timeout::polls(10));
    assert_eq!(claims.clock_enable(ClockKey(1)), Err(ClaimError::Busy));
    answer_pending(r.window.raw(), &r.platform);
    r.platform.lock().unwrap().defer = false;
    assert_eq!(block_on(platform.rate(ClockId(1))).unwrap(), 2);
}

#[test]
fn the_installed_backend_counts_shared_gates_through_the_seam() {
    static CLAIMS: Claims<4> = Claims::new();
    let r = shared_rig(vec![ok(&[0x0003_0000]), ok(&[]), ok(&[])]);
    let backend = Box::leak(Box::new(r.shared.claims(Timeout::DEFAULT)));
    assert!(CLAIMS.install(backend).is_ok());
    let fallback = || -> Result<(), ClaimError> { panic!("a backend is installed") };
    CLAIMS.enable(ClockKey(43), fallback).unwrap();
    CLAIMS.enable(ClockKey(43), fallback).unwrap();
    CLAIMS.disable(ClockKey(43), fallback).unwrap();
    CLAIMS.disable(ClockKey(43), fallback).unwrap();
    let states: Vec<_> = r.seen()[1..].iter().map(|seen| seen.words()[1]).collect();
    assert_eq!(
        states,
        [1, 0],
        "one enable on the first claim, one disable on the last"
    );
}

#[test]
fn the_installed_backend_routes_pads_through_the_seam() {
    static CLAIMS: Claims<4> = Claims::new();
    let r = shared_rig(vec![ok(&[])]);
    let backend = Box::leak(Box::new(
        r.shared.claims(Timeout::DEFAULT).with_iomuxc(IMX95),
    ));
    assert!(CLAIMS.install(backend).is_ok());
    // SAFETY: the fake applier touches no hardware.
    unsafe {
        CLAIMS.apply_pad(GPIO_IO15, LPUART3_RX, &[], || {
            panic!("a backend is installed")
        })
    }
    .unwrap();
    assert_eq!(r.seen()[0].header.message(), SETTINGS_CONFIGURE);
}
