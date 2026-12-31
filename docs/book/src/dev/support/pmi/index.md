# Platform management internals

[Platform management](../../../content/reference/support/platform.md) describes what a driver
user observes. The implementation has two interfaces in `consortium-hal`.

| Interface                              | Lifetime                                  | Operation                                                                        |
| -------------------------------------- | ----------------------------------------- | -------------------------------------------------------------------------------- |
| `claim::ClaimBackend` and `PadApplier` | Construction through final driver release | Enable a gate, apply pad settings and release the gate                           |
| `pmi` provider traits                  | One mutable operation at a time           | Query or change clocks, pins, power domains and resets using backend identifiers |

The generated startup code installs the appropriate backend. Each HAL's
`Claims` table counts references per clock key. The first acquisition enables
the gate and the last release disables or restores it. A live claim prevents
the backend from being replaced. A split driver retains references for both
halves, allowing either to shut down first.

## Backends

- **STM32MP2** checks the RIF CID policy. The register backend records the
  original RCC gate and sleep-clock bits and restores them on final release.
- **i.MX 93** uses the [secure stage](../../stale/secure-stage.md) for non-secure M33
  startup. The CMSE backend calls clock and pad services through veneers.
  The all-secure configuration uses the HAL's register backend.
- **i.MX 95/952** derives the MU, SMT window and lines from the platform
  record. Generated M7 initialization shares one SCMI client between
  synchronous constructor claims and asynchronous provider calls.

## SCMI transaction lifetime

`SmtTransport` publishes a request to a free window and rings the request
line. A free channel represents a response only when a request is outstanding.
The client checks protocol, message ID and token before returning the payload.
Polling and interrupt completion use the same mailbox state. A blocking call
has a caller-supplied deadline. Expiry cannot reclaim the platform's window.

Clocks and pads use separate identifiers. The M7 reads rates into a startup
snapshot. A clock can be visible to the agent yet have no gate permission.
An NXP pin configuration replaces the entire pad-control word. Partial
changes therefore include a read, and a daisy selector and its value travel
in one message.

[Platform runs](../../verification/index.md#platform-runs-sup-c) record evidence for
each family. [Support assistance](https://github.com/consortium-rs/consortium/blob/main/docs/book/src/dev/support/assistance.md#platform-management)
covers the relevant tests.
