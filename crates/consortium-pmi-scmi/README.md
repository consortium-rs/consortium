# consortium-pmi-scmi

Allocation-free SCMI agent for clocks, pins, power domains and resets.

This `no_std` agent implements the `consortium-hal` platform providers over
an SCMI shared-memory mailbox. Supply the region, request line and completion
mode from the platform configuration.

```rust,ignore
use consortium_hal::pmi::{ClockId, ClockProvider};
use consortium_pmi_scmi::{Client, Completion, Smt};

let smt = Smt::new(region)?;                      // the SM's mailbox window
let mut scmi = Client::new(smt, mu, a2p, Completion::Doorbell(p2a));
scmi.enable(ClockId(LPUART3_CLK)).await?;
```

Use `Completion::Poll` when the platform provides no reply interrupt.
A timeout leaves the channel busy until the platform releases it. Configure
`SmtCheck::Crc32` only for a mailbox with the matching integrity policy.

`std` requires sendable futures. `defmt` adds protocol and error formatting.
The agent supports synchronous replies. Notifications and delayed responses
are outside its scope.

[API reference](https://docs.rs/consortium-pmi-scmi) · [Guide](https://book.csti.dev/content/guide/runtime.html)

License: Apache-2.0
