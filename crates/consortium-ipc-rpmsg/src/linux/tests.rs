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

use super::*;
use crate::RAW_SERVICE;
use std::os::{fd::FromRawFd, unix::fs::symlink};
use tokio::time::timeout;

fn pair() -> (File, File) {
    let mut fds = [-1; 2];
    // SAFETY: fds has space for the two returned descriptors.
    let rc = unsafe {
        libc::socketpair(
            libc::AF_UNIX,
            libc::SOCK_SEQPACKET | libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC,
            0,
            fds.as_mut_ptr(),
        )
    };
    assert_eq!(rc, 0);
    // SAFETY: successful socketpair transferred two distinct owned descriptors.
    let [a, b] = fds.map(|fd| unsafe { File::from_raw_fd(fd) });
    (a, b)
}

#[tokio::test]
async fn discovery_scopes_by_processor_service_and_address_and_retries() {
    let tmp = tempfile::tempdir().unwrap();
    let class = tmp.path().join("class");
    let dev = tmp.path().join("dev");
    fs::create_dir(&class).unwrap();
    let publish = |core, minor, service: &str, dst: i32| {
        let path = tmp
            .path()
            .join(format!("remoteproc{core}/virtio0/rpmsg{minor}"));
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join("name"), format!("{service}\n")).unwrap();
        fs::write(path.join("dst"), format!("{dst}\n")).unwrap();
        symlink(path, class.join(format!("rpmsg{minor}"))).unwrap();
    };
    publish(10, 0, RAW_SERVICE, 7);
    publish(1, 1, "other", 7);
    publish(1, 2, RAW_SERVICE, 8);
    let selector = Linux::new(1, RAW_SERVICE, Some(7)).selector;
    assert!(selector.discover(&class, &dev).unwrap().is_none());
    let (file, _other) = pair();
    let mut file = Some(file);
    let open = selector.open(&class, &dev, |path| {
        assert_eq!(path, dev.join("rpmsg3"));
        Ok(file.take().unwrap())
    });
    let (port, ()) = tokio::join!(biased; timeout(Duration::from_secs(1),open),async { publish(1,3,RAW_SERVICE,7); });
    port.unwrap().unwrap();
    let any = Linux::new(1, RAW_SERVICE, None).selector;
    assert!(matches!(any.discover(&class, &dev), Err(Error::Ambiguous)));
    for errno in [libc::EBUSY, libc::EACCES] {
        let result = selector
            .open(&class, &dev, |_| Err(io::Error::from_raw_os_error(errno)))
            .await;
        match result {
            Err(Error::Busy(path)) if errno == libc::EBUSY => assert_eq!(path, dev.join("rpmsg3")),
            Err(Error::PermissionDenied(path)) if errno == libc::EACCES => {
                assert_eq!(path, dev.join("rpmsg3"))
            }
            _ => panic!("unexpected open result"),
        }
    }
    publish(1, 4, "vendor", -2);
    assert_eq!(
        Linux::new(1, "vendor", Some(u32::MAX - 1))
            .selector
            .discover(&class, &dev)
            .unwrap(),
        Some(dev.join("rpmsg4"))
    );
}

#[tokio::test]
async fn nonce_filters_stale_ack_and_mismatch_reaches_initiator() {
    for fingerprint in [77, 88] {
        let (a, b) = pair();
        let mut host = Linux::new(0, RAW_SERVICE, Some(100));
        let remote = Port::new(b).unwrap();
        let connect = host.handshake(Port::new(a).unwrap(), Params::Consortium(77));
        let responder = async {
            let mut buf = [0; MTU];
            let n = remote.read(&mut buf).await.unwrap();
            let request = hello::decode(&buf[1..n]).unwrap();
            assert_eq!(request.kind, hello::Kind::Hello);
            let stale = hello::Frame {
                nonce: request.nonce.wrapping_sub(1),
                ..request
            };
            remote
                .write(&control(hello::respond(stale, 0).unwrap()))
                .await
                .unwrap();
            remote
                .write(&control(hello::respond(request, fingerprint).unwrap()))
                .await
                .unwrap();
        };
        let (result, ()) = tokio::join!(connect, responder);
        if fingerprint == 88 {
            assert!(matches!(
                result,
                Err(Error::SchemaMismatch {
                    expected: 77,
                    actual: 88
                })
            ));
            continue;
        }
        result.unwrap();
        let (mut tx, mut rx) = host.split();
        assert_eq!(tx.max_send_size(), 495);
        assert!(matches!(
            tx.send(&[0; MTU]).await,
            Err(Error::FrameTooLarge)
        ));
        let data = control(hello::encode(hello::Frame {
            kind: hello::Kind::Hello,
            nonce: 1,
            fingerprint,
        }));
        tx.send(&data).await.unwrap();
        let mut buf = [0; MTU];
        let n = remote.read(&mut buf).await.unwrap();
        remote.write(&buf[..n]).await.unwrap();
        assert_eq!(rx.recv(&mut buf).await.unwrap(), data.len());
        assert_eq!(&buf[..data.len()], data);
        drop(remote);
        assert!(matches!(rx.recv(&mut buf).await, Err(Error::PeerRestarted)));
        assert!(matches!(tx.send(b"x").await, Err(Error::PeerRestarted)));
        let host = Linux::reunite(tx, rx).unwrap();
        assert!(host.port.is_none());
    }
}

#[tokio::test]
async fn foreign_packets_keep_boundaries_across_short_reads_and_backpressure() {
    let (a, mut b) = pair();
    let mut host = Linux::new(0, "vendor", None);
    host.handshake(Port::new(a).unwrap(), Params::Foreign)
        .await
        .unwrap();
    let (mut tx, mut rx) = host.split();
    assert_eq!(tx.max_send_size(), MTU);
    let mut buf = [0; MTU];
    let packet = [5; MTU];
    b.write_all(&packet).unwrap();
    b.write_all(b"a").unwrap();
    assert!(matches!(
        rx.recv(&mut buf[..2]).await,
        Err(Error::BufferTooSmall)
    ));
    assert_eq!(rx.recv(&mut buf).await.unwrap(), MTU);
    assert_eq!(buf, packet);
    assert_eq!(rx.recv(&mut buf).await.unwrap(), 1);
    assert_eq!(buf[0], b'a');
    let mut fd = tx.0.port.as_ref().unwrap().0.get_ref();
    let mut count = 0;
    loop {
        match fd.write(&packet) {
            Ok(MTU) => count += 1,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
            other => panic!("unexpected write {other:?}"),
        }
    }
    assert!(
        timeout(Duration::from_millis(5), tx.send(b"cancel"))
            .await
            .is_err()
    );
    let drain = async {
        sleep(Duration::from_millis(4)).await;
        for _ in 0..count {
            assert_eq!(b.read(&mut buf).unwrap(), MTU);
        }
    };
    let (sent, ()) = tokio::join!(timeout(Duration::from_secs(1), tx.send(b"after")), drain);
    sent.unwrap().unwrap();
    assert_eq!(b.read(&mut buf).unwrap(), 5);
    assert_eq!(&buf[..5], b"after");
    for errno in [libc::ENETRESET, libc::ENODEV, libc::EPIPE] {
        assert!(matches!(
            Error::from(io::Error::from_raw_os_error(errno)),
            Error::PeerRestarted
        ));
    }
}
