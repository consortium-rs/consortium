# consortium-hmi

Shared input events and a command bridge for Consortium user interfaces.

Register application services once and pass the bridge to the WebKit or
PocketJS adapter. Handlers receive a JSON payload string and return JSON.

```rust
use consortium_hmi::Bridge;

let mut bridge = Bridge::new();
bridge.handle("ping", |_| r#""pong""#.to_owned());
let request = bridge.dispatch(r#"{"id":1,"cmd":"ping","payload":null}"#).unwrap();
assert_eq!(request.id, 1);
```

Dispatch creates a future. The adapter polls `request.response` to run the
handler and deliver the response. No executor is required by the bridge.

For firmware forwarding input over IPC, disable default features and use
`input::InputEvent` and `input::InputSource` without the command registry.

[API reference](https://docs.rs/consortium-hmi) · [Guide](https://book.csti.dev/content/reference/expansion/index.html#user-interfaces)

License: Apache-2.0
