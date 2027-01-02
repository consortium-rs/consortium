// Copyright 2026-2027 Ethan Wu
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.
//
// SPDX-License-Identifier: Apache-2.0

//! Run PocketJS interfaces with a native, CPU-rendered Consortium backend.
//!
//! Use [`PocketApp::from_env`] for a staged application or [`PocketApp::from_files`]
//! for explicit bundle paths. Drive input and JavaScript on the owning thread.
//! Service responses are delivered at frame boundaries.
//!
//! [`FrameRenderer`] writes RGBA8 or XRGB8888 pixels into a caller-owned buffer.
//! Enable `shell` for the optional desktop window.
//!
//! [Consortium guide](https://book.csti.dev/content/reference/expansion/index.html#user-interfaces)

mod error;
mod pad;
mod render;
mod service;

use std::{fs, path::Path};

use pocket_guest_rquickjs::RquickjsGuest;
use pocket_runtime::{
    Guest, GuestEnvironment, GuestFrame, OpContext, RuntimeError, generated_ops::BINDING_GENERATION,
};
use rquickjs::Value;

use consortium_hmi::Bridge;
use service::PocketService;

pub use consortium_hmi::input::{
    ButtonCode, InputEvent, InputSource, PointerButton, ScrollAxis, SliceSource, TouchPhase,
};
pub use error::{PocketError, Result};
pub use pad::{MAX_CONTACTS, MAX_COORD, POINTER_CONTACT_ID, PadState};
pub use pocketjs_core::Ui;
pub use render::FrameRenderer;

#[cfg(feature = "shell")]
mod shell;
#[cfg(feature = "shell")]
pub use shell::{ShellConfig, run};

/// Guest frames and core ticks per second.
///
/// The guest runs one frame per core tick, so `after(seconds)` in the bundle
/// and the core's animation clock agree.
const TICK_HZ: u32 = 60;

/// PocketJS host identity and logical display configuration.
#[derive(Clone, Debug)]
pub struct PocketConfig {
    /// Logical UI size used by `pocketjs-core`.
    pub logical_size: (u32, u32),
    /// Target identity published as `ui.__host`.
    pub host_target: String,
}

impl Default for PocketConfig {
    fn default() -> Self {
        Self {
            logical_size: (480, 272),
            host_target: "desktop".into(),
        }
    }
}

impl PocketConfig {
    /// Creates the runtime configuration injected from `Consortium.toml` by
    /// `csti build`.
    pub fn from_env() -> Result<Self> {
        let width = parse_logical_dimension(
            "CONSORTIUM_HMI_LOGICAL_WIDTH",
            option_env!("CONSORTIUM_HMI_LOGICAL_WIDTH"),
        )?;
        let height = parse_logical_dimension(
            "CONSORTIUM_HMI_LOGICAL_HEIGHT",
            option_env!("CONSORTIUM_HMI_LOGICAL_HEIGHT"),
        )?;
        Ok(Self {
            logical_size: (width, height),
            ..Self::default()
        })
    }
}

/// A PocketJS guest, retained UI core, and Consortium service adapter.
///
/// `PocketApp` is intentionally single-threaded. The display/event-loop thread
/// owns it; Tokio handlers run elsewhere and return through a channel drained
/// by [`frame`](Self::frame) or [`pump_bridge`](Self::pump_bridge).
pub struct PocketApp {
    guest: RquickjsGuest,
    ops: OpContext,
    service: PocketService,
    logical_size: (u32, u32),
    pad: PadState,
}

