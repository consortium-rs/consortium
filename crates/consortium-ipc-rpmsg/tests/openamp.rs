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

//! Run with cargo test -p consortium-ipc-rpmsg --test openamp -- --ignored
use consortium_ipc_rpmsg::vring::{Buffer, HostRing, RemoteRing, Used};
use libloading::{Library, Symbol};
use std::{fs, process::Command, ptr::NonNull};

#[test]
#[ignore = "requires STM32CubeMP2 and a host C compiler"]
fn both_roles_against_openamp() {
    let dir = tempfile::tempdir().unwrap();
    let metal = dir.path().join("metal");
    fs::create_dir(&metal).unwrap();
    // peer.c supplies the required libmetal operations.
    for header in [
        "compiler", "alloc", "io", "cache", "errno", "spinlock", "atomic", "log", "assert",
    ] {
        fs::write(metal.join(format!("{header}.h")), "").unwrap();
    }
    let lib = dir.path().join("peer.so");
    let source = "../../submodules/STM32CubeMP2/Middlewares/Third_Party/OpenAMP/open-amp/lib";
    assert!(
        Command::new("cc")
            .args(["-std=c11", "-shared", "-fPIC", "-I"])
            .arg(dir.path())
            .arg(format!("-I{source}/include"))
            .arg(format!("-I{source}/virtio"))
            .args(["tests/openamp/peer.c", "-o"])
            .arg(&lib)
            .status()
            .unwrap()
            .success()
    );
    // SAFETY: the test library compiled above has no initializers.
    let peer = unsafe { Library::new(lib) }.unwrap();
    type Exchange = unsafe extern "C" fn(*mut u8, i32, i32) -> i32;
    // SAFETY: signature matches exchange in peer.c.
    let exchange: Symbol<Exchange> = unsafe { peer.get(b"exchange") }.unwrap();
    let mut mem = [0u128; 32];
    let base = NonNull::from(&mut mem).cast::<u8>();
    let window = 0x4000..0x4200;
    let buffer = Buffer {
        index: 7,
        addr: 0x4000,
        len: 512,
        writable: true,
    };
    // SAFETY: aligned 512-byte storage, sequential access by one peer per role.
    let mut host = unsafe { HostRing::<16>::new(base, 512, 16, window.clone()) }.unwrap();
    host.offer(buffer).unwrap();
    // SAFETY: C consumes one entry as device in the initialized ring.
    assert_eq!(unsafe { exchange(base.as_ptr(), 0, 0) }, 1);
    assert_eq!(host.collect(), Ok(Some(Used { index: 7, len: 42 })));

    let mut mem = [0u128; 32];
    let base = NonNull::from(&mut mem).cast::<u8>();
    // SAFETY: C initializes a fresh, aligned, zeroed ring as driver.
    assert_eq!(unsafe { exchange(base.as_ptr(), 1, 0) }, 1);
    // SAFETY: the driver just initialized this mapping and is idle.
    let mut remote = unsafe { RemoteRing::<16>::new(base, 512, 16, window) }.unwrap();
    assert_eq!(remote.take(), Ok(Some(Buffer { index: 0, ..buffer })));
    remote.complete(Used { index: 0, len: 42 }).unwrap();
    // SAFETY: same C driver and mapping, with one completed entry.
    assert_eq!(unsafe { exchange(base.as_ptr(), 1, 1) }, 1);
}
