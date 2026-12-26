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

#![cfg(unix)]

use consortium_core::codec::{CodecFor, PostcardCodec};
use rpmsg_common::Packet;
use std::{
    os::{fd::OwnedFd, unix::net::UnixDatagram},
    process::Command,
    time::Duration,
};

#[test]
fn c_client_and_rust_responder() {
    let dist = tempfile::tempdir().unwrap();
    assert!(
        Command::new("make")
            .args(["-C", "../rpmsg-c-linux"])
            .env("DIST", dist.path())
            .status()
            .unwrap()
            .success()
    );
    let binary = dist.path().join("app/rpmsg-counter-c");
    for corrupt in [false, true] {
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
            let mut buf = [0; 496];
            let len = remote.recv(&mut buf).unwrap();
            assert_eq!(len, 8);
            let request = <PostcardCodec as CodecFor<Packet>>::decode(&buf[..len]).unwrap();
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
            remote.send(&buf[..8]).unwrap();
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
            .args([
                "-std=c11",
                "-Wall",
                "-Wextra",
                "-Werror",
                "tests/responder.c",
                "-o"
            ])
            .arg(&binary)
            .status()
            .unwrap()
            .success()
    );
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
        host.send(bad).unwrap();
    }
    let mut buf = [0; 496];
    for (seq, value) in [(0, 0), (0x1234, 0x1234ffff), (0xffff, u32::MAX)] {
        let request = Packet::request(seq, value);
        let n = PostcardCodec::encode(&request, &mut buf).unwrap();
        host.send(&buf[..n]).unwrap();
        let n = host.recv(&mut buf).unwrap();
        assert_eq!(n, 8);
        assert_eq!(
            <PostcardCodec as CodecFor<Packet>>::decode(&buf[..n]).unwrap(),
            request.reply().unwrap()
        );
    }
    host.send(&[]).unwrap();
    assert!(child.wait().unwrap().success());
}