impl PocketApp {
    /// Creates an application from an in-memory PocketJS bundle and pak.
    pub fn new(
        bundle: &str,
        pak: &[u8],
        bridge: Bridge,
        runtime: tokio::runtime::Handle,
        config: PocketConfig,
    ) -> Result<Self> {
        if config.logical_size.0 == 0 || config.logical_size.1 == 0 {
            return Err(PocketError::ZeroViewport);
        }
        // The guest's packed-contact wire format carries 10 bits per axis, so a
        // larger viewport would silently clamp every pointer and touch past
        // 1023 onto the edge — the UI would render at full size with its right
        // and bottom unreachable. Refuse it at construction instead.
        if config.logical_size.0 > pad::MAX_COORD || config.logical_size.1 > pad::MAX_COORD {
            return Err(PocketError::ViewportTooLarge {
                width: config.logical_size.0,
                height: config.logical_size.1,
                max: pad::MAX_COORD,
            });
        }
        if config.host_target.is_empty() {
            return Err(PocketError::InvalidHostContract);
        }

        let mut ui = Ui::new();
        ui.set_viewport(config.logical_size.0 as f32, config.logical_size.1 as f32);
        ui.set_tick_rate(TICK_HZ);
        let ops = OpContext::from_ui(ui);
        // Styles and font atlases go to the core and images upload as
        // textures before the guest mounts, so `ui.__textures` names them.
        let assets = ops
            .install_assets(pak)
            .map_err(|e| runtime_error("installing PocketJS asset pack", e))?;
        let environment = GuestEnvironment {
            host: &config.host_target,
            host_abi: BINDING_GENERATION,
            tick_hz: TICK_HZ,
            sim_hz: TICK_HZ,
            viewport: [config.logical_size.0, config.logical_size.1],
            auxiliary_viewport: None,
            auxiliary_root: -1,
            raster_density: 1,
            heap_limit: 0,
            pak,
            worker_javascript: &[],
            assets: Some(&assets),
        };

        let mut guest = RquickjsGuest::default();
        guest
            .initialize(ops.clone(), &environment)
            .map_err(|e| guest_error(&guest, "creating PocketJS QuickJS guest", e))?;
        let service = PocketService::mount(&mut guest, bridge, runtime)?;
        guest
            .evaluate(bundle.as_bytes())
            .map_err(|e| guest_error(&guest, "evaluating PocketJS application bundle", e))?;
        let has_frame = guest
            .with(|ctx| {
                ctx.globals()
                    .get::<_, Value>("frame")
                    .is_ok_and(|frame| frame.is_function())
            })
            .unwrap_or(false);
        if !has_frame {
            return Err(PocketError::MissingFrame);
        }

        Ok(Self {
            guest,
            ops,
            service,
            logical_size: config.logical_size,
            pad: PadState::new(),
        })
    }

    /// Loads a UTF-8 bundle and binary pak from disk.
    pub fn from_files(
        bundle: impl AsRef<Path>,
        pak: impl AsRef<Path>,
        bridge: Bridge,
        runtime: tokio::runtime::Handle,
        config: PocketConfig,
    ) -> Result<Self> {
        let bundle_path = bundle.as_ref();
        let pak_path = pak.as_ref();
        let bundle = fs::read_to_string(bundle_path).map_err(|source| PocketError::ReadBundle {
            path: bundle_path.to_path_buf(),
            source,
        })?;
        let pak = fs::read(pak_path).map_err(|source| PocketError::ReadPak {
            path: pak_path.to_path_buf(),
            source,
        })?;
        Self::new(&bundle, &pak, bridge, runtime, config)
    }

    /// Loads the app from the bundle+pak paths the Consortium builder injected.
    ///
    /// Reads the bundle, pak, and logical viewport variables set at the
    /// application's compile time by `csti build` for a
    /// `[hmi] engine = "pocket"` manifest. The artifact values are the on-target
    /// install paths (`{deploy_root}/hmi/<app>.{js,pak}`); the viewport comes
    /// from `[hmi.logical]`. Returns
    /// [`PocketError::Unconfigured`] when a variable is absent, e.g. a plain
    /// `cargo build` outside the pipeline.
    pub fn from_env(bridge: Bridge, runtime: tokio::runtime::Handle) -> Result<Self> {
        let bundle = option_env!("CONSORTIUM_HMI_POCKET_BUNDLE")
            .ok_or(PocketError::Unconfigured("CONSORTIUM_HMI_POCKET_BUNDLE"))?;
        let pak = option_env!("CONSORTIUM_HMI_POCKET_PAK")
            .ok_or(PocketError::Unconfigured("CONSORTIUM_HMI_POCKET_PAK"))?;
        Self::from_files(bundle, pak, bridge, runtime, PocketConfig::from_env()?)
    }

    /// Runs one guest turn and advances the retained UI core once.
    ///
    /// Completed Consortium commands are delivered before `frame()`, so
    /// PocketJS's effect shell observes them at the next frame boundary.
    pub fn frame(&mut self, buttons: u32, analog: u32) -> Result<usize> {
        self.frame_with_touches(buttons, analog, &[])
    }

