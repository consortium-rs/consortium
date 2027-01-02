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

// The `#[tee_command]` compile-fail cases exercise the macro's generated code, which is
// split into a TA-side path (`feature = "ta"`) and a CA-side path (`feature = "ca"`). The
// TA path is host-agnostic: it only references `::optee_utee`, which the UI fixtures mock
// locally. The CA path pulls in the Linux-only `optee-teec`/`TeeResult` surface and must
// never be exercised by host trybuild. We therefore gate this test on `ta` so it runs in
// exactly the configuration where the expected `.stderr` snapshots are reproducible on any
// platform. Without a feature, the macro emits neither path and the fixtures would compile
// cleanly, defeating the compile-fail assertions.
#[cfg(feature = "ta")]
#[test]
fn tee_command_trybuild() {
    let t = trybuild::TestCases::new();
    t.compile_fail("tests/ui/tee_command/fail/*.rs");
}
