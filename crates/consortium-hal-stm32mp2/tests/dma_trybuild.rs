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

//! Typed DMA requests: a peripheral with no request for the operation is a
//! compile error, not a runtime error.

#[cfg(feature = "stm32mp25x")]
#[test]
fn typed_dma_requests_trybuild() {
    let t = trybuild::TestCases::new();
    t.pass("tests/ui/dma/pass/*.rs");
    t.compile_fail("tests/ui/dma/fail/*.rs");
}
