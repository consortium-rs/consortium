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

//! Decode complete frames against the ELF that produced them.
pub use {defmt_decoder, defmt_parser};
#[derive(Debug, thiserror::Error)]
pub enum DecodeError {
    /// ELF bytes could not be parsed or contained no defmt table.
    #[error("ELF parsing failed or missing defmt table")]
    ElfParse,
    /// defmt stream decoding failed with a non-recoverable error.
    #[error("defmt decode error: {0:?}")]
    Decode(defmt_decoder::DecodeError),
}
pub struct DefmtContext {
    table: defmt_decoder::Table,
}

impl DefmtContext {
    /// Parses the defmt symbol table from firmware ELF bytes.
    ///
    /// Returns `Err(DecodeError::ElfParse)` when the bytes are not a valid ELF file or
    /// when the ELF contains no `.defmt` section.
    pub fn from_elf_bytes(bytes: &[u8]) -> Result<Self, DecodeError> {
        consortium_core::log::trace!("parsing defmt table from ELF bytes ({} bytes)", bytes.len());
        let table = defmt_decoder::Table::parse(bytes)
            .map_err(|e| {
                consortium_core::log::error!("defmt table parse failed: {:?}", e);
                DecodeError::ElfParse
            })?
            .ok_or_else(|| {
                consortium_core::log::error!("defmt table missing from ELF");
                DecodeError::ElfParse
            })?;
        consortium_core::log::info!(
            "defmt table parsed: encoding = {:?}, has_timestamp = {}",
            table.encoding(),
            table.has_timestamp()
        );
        Ok(Self { table })
    }
}

/// Stateful defmt stream decoder tied to a [`DefmtContext`].
///
/// Feed raw packet payloads from a `HostRing` into [`push_packet`]; the session
/// accumulates bytes across calls and invokes the callback for each complete frame.
///
/// The lifetime `'ctx` is that of the backing [`DefmtContext`]; the session must not
/// outlive it.
///
/// [`push_packet`]: DefmtSession::push_packet
pub struct DefmtSession<'ctx> {
    decoder: Box<dyn defmt_decoder::StreamDecoder + 'ctx>,
}

impl<'ctx> DefmtSession<'ctx> {
    /// Creates a new decoding session backed by `ctx`.
    pub fn new(ctx: &'ctx DefmtContext) -> Self {
        Self {
            decoder: ctx.table.new_stream_decoder(),
        }
    }

    /// Feeds `bytes` into the stream decoder and invokes `on_frame` for each complete frame.
    ///
    /// A packet payload may contain a partial defmt frame; `UnexpectedEof` from the
    /// decoder is treated as "need more bytes" and returns `Ok(())`.  Any other decode
    /// error is returned as `Err(DecodeError::Decode(...))`.
    pub fn push_packet(
        &mut self,
        bytes: &[u8],
        mut on_frame: impl FnMut(&defmt_decoder::Frame<'_>),
    ) -> Result<(), DecodeError> {
        self.decoder.received(bytes);
        loop {
            match self.decoder.decode() {
                Ok(frame) => on_frame(&frame),
                Err(defmt_decoder::DecodeError::UnexpectedEof) => return Ok(()),
                Err(e) => return Err(DecodeError::Decode(e)),
            }
        }
    }
}

#[cfg(all(test, feature = "dbg", target_os = "linux"))]
mod tests {
    use super::*;
    use consortium_dbg_memory::{
        descriptor::{DESCRIPTOR_SIZE, Descriptor},
        firmware::MemoryWriter,
        host::HostRing,
    };
    // ── env-gated decode fixture (ignored by default) ─────────────────────────────

