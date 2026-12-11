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

//! The SUP-B2.4 BASE check (`docs/book/src/maintenance/dev/pmi/sup-b2-imx95-binding.md`).
//!
//! The agent is built from the `platform.scmi` record in
//! `crates/consortium-data/database/memory/mimx95.yaml`: MU5 window A
//! ([`MuDoorbell<Primary, 5>`]), request line GI 0, and the 128-byte SMT buffer
//! at canonical `0x04611000` with `check: crc32`. Like every peripheral window in
//! the chip database, that is an offset: the M7 adds the non-secure peripheral
//! alias `0x4000_0000` and reaches the buffer at `0x4461_1000`. Three passes:
//!
//! 1. BASE `PROTOCOL_VERSION`, `DISCOVER_VENDOR` and `DISCOVER_AGENT` (for the
//!    calling agent) with [`Completion::Poll`];
//! 2. the same with [`Completion::Doorbell`] on GI 0, which the System Manager
//!    rings only because the request set `SMT_COMP_INT`;
//! 3. one `PROTOCOL_VERSION` request whose CRC is deliberately wrong.
//!
//! It passes when the agent reads back as `M7`, both completion forms agree, and
//! the corrupted request comes back with the System Manager's `SM_ERR_CRC_ERROR`
//! (−129), which shows the platform checks the CRC. The verdict is one
//! `HIL S1 PASS`/`FAIL` line, which `scripts/hil/run.sh` grades; the
//! `HWCHK-SCMI` lines before it carry the details.
//!
//! The MU SRAM sits in the M7's Peripheral region, which the default memory map
//! makes Device memory: never cached, and accesses stay in order.

use core::sync::atomic::{Ordering, fence};

use consortium_core::{
    Chan, Doorbell, Primary, UncachedRegion,
    bell::mu::{Mu, MuDoorbell},
};
use consortium_hal_imx9::{Interrupt, bell, hal::nvic, peripherals};
use consortium_pmi_scmi::{
    Client, Completion, MessageHeader, MessageType, ProtocolId, Smt, SmtCheck, Status,
    smt::{IMP_CRC, STATUS_ERROR, STATUS_FREE},
};
use embassy_time::{Duration, Instant, Timer, with_timeout};

/// The doorbell the System Manager gives the M7: MU5, window A.
pub(crate) type Bell = MuDoorbell<Primary, 5>;

/// The chip database's non-secure peripheral alias (`peripheral.aliases`).
const PERIPHERAL_ALIAS: usize = 0x4000_0000;
/// Channel 0's SMT buffer: `platform.scmi[0].channels[0].shmem`, a canonical
/// offset, plus the alias.
const SMT_BASE: usize = PERIPHERAL_ALIAS + 0x0461_1000;
const SMT_LEN: usize = 0x80;
/// The request line (`channels[0].db`), also the completion line.
const A2P: u8 = 0;

const PROTOCOL_VERSION: u8 = 0x0;
/// `BASE_DISCOVER_AGENT` (Linux `drivers/firmware/arm_scmi/base.c`).
const DISCOVER_AGENT: u8 = 0x7;
/// `agent_id` meaning "the calling agent" (imx-sm `BASE_ID_DISCOVER`).
const SELF_AGENT: u32 = 0xFFFF_FFFF;
/// imx-sm `SM_ERR_CRC_ERROR`.
const SM_ERR_CRC_ERROR: i32 = -129;

/// The longest the System Manager may take to answer one request.
pub(crate) const REPLY_TIMEOUT: Duration = Duration::from_millis(500);

/// What one pass learned from BASE.
///
/// The names are cut at their NUL terminator by [`terminated`]: SCMI defines
/// only the bytes up to it, and the System Manager leaves the rest of the
/// 16-byte field as whatever the window held before, which differs between
/// passes (the first board run compared them raw and failed on identical names).
#[derive(Clone, Copy, PartialEq, Eq)]
struct Answers {
    version: u32,
    vendor: [u8; 16],
    agent_id: u32,
    agent: [u8; 16],
}