    /// Runs one guest turn carrying touch contacts, and advances the UI once.
    ///
    /// `touches` holds packed contacts in the guest's wire format; build it
    /// with [`PadState::touches`]. Each new contact is hit-tested once against
    /// the committed layout, and the node id rides along as the frame's touch
    /// hits until that contact lifts.
    pub fn frame_with_touches(
        &mut self,
        buttons: u32,
        analog: u32,
        touches: &[u32],
    ) -> Result<usize> {
        let delivered = self.pump_bridge()?;
        let mut hits = [0i32; pad::MAX_CONTACTS];
        let count = self
            .ops
            .core_mut()
            .map_err(|e| runtime_error("resolving PocketJS touch hits", e))?
            .ui
            .touch_hits(touches, &mut hits);
        let surfaces = [0u8; pad::MAX_CONTACTS];
        let frame = GuestFrame {
            buttons,
            analog,
            touches,
            hits: &hits[..count],
            touch_surfaces: &surfaces[..count],
            right_analog: pad::ANALOG_CENTER,
            axis_deltas: &[],
            motion: None,
            text: &[],
            // The pointer reaches the guest as a contact (see `pad`). Without
            // exact positions the guest reads coordinates from the packed words.
            pointer: None,
            scroll: [0.0; 2],
            touch_positions: &[],
        };
        self.guest
            .frame(&frame)
            .map_err(|e| guest_error(&self.guest, "running PocketJS guest frame", e))?;
        self.ops
            .core_mut()
            .map_err(|e| runtime_error("ticking the PocketJS UI core", e))?
            .ui
            .tick();
        Ok(delivered)
    }

    /// Runs one frame with a centered analog input.
    pub fn frame_buttons(&mut self, buttons: u32) -> Result<usize> {
        self.frame(buttons, pad::ANALOG_CENTER)
    }

    /// Folds one backend-neutral [`InputEvent`] into the pending pad state.
    ///
    /// Events accumulate until the next [`frame_pad`](Self::frame_pad) (or
    /// [`frame_from`](Self::frame_from)) delivers the held state to the guest,
    /// so callers apply events as they arrive from any [`InputSource`] and let
    /// the frame boundary do the delivery.
    pub fn apply_input(&mut self, event: &InputEvent) {
        self.pad.apply(event);
    }

    /// Runs one frame using the accumulated input state.
    ///
    /// Delivers held buttons, analog, and any live touch/pointer contacts, then
    /// retires the edges this frame carried so a click shorter than one frame
    /// reaches the guest exactly once.
    pub fn frame_pad(&mut self) -> Result<usize> {
        let mut packed = [0u32; pad::MAX_CONTACTS];
        let n = self.pad.touches(&mut packed);
        let delivered =
            self.frame_with_touches(self.pad.buttons(), self.pad.analog(), &packed[..n]);
        // Retire edges even when the guest frame failed: the input has been
        // consumed either way, and latching it would replay the click.
        self.pad.end_frame();
        delivered
    }

    /// Drains an [`InputSource`] into the pad state, then runs one frame.
    ///
    /// This is the source-agnostic driver: a winit shell, a `libinput` reader,
    /// or an IPC receiver carrying events from a real-time core all present as
    /// an [`InputSource`], and the guest sees only the folded frame.
    pub fn frame_from(&mut self, source: &mut impl InputSource) -> Result<usize> {
        while let Some(event) = source.poll_event() {
            self.pad.apply(&event);
        }
        self.frame_pad()
    }

    /// Delivers every currently completed Consortium command to QuickJS.
    ///
    /// Window hosts normally use [`frame`](Self::frame). Headless tests may
    /// call this directly when they need to observe an async completion without
    /// advancing virtual time.
    pub fn pump_bridge(&mut self) -> Result<usize> {
        self.service.pump(&mut self.guest)
    }

    /// Evaluates an additional global script, useful for diagnostics and hot
    /// reload prototypes. Promise jobs the script queues run before it returns.
    pub fn eval(&mut self, source: &str) -> Result<()> {
        self.guest
            .evaluate(source.as_bytes())
            .map_err(|e| guest_error(&self.guest, "evaluating PocketJS script", e))
    }

    /// Borrows the retained UI core, e.g. to draw its DrawList or read its
    /// resources. Use [`FrameRenderer`] for pixels.
    pub fn with_ui<R>(&self, f: impl FnOnce(&mut Ui) -> R) -> Result<R> {
        let mut core = self
            .ops
            .core_mut()
            .map_err(|e| runtime_error("borrowing the PocketJS UI core", e))?;
        Ok(f(&mut core.ui))
    }

    /// Logical UI size the guest renders at, in PocketJS units.
    ///
    /// A window shell rasterizes at an integer multiple of this and scales the
    /// result to the physical surface, so the UI is DPI-independent.
    pub fn logical_size(&self) -> (u32, u32) {
        self.logical_size
    }
}

