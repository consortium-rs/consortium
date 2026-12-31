# consortium-hmi-webkit

Linux kiosk applications using Cog and WPE WebKit.

Select `engine = "cog"` in `[hmi]`. Generated builds use
`CONSORTIUM_HMI_DIST` for packaged content and may use
`CONSORTIUM_HMI_DEBUG_URL` in debug builds.

```rust,ignore
use consortium_hmi_webkit::{Bridge, KioskApp};

let mut bridge = Bridge::new();
bridge.handle("ping", |_| r#""pong""#.into());
let app = KioskApp::new("my-kiosk", None, None)?;
app.attach_bridge(bridge)?;
app.load()?;
```

Attach the bridge within a Tokio runtime or pass a handle to
`attach_bridge_with_runtime`. Drive the GLib main loop on the UI thread.

Build on Linux with `pkg-config`, libclang and development files for WPE
WebKit 2.0, WPE, GLib/GIO and libsoup 3. Generate the local API reference
with `cargo doc -p consortium-hmi-webkit --no-deps` in that environment.

[Guide](https://book.csti.dev/content/reference/expansion/index.html#user-interfaces)

License: Apache-2.0
