// SPDX-License-Identifier: Apache-2.0

#[cfg(feature = "hmi")]
use std::sync::{Arc, Mutex};

consortium_runtime_app::include_generated!();

#[cfg(feature = "hmi")]
const SOFT_RANGE: std::ops::RangeInclusive<i32> = -20_000..=85_000;

/// Status shared between the IPC receive task and the HMI bridge.
#[cfg(feature = "hmi")]
#[derive(serde::Serialize, serde::Deserialize, Clone)]
struct Status {
    temperature_mdc: i32,
    seq: u32,
    within_limits: bool,
}

#[consortium_runtime_app::main]
async fn main() -> Result<(), ConsortiumError> {
    // `init` installs the tracing subscriber, so the HIL narration starts after it.
    let (p, c) = init(Config::default())?;
    hil::started();
    if let Some(windows) = hil::Windows::open(&p.uio) {
        hil::ring_check(&windows);
        hil::spawn_monitor(windows);
    }

    // Shared with the HMI bridge (`hmi.rs`); the receive loop publishes each
    // reading into it.
    #[cfg(feature = "hmi")]
    let state: Arc<Mutex<Option<Status>>> = Arc::new(Mutex::new(None));

    #[cfg(feature = "hmi")]
    let rx_state = Arc::clone(&state);
    let link = async move {
        hil::connect_requested();
        let mut sensor = ::consortium_ipc_memory::Transceiver::connect(c.SENSOR)
            .await
            .inspect_err(|e| hil::connect_failed(e))?;
        hil::connected();
        consortium_runtime_app::log::info!("HIL application started; IPC bring-up complete");
        // With a TA the secure world judges every
        // reading; opening the session blocks, so it runs off the runtime.
        #[cfg(feature = "tee")]
        let tee = tokio::task::spawn_blocking(tee::Tee::start)
            .await
            .ok()
            .flatten();
        loop {
            match sensor.recv().await {
                Ok(reading) => {
                    hil::received(reading.seq, reading.temperature_mdc);
                    #[cfg(feature = "tee")]
                    if let Some(tee) = &tee {
                        tee.judge(reading.seq, reading.temperature_mdc);
                    }
                    #[cfg(feature = "hmi")]
                    {
                        *rx_state.lock().unwrap() = Some(Status {
                            temperature_mdc: reading.temperature_mdc,
                            seq: reading.seq,
                            within_limits: SOFT_RANGE.contains(&reading.temperature_mdc),
                        });
                    }
                }
                Err(e) => {
                    eprintln!("HIL: ipc recv error: {e}");
                    if matches!(
                        e,
                        consortium_core::ipc::ChannelError::Transport(
                            consortium_ipc_memory::Error::PeerRestarted
                        )
                    ) {
                        std::process::exit(1);
                    }
                    break;
                }
            }
        }
        Ok::<(), ConsortiumError>(())
    };

    // `p` owns the UIO mappings the link uses; it lives until `main` returns.
    let _p = p;

    // Without an HMI the link runs on this task, so `main` (and the runtime)
    // stays up for as long as the link does.
    #[cfg(not(feature = "hmi"))]
    {
        link.await
    }

    // With the PocketJS HMI the link moves to a
    // spawned task and this thread runs the window's event loop.
    #[cfg(feature = "hmi")]
    {
        let link = tokio::spawn(link);
        if !hmi::run_blocking(state) {
            std::process::exit(1);
        }
        link.abort();
        Ok(())
    }
}
