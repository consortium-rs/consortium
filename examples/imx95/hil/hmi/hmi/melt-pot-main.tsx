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

import { animate, jump } from '@pocketjs/framework/animation'
import { runEffect } from '@pocketjs/framework/effects'
import { mount, type NodeMirror } from '@pocketjs/framework/solid'
import { Text, View } from '@pocketjs/framework/solid/components'
import { onFrame, onMount } from '@pocketjs/framework/solid/lifecycle'
// melt-pot HMI for i.MX 95: shows the CM7's latest sensor reading.
//
// The application registers two bridge commands (`app/src/hmi.rs`):
// - `status` takes `{ frame }` and returns `{ reading, fps, age_ms, uptime_ms }`:
//   the latest reading the CA55 received from the CM7 (`null` before the
//   first), the UI's frame rate measured against wall time, how long ago the
//   reading changed, and the application's uptime;
// - `hil` takes `{ stage, ... }` and prints the matching `HIL H<n>` line, so
//   the board run can grade what the UI itself observed.
//
// PocketJS delivers effect results at frame boundaries, so the UI polls
// `status` from `onFrame` with at most one request in flight. Its own clock is
// virtual (always 60 Hz), which is why the frame rate comes from the app.
//
// Motion runs in PocketJS's retained core (`animate`/`jump` on the nodes Solid
// `ref` callbacks hand over; `createNodeRef` slots need the compiled model
// transform, which a Solid app does not use), not
// as per-frame JavaScript layout: a dot-ring spinner while loading, a spring
// entrance for the reading card, and on every new reading a colour flash, a
// bar that fills until the next one, and a pulse on the link dot. The board
// rasterizes on the CPU, so each tween stays on a small region.
import { createSignal, Match, Switch, type Accessor } from 'solid-js'

interface Reading {
  temperature_mdc: number
  seq: number
  within_limits: boolean
}

interface StatusReply {
  reading: Reading | null
  fps: number | null
  age_ms: number | null
  uptime_ms: number
}

/** Frames between `status` polls (the shell runs at 60 Hz). */
const POLL_FRAMES = 6
/** Frames after which the UI reports its sustained frame count. */
const FRAMES_REPORT = 600
/** Frames per step of the spinner: 8 steps, about 0.7 s per turn. */
const SPIN_FRAMES = 5
/** Spinner dots, their size and the ring's radius, in logical pixels. */
const SPIN_DOTS = 8
const DOT_PX = 8
const RING_PX = 18
/** Frames the "Starting HMI" splash stays up, so its spinner is seen even
 *  when the link comes up at once. The HIL reports do not wait for it. */
const SPLASH_FRAMES = 90
/** Width the reading bar fills to between two readings. */
const BAR_PX = 160
/** The CM7 sends about one reading a second; the bar fills over that. */
const READING_MS = 1000
/** A reading older than this marks the link stale (the CM7 sends ~1/s). */
const STALE_MS = 3000

function hil(stage: string, detail: Record<string, unknown> = {}) {
  runEffect('hil', { stage, ...detail }, () => {})
}

/** Formats milli-degrees Celsius as `23.456 C` (QuickJS has no Intl). */
function celsius(mdc: number): string {
  const sign = mdc < 0 ? '-' : ''
  const abs = Math.abs(mdc)
  const frac = String(abs % 1000).padStart(3, '0')
  return `${sign}${Math.trunc(abs / 1000)}.${frac} C`
}

/** Formats milliseconds as `m:ss`. */
function clock(ms: number): string {
  const total = Math.trunc(ms / 1000)
  return `${Math.trunc(total / 60)}:${String(total % 60).padStart(2, '0')}`
}

/** A ring of dots whose brightness chases around it while something loads. */
function Spinner() {
  const dots: (NodeMirror | undefined)[] = Array.from({ length: SPIN_DOTS })
  const center = RING_PX
  let head = 0
  let frames = 0

  onFrame(() => {
    frames += 1
    if (frames % SPIN_FRAMES !== 0) return
    head = (head + 1) % SPIN_DOTS
    const lead = dots[head]
    if (lead) jump(lead, 'opacity', 1)
    for (let i = 1; i < SPIN_DOTS; i++) {
      // Each dot trails the head and fades as it falls behind.
      const dot = dots[(head - i + SPIN_DOTS) % SPIN_DOTS]
      if (dot) animate(dot, 'opacity', Math.max(0.12, 1 - i * 0.14), { dur: 160, easing: 'linear' })
    }
  })

  return (
    <View class="relative h-[44] w-[44]">
      {Array.from({ length: SPIN_DOTS }, (_, i) => {
        const angle = (i / SPIN_DOTS) * Math.PI * 2
        return (
          <View
            ref={(node: NodeMirror) => (dots[i] = node)}
            class="absolute top-0 left-0 h-[8] w-[8] rounded-full bg-sky-400"
            style={{
              translateX: Math.round(center + Math.sin(angle) * RING_PX - DOT_PX / 2 + 4),
              translateY: Math.round(center - Math.cos(angle) * RING_PX - DOT_PX / 2 + 4),
              opacity: 0.12,
            }}
          />
        )
      })}
    </View>
  )
}

