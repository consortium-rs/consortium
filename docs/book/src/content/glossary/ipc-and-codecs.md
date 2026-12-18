# IPC and Codecs

**Sender / Receiver**  
Typed, directed endpoints. `Sender<T, ...>` sends one message type;
`Receiver<T, ...>` receives one message type.

**`Chan`**  
A validated identifier in the signaling or framing namespace, such as an MU line, IPCC
channel, or logical UART channel.

**Codec**  
A serialization family that converts typed values to and from bytes. Consortium
supports postcard, prost, and rkyv families behind features.

**`CodecFor<T>`**  
The codec contract for a particular message type. Its `Decoded<'buf>` associated type
supports both owned decoding and values that borrow the receive buffer.

**`Connect`**  
The one-time asynchronous readiness rendezvous between peers. It runs after transport
construction, before traffic, and before splitting a full-duplex transport.

**Descriptor**  
Metadata at the start of a shared-memory structure. The `CIPC` descriptor identifies
the IPC protocol and records the layout the peer must validate.

**Doorbell**  
A signaling mechanism that wakes or notifies another processor without carrying the
message payload. Implementations include STM32 IPCC/HSEM, i.MX MU, and GPIO.

**`IpcSafe`**  
A marker trait and derive macro for types that may cross an IPC boundary. The derive
rejects address-space-local or word-size-dependent fields such as pointers, references,
function pointers, `usize`, and `isize`. The derive also implements `Schema`.

**MTU**  
Maximum transfer unit: the largest encoded payload a channel can carry. It also sizes
the channel's fixed scratch buffer.

**`Schema`**  
A message type's structural fingerprint (field names, types, order and enum variants).
`Connect` compares the channel's combined fingerprint with the peer's and refuses a
mismatch, so two sides built from different message crates fail instead of
misreading each other. `#[derive(IpcSafe)]` implements it; types that cannot be
`IpcSafe`, such as `prost` messages, take `#[derive(Schema)]`.

**Primary / Secondary**  
Compile-time side markers used by shared-memory IPC. The primary publishes the
descriptor; the secondary validates and acknowledges it. They are protocol roles, not
processor priorities.

**`Protocol`**  
A trait naming one endpoint's sent message type (`Tx`), received message type (`Rx`),
and the codec for both. A generated channel marker implements it.

**`Decoded<'_>`**  
The value returned by `recv()`: the codec's decoded representation, an owned `T` for
postcard and prost or a borrowed archive for rkyv, which holds the receiver's buffer
until it is dropped.

**Region**  
A shared-memory abstraction with an address, length, and explicit cache-maintenance
semantics. Current region types include SRAM, DDR, and a virtual serial region.

**Slot**  
A shared-memory area holding one directional message and its protocol metadata.

**`Split`**  
A trait for a full-duplex transport that separates into an owned send half and an owned
receive half, so a `Sender` and a `Receiver` can each hold one.

**Transceiver**  
A bidirectional typed endpoint, `Transceiver<P, Tr>`: a `Sender` and a `Receiver` over
the halves of a `Split` transport `Tr`, typed by a `Protocol` `P`.

**Transport**  
The byte-moving layer beneath a channel. `SendTransport` and `RecvTransport` model its
directional halves; a full-duplex link implements both.

**Type-A / Type-B IPC**  
Informal project categories. Type-A uses a separate doorbell, as shared-memory IPC does.
Type-B is transport-coupled: UART byte arrival or CAN frame arrival is the notification,
so no doorbell or processor side is required.
