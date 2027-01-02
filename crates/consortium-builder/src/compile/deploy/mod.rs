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

//! Deployment artifacts the pipeline stages for a downstream packaging recipe.
//!
//! These are pure text templates, not [`Compiler`](super::Compiler)s: there is
//! nothing to build, only to render and write. The pipeline never installs them
//! onto a live target; it stages them under `dist/` for a bitbake recipe.

pub mod systemd;