/** The latest reading: springs in once, then flashes and refills per reading. */
function ReadingCard(props: { reading: Accessor<Reading> }) {
  let card: NodeMirror | undefined
  let temp: NodeMirror | undefined
  let bar: NodeMirror | undefined
  let lastSeq = -1

  onMount(() => {
    if (!card) return
    // Spring easings take their duration from the physics.
    animate(card, 'translateY', 0, { easing: 'spring-bouncy' })
    animate(card, 'opacity', 1, { dur: 300, easing: 'out' })
  })

  onFrame(() => {
    const seq = props.reading().seq
    if (seq === lastSeq || !temp || !bar) return
    lastSeq = seq
    jump(temp, 'textColor', '#38bdf8')
    animate(temp, 'textColor', '#ffffff', { dur: 600, easing: 'out' })
    jump(bar, 'width', 0)
    animate(bar, 'width', BAR_PX, { dur: READING_MS, easing: 'linear' })
  })

  return (
    <View
      ref={(node: NodeMirror) => (card = node)}
      class="flex-col items-center gap-2"
      style={{ translateY: 32, opacity: 0 }}
    >
      <Text ref={(node: NodeMirror) => (temp = node)} class="text-4xl font-bold text-white">
        {celsius(props.reading().temperature_mdc)}
      </Text>
      <Text
        class={props.reading().within_limits ? 'text-sm text-emerald-400' : 'text-sm text-red-400'}
      >
        {props.reading().within_limits ? 'Within limits' : 'OUT OF LIMITS'}
      </Text>
      <View class="h-1 w-[160] rounded-full bg-slate-800">
        <View ref={(node: NodeMirror) => (bar = node)} class="h-1 w-0 rounded-full bg-sky-400" />
      </View>
      <Text class="text-sm text-slate-400">{`CM7 reading #${props.reading().seq}`}</Text>
    </View>
  )
}

/** The link indicator: pulses each time a new reading lands. */
function LinkDot(props: { seq: Accessor<number>; color: Accessor<string> }) {
  let dot: NodeMirror | undefined
  let lastSeq = -1

  onFrame(() => {
    const seq = props.seq()
    if (seq < 0 || seq === lastSeq || !dot) return
    lastSeq = seq
    jump(dot, 'scale', 1.8)
    animate(dot, 'scale', 1, { dur: 450, easing: 'out' })
  })

  return <View ref={(node: NodeMirror) => (dot = node)} class={props.color()} />
}

function MeltPot() {
  const [reply, setReply] = createSignal<StatusReply | null>(null)
  const [polls, setPolls] = createSignal(0)
  const [splash, setSplash] = createSignal(true)
  let frames = 0
  let inFlight = false
  let shownSeq = -1
  let reportedReading = false

  onMount(() => hil('mounted'))

  onFrame(() => {
    frames += 1
    if (frames === SPLASH_FRAMES) setSplash(false)
    if (frames === FRAMES_REPORT) hil('frames', { frames, polls: polls(), seq: shownSeq })
    if (inFlight || frames % POLL_FRAMES !== 0) return
    inFlight = true
    runEffect<StatusReply | { error: string }>('status', { frame: frames }, (result) => {
      inFlight = false
      setPolls(polls() + 1)
      if (result === null || 'error' in result) return
      setReply(result)
      const reading = result.reading
      if (reading === null) return
      shownSeq = reading.seq
      if (!reportedReading) {
        reportedReading = true
        hil('reading', { seq: reading.seq, temperature_mdc: reading.temperature_mdc })
      }
    })
  })

  const reading = () => reply()?.reading ?? null
  const stale = () => (reply()?.age_ms ?? 0) > STALE_MS
  const fps = () => {
    const value = reply()?.fps
    return value == null ? '-- fps' : `${value.toFixed(1)} fps`
  }
  const link = () => (reading() === null ? 'link: waiting' : stale() ? 'link: stale' : 'link: live')
  const linkClass = () =>
    reading() === null
      ? 'text-sm text-slate-400'
      : stale()
        ? 'text-sm text-amber-400'
        : 'text-sm text-emerald-400'
  const dotClass = () =>
    reading() === null
      ? 'w-[8] h-[8] rounded-full bg-slate-600'
      : stale()
        ? 'w-[8] h-[8] rounded-full bg-amber-400'
        : 'w-[8] h-[8] rounded-full bg-emerald-400'

  return (
    <View class="h-full w-full flex-col bg-slate-900">
      <View class="w-full flex-row justify-between bg-slate-800 px-3 py-2">
        <Text class="text-sm font-bold text-white">melt-pot i.MX 95</Text>
        <Text class="text-sm text-slate-400">{fps()}</Text>
      </View>

      <View class="w-full flex-1 flex-col items-center justify-center gap-2">
        <Switch>
          <Match when={splash() || reply() === null}>
            <Spinner />
            <Text class="text-2xl font-bold text-white">Starting HMI</Text>
            <Text class="text-sm text-slate-400">Connecting to the application bridge</Text>
          </Match>
          <Match when={reading() === null}>
            <Spinner />
            <Text class="text-2xl font-bold text-white">Waiting for the CM7</Text>
            <Text class="text-sm text-slate-400">IPC link coming up over MU7</Text>
          </Match>
          <Match when={reading()}>{(r: Accessor<Reading>) => <ReadingCard reading={r} />}</Match>
        </Switch>
      </View>

      <View class="w-full flex-row justify-between bg-slate-800 px-3 py-2">
        <View class="flex-row items-center gap-2">
          <LinkDot seq={() => reading()?.seq ?? -1} color={dotClass} />
          <Text class={linkClass()}>{link()}</Text>
        </View>
        <Text class="text-sm text-slate-400">{`polls ${polls()}`}</Text>
        <Text class="text-sm text-slate-400">{`up ${clock(reply()?.uptime_ms ?? 0)}`}</Text>
      </View>
    </View>
  )
}

mount(() => <MeltPot />)
