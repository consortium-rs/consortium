#![cfg(feature = "host")]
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

//! The header words are those `consortium-pmi-cmse`'s reset stage writes.

use consortium_dbg_memory::{
    breadcrumb::{Breadcrumb, SecureFault},
    descriptor::Descriptor,
    host::{HostError, HostRing},
};

const REGION_LEN: usize = 256;

fn region(mark: u32) -> Vec<u8> {
    let mut region = vec![0; REGION_LEN];
    region[..4].copy_from_slice(&mark.to_le_bytes());
    region
}

/// The header after `__s_fault`, over `region`'s first word.
fn fault(region: &mut [u8], sfar: u32, cfsr: u16, sfsr: u16) {
    region[6..10].copy_from_slice(&sfar.to_le_bytes());
    region[10..12].copy_from_slice(&cfsr.to_le_bytes());
    region[12..14].copy_from_slice(&sfsr.to_le_bytes());
    let mark = 0x5ec0_f000 | u32::from(region[0]);
    region[..4].copy_from_slice(&mark.to_le_bytes());
}

fn open(region: &mut [u8]) -> Result<HostRing, HostError> {
    // SAFETY: the buffer is exclusively borrowed and outlives every ring here.
    unsafe { HostRing::from_raw_parts(region.as_mut_ptr(), region.len()) }
}

#[track_caller]
fn stopped(region: &mut [u8]) -> Breadcrumb {
    match open(region).map(|_| ()) {
        Err(HostError::SecureStage(breadcrumb)) => breadcrumb,
        other => panic!("expected a breadcrumb, got {other:?}"),
    }
}

#[test]
fn reports_entry_and_fault_before_revoke_completes() {
    let mut header = region(0x5ec0_0000);
    let entry = stopped(&mut header);
    assert_eq!(entry.step, 0);
    assert!(!entry.is_complete());
    assert!(
        entry
            .to_string()
            .contains("revoke or state initialization pending")
    );
    fault(&mut header, 0, 0x8200, 0);
    let early = stopped(&mut header);
    assert_eq!(early.step, 0);
    assert_eq!(early.fault.unwrap().cfsr, 0x8200);
}

#[test]
fn reports_the_last_step() {
    let breadcrumb = stopped(&mut region(0x5ec0_0002));
    assert_eq!(
        breadcrumb,
        Breadcrumb {
            step: 2,
            fault: None
        }
    );
    assert!(!breadcrumb.is_complete());
    assert_eq!(
        breadcrumb.to_string(),
        "secure stage stopped after step 2 (reset configuration applied)"
    );
}

#[test]
fn the_handover_step_is_complete() {
    let breadcrumb = stopped(&mut region(0x5ec0_0003));
    assert!(breadcrumb.is_complete());
    assert_eq!(
        breadcrumb.to_string(),
        "secure stage complete after step 3; user code has not started the debug ring"
    );
}

#[test]
fn reports_a_secure_fault() {
    let mut header = region(0x5ec0_0003);
    fault(&mut header, 0x2048_4010, 0, 0x48);
    let breadcrumb = stopped(&mut header);
    assert!(!breadcrumb.is_complete());
    assert_eq!(
        breadcrumb.fault,
        Some(SecureFault {
            sfsr: 0x48,
            sfar: Some(0x2048_4010),
            cfsr: 0
        })
    );
    assert_eq!(
        breadcrumb.to_string(),
        "secure stage stopped after step 3 (granting OCRAM and handing over); \
         SecureFault, SFSR 0x48, SFAR 0x20484010"
    );
}

/// `SFAR` is stale unless `SFSR.SFARVALID` is set, and zero `SFSR` means another
/// exception reached the handler.
#[test]
fn shows_only_the_registers_that_apply() {
    let mut header = region(0x5ec0_0001);
    fault(&mut header, 0xdead_beef, 0, 0x01);
    assert!(
        stopped(&mut header)
            .to_string()
            .ends_with("; SecureFault, SFSR 0x01, no SFAR")
    );

    let mut header = region(0x5ec0_0001);
    fault(&mut header, 0xdead_beef, 0x8200, 0);
    assert_eq!(
        stopped(&mut header).to_string(),
        "secure stage stopped after step 1 (entered, grants revoked); fault, CFSR 0x8200"
    );
}

/// The services share the stage's handler, which overwrites a live ring's header.
#[test]
fn reports_a_service_fault_on_an_open_ring() {
    let mut header = region(0);
    // SAFETY: the buffer is exclusively owned and `REGION_LEN` bytes long.
    unsafe { Descriptor::new(REGION_LEN as u16).write_to_raw_ptr(header.as_mut_ptr()) };
    let mut ring = open(&mut header).unwrap();
    assert!(ring.drain_packets().unwrap().is_empty());

    fault(&mut header, 0x4435_0000, 0, 0x48);
    for error in [
        ring.drain_packets().map(|_| ()).unwrap_err(),
        ring.read_packet().map(|_| ()).unwrap_err(),
    ] {
        assert_eq!(
            error.to_string(),
            "fault after the secure stage handed over; SecureFault, SFSR 0x48, SFAR 0x44350000"
        );
    }
}

#[test]
fn other_words_are_not_breadcrumbs() {
    for mark in [0, 0x5ec0_0bad, 0x5ec1_0001, 0x5ec0_f101, u32::MAX] {
        assert!(matches!(
            open(&mut region(mark)),
            Err(HostError::MagicMismatch)
        ));
    }
    let short = [0x03, 0x00, 0xc0, 0x5e];
    // SAFETY: the pointer is valid for the length given.
    let breadcrumb = unsafe { Breadcrumb::read(short.as_ptr(), short.len()) };
    assert_eq!(breadcrumb, None);
}
