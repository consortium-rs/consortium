// Copyright 2026 Ethan Wu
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

//! PocketJS HMI and its HIL stages (`../Consortium.hmi.toml` only).
//!
//! Compiled in when `csti build` injects a PocketJS bundle (see `build.rs`).
//! The UI in `../hmi` polls the `status` bridge command for the latest CM7
//! reading (with its measured frame rate, the reading's age and the uptime)
//! and reports what it observed through the `hil` command; each
//! report becomes one stage line, beside the A-/M-stages:
//!
//! | Stage | Meaning                                                           |
//! | ----- | ----------------------------------------------------------------- |
//! | H1    | a Wayland compositor socket is present                            |
//! | H2    | the bundle and pak loaded into the PocketJS runtime               |
//! | H3    | the UI mounted (its first frame ran)                              |
//! | H4    | the UI received a CM7 reading over the bridge and is showing it   |
//! | H5    | the UI sustained 600 frames at 30 fps or more, readings advancing |
//!
//! Every UI frame the shell runs is presented to the window before the next,
//! and a failed present ends the shell, so the UI's frame count is the
//! presented frame count.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use consortium_hmi::Bridge;
use consortium_hmi_pocket::{PocketApp, ShellConfig, run};
use consortium_runtime_app::log::{error, info, warn};

use crate::Status;

/// The UI reports its frame count once, after this many frames.
const FRAMES_REPORTED: u64 = 600;
/// Slowest sustained rate H5 accepts. The shell paces itself at 60 Hz.
const MIN_FPS: f64 = 30.0;

/// Runs the HMI on the calling thread until its window closes or a frame
/// fails. Returns `false` on failure, after printing the failing stage.
pub fn run_blocking(state: Arc<Mutex<Option<Status>>>) -> bool {
    match wayland_socket() {
        Ok(socket) => info!("HIL H1 PASS Wayland socket {}", socket.display()),
        Err(why) => {
            error!("HIL H1 FAIL {}", why);
            return false;
        }
    }

    let bridge = bridge(state);
    let app = match PocketApp::from_env(bridge, tokio::runtime::Handle::current()) {
        Ok(app) => app,
        Err(e) => {
            error!("HIL H2 FAIL loading the PocketJS app: {}", chain(&e));
            return false;
        }
    };
    let (width, height) = app.logical_size();
    info!(
        "HIL H2 PASS loaded {} (logical {}x{})",
        option_env!("CONSORTIUM_HMI_POCKET_BUNDLE").unwrap_or("?"),
        width,
        height
    );

    // Fullscreen, so Weston's desktop shell hides its panel; the manifest's
    // 512x300 then fills the FRDM's 1024x600 panel at exactly 2x. `size` only
    // matters if the compositor refuses fullscreen.
    let config = ShellConfig {
        title: "melt-pot".into(),
        size: (width * 2, height * 2),
        resizable: false,
        decorations: false,
        fullscreen: true,
    };
    match tokio::task::block_in_place(|| run(app, config)) {
        Ok(()) => {
            info!("melt-pot: HMI window closed");
            true
        }
        Err(e) => {
            error!("HIL H5 FAIL the shell stopped: {}", chain(&e));
            false
        }
    }
}

/// The compositor socket the shell will connect to, as libwayland resolves it.
fn wayland_socket() -> Result<PathBuf, String> {
    let display = std::env::var_os("WAYLAND_DISPLAY").unwrap_or_else(|| "wayland-0".into());
    let display = PathBuf::from(display);
    let socket = if display.is_absolute() {
        display
    } else {
        let runtime = std::env::var_os("XDG_RUNTIME_DIR")
            .ok_or("XDG_RUNTIME_DIR is unset (Weston's is /run/user/0)")?;
        PathBuf::from(runtime).join(display)
    };
    if socket.exists() {
        Ok(socket)
    } else {
        Err(format!(
            "no Wayland socket at {} (is Weston running? it exits with no display attached)",
            socket.display()
        ))
    }
}