/// Run the check and log its verdict. Never panics: a failure is logged and the
/// firmware continues to the IPC bring-up.
pub async fn run() {
    // SAFETY: generated `init()` takes the HAL bundle once and hands out only the
    // manifest's singletons; MU5 is reserved for the SCMI agent (CFG0702), so no
    // other code in this image holds `MU5_MUA`.
    let bell: Bell = bell::mu(unsafe { peripherals::MU5_MUA::steal() }).expect("MU5 clock claim refused");
    enable_completion_line();
    // SAFETY: `SMT_BASE..SMT_BASE + SMT_LEN` is channel 0's buffer in MU5's
    // internal SRAM, which the System Manager's configuration grants the M7 and
    // which nothing else in this image maps. It is Device memory (see the module
    // docs), so `UncachedRegion` describes it.
    let region = unsafe { UncachedRegion::new(SMT_BASE as *mut u8, SMT_LEN) };
    let Ok(a2p) = Chan::new::<Bell>(A2P) else {
        defmt::error!("HIL S1 FAIL SCMI: GI {=u8} is not an MU line", A2P);
        return;
    };
    defmt::info!(
        "HWCHK-SCMI agent MU5_MUA GI{=u8}, SMT {=usize:#010x}+{=usize:#x}, crc32",
        A2P,
        SMT_BASE,
        SMT_LEN
    );

    let polled = pass("poll", &region, &bell, a2p, Completion::Poll).await;
    let rung = pass("doorbell", &region, &bell, a2p, Completion::Doorbell(a2p)).await;
    let crc_rejected = corrupted_crc(&region, &bell, a2p).await;

    let agent_is_m7 = polled.is_some_and(|a| name(&a.agent) == "M7");
    let forms_agree = polled.is_some() && polled == rung;
    if let (Some(p), Some(r)) = (polled, rung)
        && p != r
    {
        defmt::error!(
            "HWCHK-SCMI forms differ: version {=bool} vendor {=bool} agent_id {=bool} agent {=bool}",
            p.version != r.version,
            p.vendor != r.vendor,
            p.agent_id != r.agent_id,
            p.agent != r.agent
        );
    }
    if agent_is_m7 && forms_agree && crc_rejected {
        defmt::info!(
            "HIL S1 PASS SCMI BASE over MU5: agent M7, poll and doorbell agree, corrupted CRC rejected with -129"
        );
    } else {
        defmt::error!(
            "HIL S1 FAIL SCMI BASE over MU5: agent_is_m7={=bool} forms_agree={=bool} crc_rejected={=bool}",
            agent_is_m7,
            forms_agree,
            crc_rejected
        );
    }

    // `HIL S2`, on the same channel, completed by the doorbell.
    match Smt::with_check(region, SmtCheck::Crc32) {
        Ok(smt) => {
            let mut agent = Client::new(smt, bell, a2p, Completion::Doorbell(a2p));
            crate::rights::run(&mut agent).await;
        }
        Err(e) => defmt::error!("HIL S2 FAIL SCMI rights: SMT window: {}", e),
    }
}

/// Bind MU5_A to the bell protocol's ISR core, for [`Completion::Doorbell`].
///
/// Generated code emits vectors only for the manifest's doorbells, so this
/// image installs MU5_A itself; see the vector below.
fn enable_completion_line() {
    const _: () = assert!(Interrupt::MU5_A as u16 == 205, "MU5_A is the M7's IRQ 205");
    nvic::unpend(Interrupt::MU5_A);
    // SAFETY: the vector below services exactly this line through the bell
    // protocol, which masks before waking; enabling it cannot run foreign code.
    unsafe {
        nvic::set_priority(Interrupt::MU5_A, 0x80);
        nvic::enable(Interrupt::MU5_A);
    }
}

mod vectors {
    use consortium_hal_imx9::interrupt;

    use super::{Mu, Primary};

    #[consortium_hal_imx9::interrupt]
    fn MU5_A() {
        consortium_core::bell::service_interrupt::<Mu<Primary, 5>>();
    }
}

/// One pass over BASE with `completion`, logging each answer.
async fn pass(
    form: &'static str,
    region: &UncachedRegion,
    bell: &Bell,
    a2p: Chan,
    completion: Completion,
) -> Option<Answers> {
    let smt = match Smt::with_check(region.clone(), SmtCheck::Crc32) {
        Ok(smt) => smt,
        Err(e) => {
            defmt::error!("HWCHK-SCMI FAIL {=str} SMT window: {}", form, e);
            return None;
        }
    };
    let mut client = Client::new(smt, bell.clone(), a2p, completion);

    let mut version = [0u8; 4];
    let mut vendor = [0u8; 16];
    let mut agent = [0u8; 20];
    let calls: [(&str, u8, &[u8], &mut [u8]); 3] = [
        ("PROTOCOL_VERSION", PROTOCOL_VERSION, &[], &mut version),
        ("DISCOVER_VENDOR", 0x3, &[], &mut vendor),
        (
            "DISCOVER_AGENT",
            DISCOVER_AGENT,
            &SELF_AGENT.to_le_bytes(),
            &mut agent,
        ),
    ];
    for (what, message, request, response) in calls {
        let expected = response.len();
        match with_timeout(
            REPLY_TIMEOUT,
            client.call(ProtocolId::BASE, message, request, response),
        )
        .await
        {
            Ok(Ok(len)) if len == expected => {}
            Ok(Ok(len)) => {
                defmt::error!(
                    "HWCHK-SCMI FAIL {=str} {=str}: {=usize} return bytes, expected {=usize}",
                    form,
                    what,
                    len,
                    expected
                );
                return None;
            }
            Ok(Err(e)) => {
                defmt::error!("HWCHK-SCMI FAIL {=str} {=str}: {}", form, what, e);
                return None;
            }
            Err(_) => {
                defmt::error!(
                    "HWCHK-SCMI FAIL {=str} {=str}: no reply within {=u64} ms",
                    form,
                    what,
                    REPLY_TIMEOUT.as_millis()
                );
                return None;
            }
        }
    }

    let answers = Answers {
        version: u32::from_le_bytes(version),
        vendor: terminated(vendor),
        agent_id: u32::from_le_bytes([agent[0], agent[1], agent[2], agent[3]]),
        agent: terminated(agent[4..].try_into().unwrap_or([0; 16])),
    };
    defmt::info!(
        "HWCHK-SCMI {=str} BASE v{=u16}.{=u16} vendor \"{=str}\" agent {=u32} \"{=str}\"",
        form,
        (answers.version >> 16) as u16,
        answers.version as u16,
        name(&answers.vendor),
        answers.agent_id,
        name(&answers.agent)
    );
    Some(answers)
}

