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

//! Unix datagrams connect the C processes to the fixture. Every counter
//! request and reply crosses the remote endpoint and both virtqueues.

use super::{Host, Link, Mailbox, Registers};
use consortium_core::{
    TryRecvTransport, TrySendTransport,
    codec::{CodecFor, PostcardCodec},
};
use consortium_ipc_rpmsg::{
    remote::{Receiver, Sender},
    vring::Used,
    wire::{BUFFER_SIZE, HEADER_SIZE, Header, MTU},
};
use rpmsg_common::Packet;
use std::{
    os::{fd::OwnedFd, unix::net::UnixDatagram},
    process::Command,
    sync::atomic::Ordering::SeqCst,
    time::Duration,
};

const EXAMPLES: &str = "../../examples/shared/rpmsg";

struct CounterLink<'a> {
    host: &'a mut Host,
    regs: &'a Registers,
    tx: Sender<'a, Mailbox, 2, 2>,
    rx: Receiver<'a, Mailbox, 2, 2>,
}

impl<'a> CounterLink<'a> {
    fn new(link: &'a mut Link) -> Self {
        let (tx, rx) = link.device.endpoint(100, 0).unwrap();
        Self {
            host: &mut link.host,
            regs: &link.regs,
            tx,
            rx,
        }
    }

    fn request(&mut self, data: &[u8]) -> Vec<u8> {
        self.host.incoming(0, 100, data);
        let mut buf = [0; MTU];
        let len = self.rx.try_recv(&mut buf).unwrap();
        assert_eq!(self.host.rx.collect(), Ok(Some(Used { index: 0, len: 0 })));
        self.regs.busy.store(0, SeqCst);
        self.tx.set_destination(self.rx.source().unwrap());
        buf[..len].to_vec()
    }

    fn reply(&mut self, data: &[u8]) -> &[u8] {
        self.host.empty(0);
        self.tx.try_send(data).unwrap();
        let used = self.host.tx.collect().unwrap().unwrap();
        assert_eq!(used.index, 0);
        assert_eq!(used.len as usize, HEADER_SIZE + data.len());
        self.regs.busy.store(0, SeqCst);
        assert!(used.len as usize <= BUFFER_SIZE);
        // SAFETY: collect returned slot zero to the host. The borrow prevents
        // offering it again while the caller uses the decoded payload.
        let frame = unsafe { std::slice::from_raw_parts(self.host.pool, used.len as usize) };
        let (header, payload) = Header::decode(frame).unwrap();
        assert_eq!((header.src, header.dst), (100, 1024));
        payload
    }
}

#[test]
fn c_client_and_rust_responder() {
    let dist = tempfile::tempdir().unwrap();
    assert!(
        Command::new("make")
            .current_dir(EXAMPLES)
            .args(["-C", "c-linux"])
            .env("DIST", dist.path())
            .status()
            .unwrap()
            .success()
    );
    let binary = dist.path().join("app/rpmsg-counter-c");
    for corrupt in [false, true] {
        let mut link = Link::new();
        let mut counter = CounterLink::new(&mut link);
        let (host, remote) = UnixDatagram::pair().unwrap();
        remote
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut child = Command::new(&binary)
            .arg("-")
            .stdin(OwnedFd::from(host))
            .spawn()
            .unwrap();
        for (seq, value) in [(0, 0), (0x1234, 0x1234ffff), (0xffff, u32::MAX)] {
            let mut buf = [0; MTU];
            let len = remote.recv(&mut buf).unwrap();
            assert_eq!(len, 8);
            let bytes = counter.request(&buf[..len]);
            let request = <PostcardCodec as CodecFor<Packet>>::decode(&bytes).unwrap();
            assert_eq!(request, Packet::request(seq, value));
            if seq == 0x1234 {
                assert_eq!(&buf[..8], &[1, 1, 0x34, 0x12, 0xff, 0xff, 0x34, 0x12]);
            }
            let reply = request.reply().unwrap();
            assert!(reply.reply().is_none());
            assert_eq!(PostcardCodec::encode(&reply, &mut buf).unwrap(), 8);
            if corrupt {
                buf[2] ^= 1;
            }
            remote.send(counter.reply(&buf[..8])).unwrap();
            if corrupt {
                break;
            }
        }
        assert_eq!(child.wait().unwrap().code(), Some(i32::from(corrupt)));
    }
}

#[test]
fn rust_client_and_c_responder() {
    let dist = tempfile::tempdir().unwrap();
    let binary = dist.path().join("responder");
    assert!(
        Command::new("cc")
            .args(["-std=c11", "-Wall", "-Wextra", "-Werror", "-I",])
            .arg(std::path::Path::new(EXAMPLES).join("common"))
            .args(["tests/remote/responder.c", "-o"])
            .arg(&binary)
            .status()
            .unwrap()
            .success()
    );
    let mut link = Link::new();
    let mut counter = CounterLink::new(&mut link);
    let (host, remote) = UnixDatagram::pair().unwrap();
    host.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    let mut child = Command::new(binary)
        .stdin(OwnedFd::from(remote))
        .spawn()
        .unwrap();
    // No reply for a short frame, trailing data, wrong version or response opcode.
    for bad in [
        &[1, 1][..],
        &[1, 1, 0, 0, 0, 0, 0, 0, 0],
        &[2, 1, 0, 0, 0, 0, 0, 0],
        &[1, 0x81, 0, 0, 0, 0, 0, 0],
    ] {
        host.send(&counter.request(bad)).unwrap();
    }
    let mut buf = [0; MTU];
    for (seq, value) in [(0, 0), (0x1234, 0x1234ffff), (0xffff, u32::MAX)] {
        let request = Packet::request(seq, value);
        let n = PostcardCodec::encode(&request, &mut buf).unwrap();
        host.send(&counter.request(&buf[..n])).unwrap();
        let n = host.recv(&mut buf).unwrap();
        assert_eq!(n, 8);
        assert_eq!(
            <PostcardCodec as CodecFor<Packet>>::decode(counter.reply(&buf[..n])).unwrap(),
            request.reply().unwrap()
        );
    }
    host.send(&[]).unwrap();
    assert!(child.wait().unwrap().success());
}
