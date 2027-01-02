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

#![no_std]
#![no_main]

consortium_runtime_mcu::include_generated!();

#[consortium_runtime_mcu::main]
async fn main(_spawner: embassy_executor::Spawner) -> Result<(), ConsortiumError> {
    let (_resources, channels) = init(Config::default());
    let mut counter = consortium_ipc_memory::Transceiver::connect(channels.COUNTER).await?;
    loop {
        let request = match counter.recv().await {
            Ok(request) => request,
            Err(consortium_core::ipc::ChannelError::Codec(_)) => continue,
            Err(consortium_core::ipc::ChannelError::Transport(_)) => {
                consortium_core::log::panic!("counter receive failed")
            }
        };
        if let Some(reply) = request.reply() {
            if counter.send(&reply).await.is_err() {
                consortium_core::log::panic!("counter send failed");
            }
        }
    }
}
