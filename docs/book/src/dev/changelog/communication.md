# Communication Changelog (`COM`)

What each finished `COM` item delivered, how it was verified and what it carried forward,
under the date it was done. The [Communication roadmap](../roadmap/communication.md) orders the work, and
the [project changelog](index.md) has one line per item.

Work from before the roadmap existed is in the [project changelog](index.md).

## Dec 18, 2026

- **COM-A2.** `Schema::SCHEMA` combines ordered field names, nested schemas, array
  lengths and enum variants. `IpcSafe` has `Schema` as a supertrait and its derive
  implements both; `#[derive(Schema)]` covers types that cannot be `IpcSafe`, such
  as `prost` messages (`Option`, and with `alloc` `String` and `Vec`, have schemas). Generated memory endpoints add both directions in
  primary order, the codec format and MTU. rkyv includes archived endianness,
  alignment and pointer width. CIPC v2 exchanges both fingerprints and reports
  mismatches to both callers. UART and FDCAN exchange a 16-byte hello as control
  frames (UART's complemented channel byte, FDCAN's reserved header kind, segmented
  to fit classic CAN), which their data paths drop. A hello is acknowledged with its
  run nonce echoed, so a side that starts first still connects and an earlier
  round's acknowledgement is ignored. Update both endpoints together. The fingerprint covers
  structure, so applications still own versioning and custom serialization changes.
  Verified with derive snapshots, generated endpoint tests, schema mismatches
  and UART and CAN loopbacks, including a peer that starts late and a reconnect
  after a refused hello. Wired board runs remain in COM-A3.
- **COM-A1.** _Done._ `RkyvCodec` validates on both feature paths. Without `alloc` it
  calls `rkyv::api::low::access`, whose validator keeps no shared-pointer map (the only
  part of `bytecheck` that needs a heap) and rejects shared pointers, which `IpcSafe`
  types cannot hold anyway; with `alloc` it keeps `rkyv::access`. The unvalidated
  `access_unchecked` path is gone, and with it `TrustedArchive`, its blanket impls,
  `#[derive(TrustedArchive)]` and the `consortium-macros` `codec` feature: no unsafe
  marker remains to vouch for a frame. The no-`alloc` bound is now
  `T::Archived: CheckBytes<LowValidator<'_, rancor::Error>>`, which rkyv's derive
  provides. A new test corrupts an archived `bool` and checks both paths refuse it;
  `cargo test -p consortium-core` passed with `rkyv` alone and with `rkyv,alloc`.
