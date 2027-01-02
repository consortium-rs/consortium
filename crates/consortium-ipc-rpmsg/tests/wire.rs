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

use consortium_ipc_rpmsg::wire::*;

#[test]
fn unaligned_frame_and_padding() {
    let mut bytes = [0xff; BUFFER_SIZE + 1];
    let buf = &mut bytes[1..];
    let mut header = Header {
        src: 0x12345678,
        dst: NS_ADDR,
        len: 2,
        flags: 0xabcd,
    };
    header.encode(buf).unwrap();
    assert_eq!(
        &buf[..16],
        &[
            0x78, 0x56, 0x34, 0x12, 53, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0xcd, 0xab
        ]
    );
    assert_eq!(Header::decode(buf), Ok((header, &[255, 255][..])));
    for n in 0..18 {
        assert_eq!(Header::decode(&buf[..n]), Err(Error::ShortBuffer));
    }
    assert_eq!(header.encode(&mut buf[..15]), Err(Error::ShortBuffer));
    header.len = 496;
    header.encode(buf).unwrap();
    assert_eq!(Header::decode(buf).unwrap().1.len(), 496);
    header.len += 1;
    assert_eq!(header.encode(buf), Err(Error::PayloadTooLong));
    buf[12] += 1;
    assert_eq!(Header::decode(buf), Err(Error::PayloadTooLong));
}

#[test]
fn name_service() {
    for destroy in [false, true] {
        let ns = NameService {
            name: b"rpmsg-raw",
            addr: 0x12345678,
            destroy,
        };
        let bytes = ns.encode().unwrap();
        assert_eq!(&bytes[..9], ns.name);
        assert_eq!(bytes[9..32], [0; 23]);
        assert_eq!(
            bytes[32..],
            [0x78, 0x56, 0x34, 0x12, destroy as u8, 0, 0, 0]
        );
        assert_eq!(NameService::decode(&bytes), Ok(ns));
        for name in [&b""[..], b"a\0b", &[1; 32]] {
            assert_eq!(
                NameService { name, ..ns }.encode(),
                Err(Error::InvalidNameService)
            );
        }
    }
    let mut bytes = [1; 40];
    bytes[36..].fill(0);
    assert!(NameService::decode(&bytes).is_err());
    bytes[31] = 0;
    assert!(NameService::decode(&bytes).is_ok());
    assert!(NameService::decode(&bytes[..39]).is_err());
    bytes[39] = 1;
    assert!(NameService::decode(&bytes).is_err());
}
