# EXP-C Key services (HSM)

_Tracked in the [roadmap](../roadmap/expansion.md#exp-c-key-services-hsm). Design only. A sealed Rust function
[ran on the FRDM-IMX93](../verification/log/jan-2-secure-link.md#run) through a temporary patch. The secure side
[read the chip ID from ELE](../verification/log/jan-2-secure-link.md#chip-id-run) the same way. No key service has been called._

Firmware should be able to use a key without ever receiving its bytes. Something else on the chip holds the key and does the work.
In the manifest this is an `hsm` section, for hardware security module:

```toml
[hsm.joint.signing]
core = "cm33"
```

## Providers

| Chip            | Provider | Who holds the keys                  | How firmware reaches it                  |
| --------------- | -------- | ----------------------------------- | ---------------------------------------- |
| STM32MP2        | `psa`    | TF-M, on the secure side of the M33 | TF-M's own entry points                  |
| i.MX 93         | `ele`    | NXP's EdgeLock Enclave (ELE)        | Through our secure code on the same M33  |
| i.MX 95 and 952 | `ele`    | ELE                                 | Directly. The Cortex-M7 has no TrustZone |

- The chip decides the provider, so `provider` is optional. `csti check` prints the choice and the isolation it gives.
- `psa` names the interface, [PSA Crypto](https://arm-software.github.io/psa-api/crypto/), and not TF-M, its usual implementation
  ([rule R3](../architecture.md#rules)).
- Consortium does not port TF-M to i.MX 93. A project that runs its own can set `provider = "psa"`, untested by us.
- An unavailable service is an error. Nothing switches to another provider.

The application calls the same function on every chip:

```rust
let signature = hsm.sign(key, &digest).await?;
```

## Crates

| Crate                       | Layer       | Owns                                                                                                                       |
| --------------------------- | ----------- | -------------------------------------------------------------------------------------------------------------------------- |
| `consortium-hsm`            | Expansion   | `sign`, key handles and errors                                                                                             |
| `consortium-hsm-psa`        | Expansion   | The PSA Crypto client                                                                                                      |
| `consortium-hsm-ele`        | Expansion   | ELE messages and sessions, and the functions below, for both the client and the service side                               |
| `consortium-runtime-secure` | Composition | New. The secure side of the M33: reset, grants, entry points, buffer checks and key policy                                 |
| `consortium-pmi-cmse`       | Support     | Becomes only the client for clock and pad calls. Its `facts` keep the table records, the version hash and the status codes |
| `consortium-hal-imx9`       | Support     | The mailbox registers, behind a small mailbox trait in `consortium-hal`                                                    |

The stage that `consortium-pmi-cmse` contains today is a runtime: it starts the secure side, sets up access and serves calls. It moves
to `consortium-runtime-secure`. A runtime may depend on any layer, so it can use the ELE code and the mailbox driver, which
`consortium-pmi-cmse` may not.

## One ELE implementation

`consortium-hsm-ele` calls linked functions, and the final link decides what provides them:

```rust
unsafe extern "C" {
    fn __hsm_ele_sign_start(request: *const SignRequest) -> u32;
    fn __hsm_ele_sign_finish(reply: *mut SignReply) -> u32;
}
```

```text
i.MX 95    firmware - hsm-ele client -> hsm-ele service -> mailbox -> ELE
i.MX 93    firmware - hsm-ele client => runtime-secure -> hsm-ele service -> mailbox -> ELE
                                     (=> enters secure state)
```

The service is the same Rust code in both cases. On i.MX 93 a few lines of assembly enter it, clear the registers and return.

- Cargo features would need two that exclude each other, and would put chip names into the crate.
- A trait would add a layer, since the i.MX 93 needs linked functions at the boundary anyway.
- The linker does not check types. So the declarations, the types and the service stay together in `consortium-hsm-ele`. `csti`
  generates the provider for each chip, and host tests link a fake one.

## Secure code on i.MX 93

Other firmware on the M33 runs non-secure. The ELE mailbox belongs to the secure side:

- It is closed to non-secure code by default. On the FRDM-IMX93 a non-secure read of `0x47540000` faulted, while the secure side
  pinged ELE and got an answer ([run](../verification/log/jan-2-secure-link.md#mailbox-run)). We know of no other mailbox for this core.
- Opening it does not lock the secure side out. Both states could then use it at once, so the secure side must never open it.
- The secure side can then refuse a request. With direct access, any code in the firmware could ask ELE to use any key it can reach.

It follows these rules:

1. **Start, wake, finish.** One call sends the request and returns, and another takes the reply. ELE needed 1.5 ms for the chip ID, and sending took
   5 µs. Meanwhile non-secure code sleeps. It gets ELE's reply interrupt (32) for that one request, as a wake-up only, and never the mailbox.
2. **Check, then copy.** A request holds pointers. The secure side checks that they lie in non-secure memory, copies the request and its data into
   secure memory, and only then reads them.
3. **Fixed operations.** Each operation has its own function. Raw ELE messages are never passed on.
4. **A list of allowed keys and operations,** generated from the manifest.
5. **Buffers in secure RAM.** ELE writes there with today's access settings ([run](../verification/log/jan-2-secure-link.md#chip-id-run)).
6. **One owner for the mailbox.** The chip ID driver in `consortium-hal-imx9` uses it from the non-secure side today. It moves behind the secure side.
7. **Closed to Linux.** At reset, before it handles any data, the secure side closes the secure RAM to Linux and to the bus masters that Linux programs,
   and the mailbox to Linux. ELE still works, and the access stays closed when the M33 restarts ([run](../verification/log/jan-2-secure-link.md#close-run)).
   Linux must then never write to the secure RAM, so it cannot be a load segment of the image. An older image that has one could crash Linux, so the board is powered off before loading it.
8. **Small.** No executor and no application code. Without an `hsm` section it has only the reset code and the clock and pad calls.

### Linking

The secure code stays in the firmware's ELF, since Linux loads one file. The build links it into one object first, hides every symbol
except the entry points, and **fails if any symbol is unresolved**. The secure code then has its own `memcpy`, division and panic handler.
Without this step they came from non-secure memory, and the linker gave no warning. See the
[experiment](../verification/log/jan-2-secure-link.md).

The slot is small: two blocks of 4 KiB for code, shared with today's stage, and one block for data and the stack. The first experiment's function took 6.5 KB, much of it
panic messages. The one that ran on the board cannot panic and took 2.4 KB. Secure code must avoid code paths that can panic, or the slot must grow at the cost of the firmware's memory.

The stage's entry area holds four entry points, or eight with RPMsg, and all are taken. [Moving the stage](#moving-the-stage) sizes it from
the number of entry points.

### Moving the stage

EXP-C4.2 moves the secure code to `consortium-runtime-secure`. What the firmware does stays the same.

| Piece                                                                 | Today                    | After                       |
| --------------------------------------------------------------------- | ------------------------ | --------------------------- |
| `stage!`: reset, grants, closing to Linux, fault handler              | `consortium-pmi-cmse`    | `consortium-runtime-secure` |
| Clock and pad services                                                | `consortium-pmi-cmse`    | `consortium-runtime-secure` |
| RPMsg: four reads of Linux's resource table, and its restore at reset | `consortium-runtime-mcu` | `consortium-runtime-secure` |
| `Cmse`, which calls the services from non-secure code                 | `consortium-pmi-cmse`    | Stays                       |
| `facts`: table records, version hash, fault record address            | `consortium-pmi-cmse`    | Stays                       |

`facts` stays because `consortium-cfg` reads it, and no layer crate may depend on a runtime ([rules R5 and R6](../architecture.md#rules)).

1. **Move the code and nothing else.** The generated firmware calls `consortium_runtime_secure::stage!`. The contents of the secure code blocks must be
   identical before and after, byte for byte, for a firmware with RPMsg and one without.
2. **Size the entry area.** It takes 8 bytes per entry point, rounded up to 32, which is the smallest region the SAU can describe. Unused slots stay
   zero, so they are not valid entries. `csti` checks the entry points against a list instead of the prefix `__pmi_cmse_`.
3. **Update the users.** That covers the i.MX 93 example firmwares, the `csti new` template, the publishing order, and the architecture and user docs.
4. **Run on the FRDM-IMX93:** `platform` with a restart, `fault`, and RPMsg `pair` with its restarts. `platform` does not use the RPMsg entry points.

This is a breaking change. An existing i.MX 93 project must add `consortium-runtime-secure` to its firmware's `Cargo.toml`, and `csti` should name the
missing crate.

**The sealed link step is not part of this.** The stage is assembly and constant tables, so nothing in it needs sealing. The step comes with the first secure
Rust code in EXP-C4.3. Adding it here would change the build and the location of the code at once, and step 1 could no longer compare the bytes.

## Platform management

Signing does not pass through PMI. PMI and the boot configuration only provide access:

| Chip            | What must be in place                                                                                                   | What `csti` checks                                                    |
| --------------- | ----------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------- |
| STM32MP2        | RIF keeps the crypto peripherals and their clocks with TF-M                                                             | No `[peripheral]` table gives one of them to firmware                 |
| i.MX 95 and 952 | The System Manager grants the M7 `MU_ELE5` and a page that the M7 and ELE can write. SCMI uses another mailbox, `MU5_A` | The grants are in the configuration that TCH-A2 generates, or printed |
| i.MX 93         | The secure side keeps the mailbox and its buffer                                                                        | `secure_stage = false` is refused                                     |

## Limits

- **On i.MX 95 and 952 nothing separates the firmware from ELE.** Any code in it can use the keys that it can reach.
- **On i.MX 93, Linux loads the M33 image, which contains the secure code.** Someone who controls Linux can load a different one. Until
  something outside Linux checks that image, the secure side protects against faults in the firmware and not against a compromised Linux.
- **On i.MX 93, NXP's boot firmware lets Linux read the M33's secure RAM and reach its ELE mailbox.** The secure runtime must close both
  ([rule 7](#secure-code-on-imx-93)). Today's stage does, [checked on the FRDM-IMX93](../verification/log/jan-2-secure-link.md#closed-stage-run). So does the stage of the C firmware example for RPMsg.
- **Linux can always read the secure code,** since it loads it. The code must not contain secrets.
- ELE or TF-M still never returns the key itself.

These limits go into the user documentation with the first release of `hsm`.

## Order

1. Run one sealed Rust function on the FRDM-IMX93, entered from non-secure code. Done (2027-01-02).
2. [Move the stage](#moving-the-stage) to `consortium-runtime-secure` with no change in behavior, and repeat its board runs.
3. Confirm the mailbox access, a buffer that ELE can write and the reply interrupt (EXP-C3.5). Done (2027-01-02).
4. Add the sealed link step and the ELE calls on i.MX 93 (EXP-C4.3).
5. Add the signing service, on i.MX 95 directly and on i.MX 93 through the secure side.

## Open questions

- How the M33 image can be checked before it starts, and by what.
- How large the secure slot must be for the ELE service.
- Whether one core may use two providers. The format allows it, since each entry has its own name.