/// Send `PROTOCOL_VERSION` with its CRC flipped and expect `SM_ERR_CRC_ERROR`.
///
/// The client always writes a correct CRC, so this drives the SMT window
/// directly: write the request with the right CRC, flip one bit, ring, and poll
/// the free bit. The reply itself carries a valid CRC, which `read_response`
/// checks before returning the status.
async fn corrupted_crc(region: &UncachedRegion, bell: &Bell, a2p: Chan) -> bool {
    let Ok(mut smt) = Smt::with_check(region.clone(), SmtCheck::Crc32) else {
        defmt::error!("HWCHK-SCMI FAIL crc: SMT window");
        return false;
    };
    if smt.status() & STATUS_FREE == 0 {
        defmt::error!("HWCHK-SCMI FAIL crc: the platform still owns the channel");
        return false;
    }
    let header = MessageHeader::new(ProtocolId::BASE, PROTOCOL_VERSION, MessageType::Command, 0);
    if let Err(e) = smt.write_request(header.raw(), &[], false) {
        defmt::error!("HWCHK-SCMI FAIL crc: write: {}", e);
        return false;
    }
    let crc = (SMT_BASE + IMP_CRC) as *mut u32;
    // SAFETY: `IMP_CRC` is a word-aligned field inside the SMT buffer the region
    // above wraps, and the agent owns the channel until the ring below.
    unsafe { crc.write_volatile(crc.read_volatile() ^ 1) };
    if let Err(e) = bell.ring(a2p) {
        defmt::error!("HWCHK-SCMI FAIL crc: ring: {}", e);
        return false;
    }

    let deadline = Instant::now() + REPLY_TIMEOUT;
    let status = loop {
        let status = smt.status();
        if status & (STATUS_FREE | STATUS_ERROR) != 0 {
            break status;
        }
        if Instant::now() > deadline {
            defmt::error!(
                "HWCHK-SCMI FAIL crc: no reply within {=u64} ms",
                REPLY_TIMEOUT.as_millis()
            );
            return false;
        }
        Timer::after_micros(50).await;
    };
    if status & STATUS_ERROR != 0 {
        defmt::error!("HWCHK-SCMI FAIL crc: channel error bit set");
        return false;
    }
    // As `SmtTransport::try_recv_message` does: the free bit publishes the reply.
    fence(Ordering::Acquire);
    match smt.read_response(&mut []) {
        Ok(reply) if reply.status == SM_ERR_CRC_ERROR => {
            defmt::info!(
                "HWCHK-SCMI crc: corrupted request rejected with {}",
                Status::from_raw(reply.status)
            );
            true
        }
        Ok(reply) => {
            defmt::error!(
                "HWCHK-SCMI FAIL crc: corrupted request answered with {}",
                Status::from_raw(reply.status)
            );
            false
        }
        Err(e) => {
            defmt::error!("HWCHK-SCMI FAIL crc: reply: {}", e);
            false
        }
    }
}

/// `bytes` with everything after the first NUL zeroed, so two copies of one
/// SCMI name compare equal whatever trails the terminator.
fn terminated(mut bytes: [u8; 16]) -> [u8; 16] {
    if let Some(end) = bytes.iter().position(|&b| b == 0) {
        bytes[end..].fill(0);
    }
    bytes
}

/// A NUL-padded SCMI name as text.
fn name(bytes: &[u8; 16]) -> &str {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    core::str::from_utf8(&bytes[..end]).unwrap_or("<not UTF-8>")
}
