# consortium-hal

Portable `no_std` driver contracts for Consortium chip HALs.

Applications normally use `consortium-hal-imx9` or `consortium-hal-stm32mp2`.
Driver authors use this crate to share peripheral ownership, interrupt
bindings and platform services across chip families.

- Accept a `Peri` or `Assigned` handle and retain its lifetime. Keep the
  clock claim until shutdown completes, including both halves of a split driver.
- Require typed interrupt bindings for async drivers. Use `mode::Blocking`
  for polling.
- Enable `can` for `embedded-can` frame traits and `embedded-hal` for I²C,
  SPI and GPIO integration. `defmt` adds firmware formatting and `std`
  requires sendable provider futures.

[API reference](https://docs.rs/consortium-hal) · [Guide](https://book.csti.dev/content/guide/runtime.html)

License: Apache-2.0
