// SPDX-License-Identifier: Apache-2.0

consortium_runtime_app::include_generated!();

#[consortium_runtime_app::main]
async fn main() -> Result<(), ConsortiumError> {
    let _resources = init(Config::default())?;
    std::future::pending().await
}
