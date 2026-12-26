// SPDX-License-Identifier: Apache-2.0
use super::*;

const ADDRESS: u32 = 0x8830_6000;
const WORDS_IN: [u32; 4] = [0x12345678, 0x00000abc, 0xdeadbeef, 0x76543210];

struct Fake {
    request: std::vec::Vec<u32>,
    prepared: bool,
    armed: bool,
    irq: Option<bool>,
    stale: u32,
    ready: u32,
    response: [u32; 2],
    info: [u32; 7],
    drained: usize,
}
impl Default for Fake {
    fn default() -> Self {
        let mut info = [0; 7];
        info[0] = 0x0100_01da;
        info[3..].copy_from_slice(&WORDS_IN);
        Self {
            request: std::vec::Vec::new(),
            prepared: false,
            armed: false,
            irq: None,
            stale: 0,
            ready: 3,
            response: [0xe1da_0206, 0xd6],
            info,
            drained: 0,
        }
    }
}
impl Io for Fake {
    fn prepare(&mut self) {
        self.prepared = true;
    }
    fn load(&mut self, offset: usize) -> u32 {
        match offset {
            RCR | TCR => 0,
            TSR => 15,
            RSR if self.request.is_empty() => self.stale,
            RSR => self.ready,
            _ => {
                assert!(!self.armed);
                assert_eq!(offset, RR + self.drained * 4);
                let value = self.response[self.drained];
                self.drained += 1;
                value
            }
        }
    }
    fn store(&mut self, offset: usize, value: u32) {
        assert!(self.prepared);
        assert_eq!(offset, TR + self.request.len() * 4);
        self.request.push(value)
    }
    fn info(&self, i: usize) -> u32 {
        assert_eq!(self.drained, 2);
        self.info[i]
    }
    fn arm(&mut self) {
        assert!(self.prepared && self.request.is_empty());
        self.armed = true
    }
    fn interrupt(&self) -> Option<bool> {
        assert_eq!(self.request.len(), 4);
        self.irq
    }
    fn disarm(&mut self) {
        assert!(self.armed);
        self.armed = false;
    }
}
#[test]
fn polling_then_interrupt() {
    for irq in [false, true] {
        let mut io = Fake {
            irq: irq.then_some(true),
            ..Default::default()
        };
        let id = exchange(&mut io, ADDRESS, 10, irq).unwrap();
        assert_eq!(io.request, [0x17da0406, 0, ADDRESS, 256]);
        assert!(!io.armed);
        assert_eq!(id.words(), WORDS_IN);
        assert_eq!(&id.to_bytes()[..4], &[0x78, 0x56, 0x34, 0x12]);
        assert_eq!(&id.serial(), b"1234567800000ABCDEADBEEF76543210");
    }
}
#[test]
fn stale_rx_prevents_submission() {
    let mut io = Fake {
        stale: 1,
        ..Default::default()
    };
    assert_eq!(exchange(&mut io, ADDRESS, 4, true), Err(Error::Busy));
    assert!(!io.prepared && !io.armed && io.request.is_empty());
}
#[test]
fn missing_or_spurious_irq_never_falls_back_to_polling() {
    for (irq, e) in [
        (None, Error::InterruptTimeout { rx_status: 3 }),
        (Some(false), Error::UnexpectedInterrupt),
    ] {
        let mut io = Fake {
            irq,
            ..Default::default()
        };
        assert_eq!(exchange(&mut io, ADDRESS, 3, true), Err(e));
        assert!(!io.armed);
        assert_eq!(io.drained, 0);
    }
}
#[test]
fn bounded_wait_for_each_response_word() {
    for ready in [0, 1] {
        let mut io = Fake {
            ready,
            ..Default::default()
        };
        assert_eq!(exchange(&mut io, ADDRESS, 5, false), Err(Error::Timeout));
        assert_eq!(io.drained, ready as usize);
    }
}
#[test]
fn rejects_foreign_response_and_denied_or_aborted_request() {
    for header in [0x17da0206, 0xe1db0206, 0xe1da0106, 0xe1da0207] {
        let mut io = Fake {
            response: [header, 0xd6],
            ..Default::default()
        };
        assert_eq!(
            exchange(&mut io, ADDRESS, 4, false),
            Err(Error::InvalidResponse(header))
        );
    }
    for status in [0x2929, 0x100d6] {
        let mut io = Fake {
            response: [RESPONSE, status],
            ..Default::default()
        };
        assert_eq!(
            exchange(&mut io, ADDRESS, 4, false),
            Err(Error::EleStatus(status))
        );
    }
}
#[test]
fn rejects_wrong_command_bad_length_and_blank_id() {
    for header in [0x0100_01db, 0x0018_01da, 0x0101_01da] {
        let mut io = Fake::default();
        io.info[0] = header;
        assert_eq!(
            exchange(&mut io, ADDRESS, 4, false),
            Err(Error::InvalidInfo(header))
        );
    }
    for blank in [0, u32::MAX] {
        let mut io = Fake::default();
        io.info[3..].fill(blank);
        assert_eq!(exchange(&mut io, ADDRESS, 4, false), Err(Error::InvalidUid));
    }
}
