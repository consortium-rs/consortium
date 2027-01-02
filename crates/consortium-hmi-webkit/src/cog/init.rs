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

use cogcore_sys as sys;

use crate::cog::raw;

/// Initializes Cog with an optional platform name and module path.
pub fn init(platform_name: Option<&str>, module_path: Option<&str>) -> crate::cog::Result<()> {
    let platform_name = raw::optional_cstring(platform_name)?;
    let module_path = raw::optional_cstring(module_path)?;

    // SAFETY: Both pointers are either null or valid NUL-terminated strings
    // that outlive the call.
    unsafe {
        sys::cog_init(
            raw::optional_ptr(platform_name.as_ref()),
            raw::optional_ptr(module_path.as_ref()),
        )
    };

    Ok(())
}
