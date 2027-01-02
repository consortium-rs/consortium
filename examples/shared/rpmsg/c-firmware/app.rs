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

use rpmsg_common::Packet;
use std::time::Duration;

consortium_runtime_app::include_generated!();

#[tokio::main(flavor = "current_thread")]
async fn main() {
    tokio::time::timeout(Duration::from_secs(15), async {
        let (_resources, channels) = init(Config {
            tracing: false,
            ..Config::default()
        })
        .expect("platform init");
        let mut counter = consortium_ipc_memory::Transceiver::connect(channels.COUNTER)
            .await
            .expect("discover rpmsg-raw");
        for (seq, value) in [(0, 0), (0x1234, 0x1234ffff), (0xffff, u32::MAX)] {
            let request = Packet::request(seq, value);
            counter.send(&request).await.expect("request");
            let reply = counter.recv().await.expect("reply");
            assert_eq!(Some(reply), request.reply(), "sequence {seq}");
            println!(
                "sequence={seq} value={value} result={}",
                value.wrapping_add(1)
            );
        }
    })
    .await
    .expect("RPMsg exchange timed out");
}
