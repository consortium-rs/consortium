/**
 * Copyright 2026-2027 Ethan Wu
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 *
 * SPDX-License-Identifier: Apache-2.0
 */

// A minimal mounted PocketJS app for the Consortium Pocket HMI backend.
//
// `mount()` installs the frame contract that `consortium-hmi-pocket` drives.
// A manifest selects this file with `[hmi] app = "status-main"`.
import { mount } from '@pocketjs/framework/solid'
import { Text, View } from '@pocketjs/framework/solid/components'

function Status() {
  return (
    <View class="h-full w-full flex-col items-center justify-center gap-2 bg-slate-900">
      <Text class="text-2xl font-bold text-white">Consortium</Text>
      <Text class="text-sm text-slate-400">Pocket HMI running</Text>
    </View>
  )
}

mount(() => <Status />)
