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

//! OP-TEE client and its HIL stages (`../Consortium.tee.toml` only).
//!
//! Compiled in when `csti build` injects the `[tee]` UUID (see `build.rs`).
//! One thread owns the TEEC context and the session on the melt-pot TA, so the
//! receive loop only holds a channel to it:
//!
//! | Stage | Meaning                                                           |
//! | ----- | ----------------------------------------------------------------- |
//! | T1    | `/dev/tee0` is present and `tee-supplicant` is running            |
//! | T2    | the signed TA is installed as `/lib/optee_armtz/<uuid>.ta`        |
//! | T3    | a TEEC context and a session on the TA opened                     |
//! | T4    | `check_temperature` gives the expected verdict at and past both   |
//! |       | limits (known answers)                                            |
//! | T5    | the TA judged 10 live CM7 readings, each agreeing with the        |
//! |       | software range                                                    |

use std::path::Path;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use consortium_runtime_app::log::{error, info};
use optee_teec::{Context, Session, Uuid};

/// The TA's range (`ta/src/lib.rs`), which the known answers probe and the
/// live readings are cross-checked against.
const TEMP_LIMIT_LO: i32 = -20_000;
const TEMP_LIMIT_HI: i32 = 85_000;
const SOFT_RANGE: std::ops::RangeInclusive<i32> = TEMP_LIMIT_LO..=TEMP_LIMIT_HI;

/// `(milli-degrees C, expected verdict)`: inside, both limits, one past each.
const KNOWN_ANSWERS: [(i32, bool); 6] = [
    (25_000, true),
    (TEMP_LIMIT_LO, true),
    (TEMP_LIMIT_HI, true),
    (TEMP_LIMIT_LO - 1, false),
    (TEMP_LIMIT_HI + 1, false),
    (100_000, false),
];

/// Live readings T5 waits for.
const LIVE_READINGS: u32 = 10;

const UUID: &str = env!("CONSORTIUM_TEE_UUID");

type Request = (i32, mpsc::SyncSender<Result<bool, String>>);

/// A handle on the TEE thread.
pub struct Tee {
    requests: mpsc::Sender<Request>,
}

static JUDGED: AtomicU32 = AtomicU32::new(0);
static DISAGREED: AtomicU32 = AtomicU32::new(0);
static LATENCY_NS: AtomicU64 = AtomicU64::new(0);

impl Tee {
    /// Runs T1–T4 and starts the TEE thread. `None` (after printing the failing
    /// stage) when the TA cannot be reached; the caller then falls back to the
    /// software range.
    pub fn start() -> Option<Self> {
        let supplicant = supplicant_running();
        match (Path::new("/dev/tee0").exists(), supplicant) {
            (true, true) => info!("HIL T1 PASS /dev/tee0 present, tee-supplicant running"),
            (false, _) => {
                error!("HIL T1 FAIL no /dev/tee0 (is the OP-TEE driver probed?)");
                return None;
            }
            (true, false) => {
                error!("HIL T1 FAIL /dev/tee0 present but no tee-supplicant process");
                return None;
            }
        }

        let ta = format!("/lib/optee_armtz/{UUID}.ta");
        if Path::new(&ta).exists() {
            info!("HIL T2 PASS TA installed: {}", ta);
        } else {
            error!(
                "HIL T2 FAIL {} is missing (run.sh installs it from <dist>/ta)",
                ta
            );
            return None;
        }

        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        let (requests, served) = mpsc::channel::<Request>();
        std::thread::Builder::new()
            .name("melt-pot-tee".into())
            .spawn(move || {
                let Some(mut session) = open() else {
                    let _ = ready_tx.send(false);
                    return;
                };
                let _ = ready_tx.send(known_answers(&mut session));
                for (temperature_mdc, reply) in served {
                    let _ = reply.send(
                        melt_pot_imx95_ta::call_check_temperature(&mut session, temperature_mdc)
                            .map_err(|e| e.to_string()),
                    );
                }
            })
            .ok()?;
        ready_rx
            .recv_timeout(Duration::from_secs(10))
            .unwrap_or(false)
            .then_some(Self { requests })
    }