/// The two commands the UI calls.
fn bridge(state: Arc<Mutex<Option<Status>>>) -> Bridge {
    let mut bridge = Bridge::new();

    // `status` takes `{ frame }`, the UI's frame count, and answers with the
    // latest reading plus what only wall time can tell: the UI's real frame
    // rate (PocketJS's own clock is virtual and always reads 60 Hz), how long
    // ago the reading last changed, and the application's uptime.
    let latest = Arc::clone(&state);
    let meter = Mutex::new(Meter::new());
    bridge.handle("status", move |payload| {
        let request: serde_json::Value = serde_json::from_str(&payload).unwrap_or_default();
        let reading = latest.lock().unwrap().clone();
        let mut meter = meter.lock().unwrap();
        let now = Instant::now();
        let fps = meter.frame(now, request["frame"].as_u64().unwrap_or(0));
        let age_ms = meter.reading(now, reading.as_ref().map(|r| r.seq));
        serde_json::json!({
            "reading": reading,
            "fps": fps,
            "age_ms": age_ms,
            "uptime_ms": meter.started.elapsed().as_millis() as u64,
        })
        .to_string()
    });

    let mounted_at: Mutex<Option<(Instant, Option<u32>)>> = Mutex::new(None);
    bridge.handle("hil", move |payload| {
        let report: serde_json::Value = serde_json::from_str(&payload).unwrap_or_default();
        let seq_now = state.lock().unwrap().as_ref().map(|s| s.seq);
        match report["stage"].as_str() {
            Some("mounted") => {
                *mounted_at.lock().unwrap() = Some((Instant::now(), seq_now));
                info!("HIL H3 PASS UI mounted");
            }
            Some("reading") => info!(
                "HIL H4 PASS UI shows CM7 reading seq={} temp_mdc={}",
                report["seq"], report["temperature_mdc"]
            ),
            Some("frames") => frames(&report, mounted_at.lock().unwrap().as_ref(), seq_now),
            other => warn!("melt-pot: unknown HIL report from the UI: {:?}", other),
        }
        "null".into()
    });
    bridge
}

/// Wall-clock measurements behind the `status` command.
struct Meter {
    started: Instant,
    /// `(when, UI frame count)` over the last second of polls.
    frames: VecDeque<(Instant, u64)>,
    /// The last sequence number served, and when it first was.
    seq: Option<(u32, Instant)>,
}

impl Meter {
    fn new() -> Self {
        Self {
            started: Instant::now(),
            frames: VecDeque::new(),
            seq: None,
        }
    }

    /// The UI's frame rate over the last second, once two polls span time.
    fn frame(&mut self, now: Instant, frame: u64) -> Option<f64> {
        self.frames.push_back((now, frame));
        while self.frames.len() > 2 && now.duration_since(self.frames[0].0) > Duration::from_secs(1)
        {
            self.frames.pop_front();
        }
        let (t0, f0) = *self.frames.front()?;
        let secs = now.duration_since(t0).as_secs_f64();
        (secs > 0.0 && frame > f0).then(|| (frame - f0) as f64 / secs)
    }

    /// Milliseconds since the served reading changed.
    fn reading(&mut self, now: Instant, seq: Option<u32>) -> Option<u64> {
        let seq = seq?;
        match self.seq {
            Some((last, _)) if last == seq => {}
            _ => self.seq = Some((seq, now)),
        }
        self.seq
            .map(|(_, at)| now.duration_since(at).as_millis() as u64)
    }
}

/// H5: the sustained frame rate, and whether the UI kept up with the CM7.
fn frames(
    report: &serde_json::Value,
    mounted: Option<&(Instant, Option<u32>)>,
    seq_now: Option<u32>,
) {
    let count = report["frames"].as_u64().unwrap_or(0);
    let polls = report["polls"].as_u64().unwrap_or(0);
    let ui_seq = report["seq"].as_i64().unwrap_or(-1);
    let Some((at, seq_at_mount)) = mounted else {
        error!("HIL H5 FAIL frame report before the UI mounted");
        return;
    };
    let secs = at.elapsed().as_secs_f64();
    let fps = count as f64 / secs;
    // Readings advance when the UI shows a sequence number past the one the
    // CA55 held when the UI mounted (or any reading, if it held none).
    let advancing = match seq_at_mount {
        Some(start) => ui_seq > i64::from(*start),
        None => ui_seq >= 0,
    };
    let summary = format!(
        "{count} frames in {secs:.1}s ({fps:.1} fps), {polls} polls, UI seq={ui_seq} \
         CA55 seq={seq_now:?}"
    );
    if count < FRAMES_REPORTED || fps < MIN_FPS {
        error!("HIL H5 FAIL {} (needs {} fps)", summary, MIN_FPS);
    } else if !advancing {
        error!(
            "HIL H5 FAIL {}: the displayed reading never advanced",
            summary
        );
    } else {
        info!("HIL H5 PASS {}", summary);
    }
}

fn chain(error: &dyn std::error::Error) -> String {
    let mut out = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        out.push_str(": ");
        out.push_str(&cause.to_string());
        source = cause.source();
    }
    out
}
