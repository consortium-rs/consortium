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

//! Each reader has its own discovery loop and per-session decoder.
use crate::decoder::{DecodeError, DefmtContext, DefmtSession, defmt_decoder::Frame, emit};
use consortium_core::{Connect, RecvTransport, Split};
use consortium_dbg_rpmsg::{Loss, fingerprint, parse};
use consortium_ipc_rpmsg::{Params, RAW_SERVICE, linux::Linux};
use std::time::Duration;

#[derive(Clone, Copy)]
pub struct Spec {
    pub label: &'static str,
    pub index: u32,
    pub address: u32,
    pub mtu: u8,
    pub elf: &'static [u8],
}

pub enum Event<'a> {
    Connected,
    Disconnected,
    Loss(u32),
    Panic,
    Malformed,
    Frame(&'a Frame<'a>),
}
fn receive(
    context: &DefmtContext,
    loss: &mut Loss,
    mtu: u8,
    bytes: &[u8],
    report: &mut impl FnMut(Event<'_>),
) {
    let Some(record) = parse(bytes, mtu) else {
        report(Event::Malformed);
        return;
    };
    let dropped = loss.observe(record);
    if dropped != 0 {
        report(Event::Loss(dropped))
    }
    if record.panic {
        report(Event::Panic)
    }
    // Never join a truncated record to the following message.
    let mut session = DefmtSession::new(context);
    let mut seen = false;
    let result = session.push_packet(record.frame, |frame| {
        seen = true;
        report(Event::Frame(frame))
    });
    if result.is_err() || !seen {
        report(Event::Malformed)
    }
}
impl Spec {
    /// Drive discovery and reception until the caller drops this future.
    pub async fn run(&self, mut report: impl FnMut(Event<'_>)) -> Result<(), DecodeError> {
        let context = DefmtContext::from_elf_bytes(self.elf)?;
        let params = Params::Consortium(fingerprint(self.mtu));
        loop {
            let mut link = Linux::new(self.index, RAW_SERVICE, Some(self.address));
            if link.connect(params).await.is_ok() {
                report(Event::Connected);
                let (_tx, mut rx) = link.split();
                let mut loss = Loss::default();
                let mut buf = [0; 495];
                while let Ok(n) = rx.recv(&mut buf).await {
                    receive(&context, &mut loss, self.mtu, &buf[..n], &mut report);
                }
                report(Event::Disconnected);
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    }
}

/// Dropping the handle cancels pending discovery or reads.
pub struct Console {
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
}
impl Console {
    pub fn spawn(spec: Spec) -> Self {
        let (stop, rx) = tokio::sync::oneshot::channel();
        let thread = std::thread::spawn(move || {
            let label = spec.label;
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("debug console runtime");
            runtime.block_on(async{
                tokio::select!{
                    _=rx=>{},
                    result=spec.run(|event|match event{
                        Event::Frame(frame)=>emit(label,frame),
                        Event::Connected=>tracing::info!(core=label,"debug connected"),
                        Event::Disconnected=>tracing::warn!(core=label,"debug disconnected"),
                        Event::Loss(count)=>tracing::warn!(core=label,count,"debug records lost"),
                        Event::Panic=>tracing::error!(core=label,"firmware panic"),
                        Event::Malformed=>tracing::warn!(core=label,"invalid debug record"),
                    })=>if let Err(error)=result{tracing::error!(core=label,%error,"debug decoder failed")},
                }
            });
        });
        Self {
            stop: Some(stop),
            thread: Some(thread),
        }
    }
}
impl Drop for Console {
    fn drop(&mut self) {
        self.stop.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(all(test, feature = "dbg"))]
mod tests {
    use super::*;
    use consortium_dbg_memory::{firmware::MemoryWriter, host::HostRing};
    use object::{
        Architecture, BinaryFormat, Endianness, SectionKind, SymbolFlags, SymbolKind, SymbolScope,
        write::{Object, Symbol, SymbolSection},
    };

    // Two cores can use the same frame index for unrelated messages.
    fn firmware(label: &str) -> &'static [u8] {
        let mut elf = Object::new(BinaryFormat::Elf, Architecture::Arm, Endianness::Little);
        let id = elf.add_section(Vec::new(), b".defmt".to_vec(), SectionKind::ReadOnlyData);
        elf.append_section_data(id, &[0, 0], 1);
        let message = format!(
            r#"{{"package":"test","tag":"defmt_info","data":"{label}","disambiguator":"1","crate_name":"test"}}"#
        );
        for (name, value, section) in [
            ("_defmt_version_ = 4", 0, SymbolSection::Absolute),
            ("_defmt_encoding_ = raw", 0, SymbolSection::Absolute),
            (message.as_str(), 1, SymbolSection::Section(id)),
        ] {
            elf.add_symbol(Symbol {
                name: name.as_bytes().to_vec(),
                value,
                size: 1,
                kind: SymbolKind::Data,
                scope: SymbolScope::Linkage,
                weak: false,
                section,
                flags: SymbolFlags::None,
            });
        }
        elf.write().unwrap().leak()
    }
    #[tokio::test]
    async fn independent_readers_and_record_boundaries() {
        let spec = Spec {
            label: "cm7",
            index: u32::MAX,
            address: 257,
            mtu: 255,
            elf: firmware("remote"),
        };
        let missing = spec.run(|_| panic!("unexpected device"));
        tokio::pin!(missing);
        assert!(
            tokio::time::timeout(Duration::from_millis(5), &mut missing)
                .await
                .is_err()
        );
        let mut storage = [0u32; 128];
        let base = storage.as_mut_ptr().cast();
        // SAFETY: the aligned 512-byte array lives through all operations.
        unsafe { MemoryWriter::force_init_shared_memory(base, 512) };
        // SAFETY: exclusive writer before the only reader.
        unsafe { MemoryWriter::write_shared_memory(base, &[1, 0]) };
        // SAFETY: sole reader of this initialized region.
        let mut ring = unsafe { HostRing::from_raw_parts(base, 512) }.unwrap();
        let local = DefmtContext::from_elf_bytes(firmware("local")).unwrap();
        let mut events = Vec::new();
        DefmtSession::new(&local)
            .push_packet(&ring.read_packet().unwrap().unwrap(), |frame| {
                events.push(frame.display_message().to_string())
            })
            .unwrap();
        let ctx = DefmtContext::from_elf_bytes(spec.elf).unwrap();
        let mut loss = Loss::default();
        for bytes in [
            &[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1][..],
            &[1, 1, 2, 0, 0, 0, 1, 0, 0, 0, 1, 0],
        ] {
            receive(&ctx, &mut loss, 255, bytes, &mut |event| {
                events.push(match event {
                    Event::Frame(frame) => frame.display_message().to_string(),
                    Event::Malformed => "bad".into(),
                    Event::Loss(1) => "loss".into(),
                    Event::Panic => "panic".into(),
                    _ => panic!("unexpected event"),
                })
            });
        }
        assert_eq!(events, ["local", "bad", "loss", "panic", "remote"]);
    }
}