    /// Asks the TA whether `temperature_mdc` is within limits.
    fn ask(&self, temperature_mdc: i32) -> Result<bool, String> {
        let (reply, verdict) = mpsc::sync_channel(1);
        self.requests
            .send((temperature_mdc, reply))
            .map_err(|_| "the TEE thread has stopped".to_string())?;
        verdict
            .recv_timeout(Duration::from_secs(2))
            .map_err(|_| "no verdict from the TEE thread within 2 s".to_string())?
    }

    /// T5: the TA's verdict on one live reading, cross-checked against the
    /// software range. A failed call falls back to that range.
    pub fn judge(&self, seq: u32, temperature_mdc: i32) -> bool {
        let expected = SOFT_RANGE.contains(&temperature_mdc);
        let started = Instant::now();
        let verdict = match self.ask(temperature_mdc) {
            Ok(verdict) => verdict,
            Err(e) => {
                error!("HIL T5 FAIL TA call for seq={} failed: {}", seq, e);
                return expected;
            }
        };
        let took = started.elapsed();
        let n = JUDGED.fetch_add(1, Ordering::AcqRel) + 1;
        LATENCY_NS.fetch_add(took.as_nanos() as u64, Ordering::AcqRel);
        if verdict != expected {
            DISAGREED.fetch_add(1, Ordering::AcqRel);
            error!(
                "HIL T5 FAIL seq={} temp_mdc={}: TA says {}, the range says {}",
                seq, temperature_mdc, verdict, expected
            );
        }
        if n == LIVE_READINGS && DISAGREED.load(Ordering::Acquire) == 0 {
            let mean_us = LATENCY_NS.load(Ordering::Acquire) / u64::from(n) / 1_000;
            info!(
                "HIL T5 PASS the TA judged {} live readings, all agreeing (mean {} us per call)",
                n, mean_us
            );
        }
        verdict
    }
}

/// T3: a context and a session on the melt-pot TA.
fn open() -> Option<Session> {
    let started = Instant::now();
    let uuid = match Uuid::parse_str(UUID) {
        Ok(uuid) => uuid,
        Err(e) => {
            error!("HIL T3 FAIL bad TA UUID {}: {}", UUID, e);
            return None;
        }
    };
    let mut context = match Context::new() {
        Ok(context) => context,
        Err(e) => {
            error!("HIL T3 FAIL TEEC_InitializeContext: {}", e);
            return None;
        }
    };
    match context.open_session(uuid) {
        Ok(session) => {
            info!(
                "HIL T3 PASS session open on {} in {} ms",
                UUID,
                started.elapsed().as_millis()
            );
            Some(session)
        }
        Err(e) => {
            error!(
                "HIL T3 FAIL TEEC_OpenSession on {}: {} (a signature the OS rejects \
                 reports as a security error)",
                UUID, e
            );
            None
        }
    }
}

/// T4: the verdict at, inside and past both limits.
fn known_answers(session: &mut Session) -> bool {
    let mut wrong = Vec::new();
    for (temperature_mdc, expected) in KNOWN_ANSWERS {
        match melt_pot_imx95_ta::call_check_temperature(session, temperature_mdc) {
            Ok(verdict) if verdict == expected => {}
            Ok(verdict) => wrong.push(format!("{temperature_mdc} -> {verdict}")),
            Err(e) => wrong.push(format!("{temperature_mdc} -> error {e}")),
        }
    }
    if wrong.is_empty() {
        info!(
            "HIL T4 PASS {} known answers ({}..={} mC in range, one past each limit out)",
            KNOWN_ANSWERS.len(),
            TEMP_LIMIT_LO,
            TEMP_LIMIT_HI
        );
        true
    } else {
        error!("HIL T4 FAIL wrong verdicts: {}", wrong.join(", "));
        false
    }
}

/// Whether a `tee-supplicant` process exists (it serves the TA loader).
fn supplicant_running() -> bool {
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return false;
    };
    entries.flatten().any(|entry| {
        std::fs::read_to_string(entry.path().join("comm"))
            .is_ok_and(|comm| comm.trim() == "tee-supplicant")
    })
}
