# consortium-hmi-pocket

Run PocketJS interfaces with a native, CPU-rendered Consortium backend.

Select `engine = "pocket"` under `[hmi]`. The builder uses Bun to produce
matching `<app>.js` and `<app>.pak` files and stages them under `dist/hmi/`.
Keep the JavaScript framework and Rust PocketJS packages on matching versions.
This crate requires Rust 1.93 or later.

## Render a frame

Supply an input source and run the UI on its owning thread. Tokio handles
application services. The renderer writes into a reusable pixel buffer.

```rust,ignore
use consortium_hmi::Bridge;
use consortium_hmi_pocket::{FrameRenderer, PocketApp};

let mut bridge = Bridge::new();
bridge.handle("ping", |_| r#""pong""#.into());

// Loads the bundle+pak pair the builder injected.
let mut app = PocketApp::from_env(bridge, tokio::runtime::Handle::current())?;

let mut renderer = FrameRenderer::new(1)?;
let (width, height) = renderer.size(&app);
let mut frame = vec![0; (width * height * 4) as usize];
loop {
    app.frame_from(&mut source)?;                  // drain input, deliver responses, run JS, tick
    renderer.render_xrgb_into(&app, &mut frame)?;  // DrawList -> XRGB8888 pixels
}
```

The optional `shell` feature adds a `winit` window. Direct DRM/KMS display
and seat management are outside the current backend.

[API reference](https://docs.rs/consortium-hmi-pocket) · [Guide](https://book.csti.dev/content/reference/expansion/index.html#user-interfaces)

License: Apache-2.0
