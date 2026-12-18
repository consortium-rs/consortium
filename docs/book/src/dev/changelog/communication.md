# Communication Changelog (`COM`)

What each finished `COM` item delivered, how it was verified and what it carried forward,
under the date it was done. The [Communication roadmap](../roadmap/communication.md) orders the work, and
the [project changelog](index.md) has one line per item.

Work from before the roadmap existed is in the [project changelog](index.md).

## Dec 18, 2026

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
