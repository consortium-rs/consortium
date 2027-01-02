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

//! Embed a complete view without allowing user data to terminate its script.
pub fn render(view: &serde_json::Value) -> String {
    let data = view.to_string().replace('<', "\\u003c");
    let shell = include_str!("../../assets/page.html").trim_end();
    let shell = shell.strip_suffix("</html>").unwrap_or(shell);
    format!(
        "{shell}<script id=data type=application/json>{data}</script><script type=module>{}</script></html>",
        include_str!("../../assets/clock-tree.js")
    )
}
