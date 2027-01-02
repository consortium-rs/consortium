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

/// An owned user script injected into WebKit pages.
pub struct UserScript {
    ptr: *mut sys::WebKitUserScript,
}

impl UserScript {
    /// Creates a script injected at document start into all frames.
    pub fn new_at_document_start(source: &str) -> crate::cog::Result<Self> {
        let source = raw::cstring(source)?;
        // SAFETY: source is a valid NUL-terminated string; null allow/block lists
        // apply the script to all origins; returns a transfer-full script reference.
        let ptr = unsafe {
            sys::webkit_user_script_new(
                source.as_ptr(),
                sys::WebKitUserContentInjectedFrames_WEBKIT_USER_CONTENT_INJECT_ALL_FRAMES,
                sys::WebKitUserScriptInjectionTime_WEBKIT_USER_SCRIPT_INJECT_AT_DOCUMENT_START,
                std::ptr::null(),
                std::ptr::null(),
            )
        };
        if ptr.is_null() {
            return Err(crate::cog::Error::Null("webkit_user_script_new"));
        }
        Ok(Self { ptr })
    }

    pub(crate) fn as_ptr(&self) -> *mut sys::WebKitUserScript {
        self.ptr
    }
}

impl Drop for UserScript {
    fn drop(&mut self) {
        // SAFETY: self.ptr is a transfer-full WebKitUserScript reference acquired
        // in new_at_document_start and released exactly once here.
        unsafe { sys::webkit_user_script_unref(self.ptr) };
    }
}