    /// Run with:
    ///
    /// ```text
    /// CONSORTIUM_DEFMT_ELF=/path/to/firmware.elf \
    /// CONSORTIUM_DEFMT_PACKETS_HEX=aabbcc;ddeeff \
    /// [CONSORTIUM_DEFMT_EXPECT=substring] \
    /// cargo test -p consortium-runtime-app --features dbg \
    ///   -- --ignored defmt_decode_from_env_fixture
    /// ```
    ///
    /// `CONSORTIUM_DEFMT_PACKETS_HEX` is a semicolon-separated list of hex-encoded
    /// packet payloads exactly as produced by the MCU's defmt logger.
    #[test]
    #[ignore = "requires CONSORTIUM_DEFMT_ELF and CONSORTIUM_DEFMT_PACKETS_HEX env vars"]
    fn defmt_decode_from_env_fixture() {
        let elf_path = std::env::var("CONSORTIUM_DEFMT_ELF")
            .expect("set CONSORTIUM_DEFMT_ELF to the path of the firmware ELF");
        let packets_hex = std::env::var("CONSORTIUM_DEFMT_PACKETS_HEX")
            .expect("set CONSORTIUM_DEFMT_PACKETS_HEX to semicolon-separated hex packet payloads");
        let expect_substr = std::env::var("CONSORTIUM_DEFMT_EXPECT").ok();

        let elf_bytes = std::fs::read(&elf_path)
            .unwrap_or_else(|e| panic!("failed to read ELF at {elf_path}: {e}"));

        let ctx =
            DefmtContext::from_elf_bytes(&elf_bytes).expect("failed to parse defmt table from ELF");
        let mut session = DefmtSession::new(&ctx);

        // Decode hex → raw bytes for each semicolon-separated entry.
        let packet_payloads: Vec<Vec<u8>> = packets_hex
            .split(';')
            .filter(|s| !s.trim().is_empty())
            .map(|h| {
                let h = h.trim();
                hex::decode(h).unwrap_or_else(|e| panic!("invalid hex {h:?}: {e}"))
            })
            .collect();

        // Write payloads into a heap-backed CDBG ring and drain them back out.
        let region_len = usize::max(
            DESCRIPTOR_SIZE + packet_payloads.iter().map(|p| p.len() + 4).sum::<usize>(),
            512,
        );
        let mut region = vec![0u8; region_len].into_boxed_slice();
        let base = region.as_mut_ptr();

        // SAFETY: region is heap-allocated; exclusively owned; valid for region_len bytes.
        unsafe {
            Descriptor::new(region_len as u16).write_to_raw_ptr(base);
        }
        for payload in &packet_payloads {
            // SAFETY: descriptor was initialized above; base valid for region_len bytes.
            unsafe {
                MemoryWriter::write_shared_memory(base, payload);
            }
        }

        // SAFETY: region is exclusively owned; base valid for region_len bytes.
        let mut ring = unsafe { HostRing::from_raw_parts(base, region_len).unwrap() };
        let drained = ring.drain_packets().unwrap();

        let mut decoded_frames: Vec<String> = Vec::new();
        for packet in &drained {
            session
                .push_packet(packet, |frame| {
                    decoded_frames.push(frame.display(true).to_string());
                })
                .expect("defmt decoding failed");
        }

        assert!(
            !decoded_frames.is_empty(),
            "no defmt frames decoded from {len} packet(s)",
            len = drained.len()
        );

        if let Some(substr) = &expect_substr {
            let found = decoded_frames.iter().any(|s| s.contains(substr.as_str()));
            assert!(
                found,
                "expected substring {substr:?} not found in decoded frames:\n{frames}",
                frames = decoded_frames.join("\n")
            );
        }
    }
}

#[cfg(all(target_os = "linux", any(feature = "dbg", feature = "dbg-rpmsg")))]
pub(crate) fn emit(label: &str, frame: &defmt_decoder::Frame<'_>) {
    use defmt_parser::Level;
    const TARGET: &str = "consortium::dbg";
    let msg = frame.display_message().to_string();
    match frame.level() {
        Some(Level::Trace) => tracing::trace!(target: TARGET, core = label, "{msg}"),
        Some(Level::Debug) => tracing::debug!(target: TARGET, core = label, "{msg}"),
        Some(Level::Info) | None => tracing::info!(target: TARGET, core = label, "{msg}"),
        Some(Level::Warn) => tracing::warn!(target: TARGET, core = label, "{msg}"),
        Some(Level::Error) => tracing::error!(target: TARGET, core = label, "{msg}"),
    }
}