/// Wraps a guest failure with the engine message the guest recorded for it.
fn guest_error(guest: &RquickjsGuest, context: &'static str, error: RuntimeError) -> PocketError {
    let detail = guest
        .last_error()
        .map_or_else(|| format!("{error:?}"), str::to_owned);
    PocketError::host(context, detail)
}

/// Wraps a `pocket-runtime` failure, which carries no message of its own.
fn runtime_error(context: &'static str, error: RuntimeError) -> PocketError {
    PocketError::host(context, format!("{error:?}"))
}

fn parse_logical_dimension(name: &'static str, value: Option<&str>) -> Result<u32> {
    let value = value.ok_or(PocketError::Unconfigured(name))?;
    let dimension = value.parse::<u32>().map_err(|_| {
        PocketError::InvalidConfiguration(format!(
            "{name} must be an unsigned integer, got {value:?}"
        ))
    })?;
    if dimension == 0 {
        return Err(PocketError::InvalidConfiguration(format!(
            "{name} must be non-zero"
        )));
    }
    Ok(dimension)
}

#[cfg(test)]
mod tests {
    use std::{sync::mpsc, time::Duration};

    use super::*;

    #[test]
    fn routes_bridge_response_into_quickjs() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .build()
            .unwrap();
        let (called_tx, called_rx) = mpsc::channel();
        let mut bridge = Bridge::new();
        bridge.handle("echo", move |payload| {
            called_tx.send(()).unwrap();
            payload
        });

        let mut app = PocketApp::new(
            r#"
              globalThis.answer = null;
              globalThis.frame = () => {};
              globalThis.__BRIDGE__.invoke("echo", { ok: true })
                .then(value => { globalThis.answer = value; });
            "#,
            &[],
            bridge,
            runtime.handle().clone(),
            PocketConfig::default(),
        )
        .unwrap();

        called_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(app.pump_bridge().unwrap(), 1);
        app.eval(r#"if (answer?.ok !== true) throw new Error("missing bridge response");"#)
            .unwrap();
        app.eval(&format!(
            r#"if (ui.__host !== "desktop" || ui.__hostAbi !== {BINDING_GENERATION}) throw new Error("bad host contract");"#
        ))
        .unwrap();
    }

    #[test]
    fn validates_host_configuration() {
        let runtime = tokio::runtime::Builder::new_multi_thread().build().unwrap();
        let error = PocketApp::new(
            "globalThis.frame = () => {};",
            &[],
            Bridge::new(),
            runtime.handle().clone(),
            PocketConfig {
                logical_size: (0, 272),
                ..PocketConfig::default()
            },
        )
        .err()
        .unwrap();
        assert!(error.to_string().contains("viewport"));
    }

    #[test]
    fn rejects_a_viewport_the_contact_format_cannot_address() {
        let runtime = tokio::runtime::Builder::new_multi_thread().build().unwrap();
        // 1920x1080 is a perfectly ordinary kiosk panel and the UI would render
        // at that size, but every contact past 1023 would clamp to the edge,
        // leaving most of the surface unreachable by pointer or touch. Fail
        // loudly at construction rather than mis-mapping input at runtime.
        let error = PocketApp::new(
            "globalThis.frame = () => {};",
            &[],
            Bridge::new(),
            runtime.handle().clone(),
            PocketConfig {
                logical_size: (1920, 1080),
                ..PocketConfig::default()
            },
        )
        .err()
        .unwrap();
        let message = error.to_string();
        assert!(message.contains("1920x1080"), "{message}");
        assert!(message.contains(&MAX_COORD.to_string()), "{message}");

        // The largest addressable viewport is still accepted.
        assert!(
            PocketApp::new(
                "globalThis.frame = () => {};",
                &[],
                Bridge::new(),
                runtime.handle().clone(),
                PocketConfig {
                    logical_size: (MAX_COORD, MAX_COORD),
                    ..PocketConfig::default()
                },
            )
            .is_ok()
        );
    }

    #[test]
    fn parses_pipeline_logical_dimensions() {
        assert_eq!(parse_logical_dimension("WIDTH", Some("800")).unwrap(), 800);
        assert!(parse_logical_dimension("WIDTH", Some("0")).is_err());
        assert!(parse_logical_dimension("WIDTH", Some("wide")).is_err());
        assert!(parse_logical_dimension("WIDTH", None).is_err());
    }
}
