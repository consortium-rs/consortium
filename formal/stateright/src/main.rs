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

// Compile the same allocation-free decisions without linking a checker into IPC.
#[path = "../../../crates/consortium-ipc-memory/src/handshake.rs"]
mod handshake;
use handshake::{Probe, Store, echo, next_nonce, publication};
use stateright::{Checker, Model, Property};

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
struct Window {
    magic: bool,
    p: u32,
    s: u32,
    ack: u32,
    confirm: u32,
}

impl Window {
    fn store(&mut self, action: Store) {
        match action {
            Store::Primary(n) => self.p = n,
            Store::Secondary(n) => self.s = n,
            Store::Confirm(n) => self.confirm = n,
            Store::ClearAck => self.ack = 0,
            Store::Ack(n) => self.ack = n,
            // Fixed compatible layouts and fingerprints (Memory.tla).
            Store::SchemaLow(_) | Store::SchemaHigh(_) => {}
        }
    }

    fn observe(self, probe: Probe) -> u32 {
        match probe {
            Probe::Magic | Probe::ValidateMagic | Probe::CheckMagic => self.magic.into(),
            Probe::Primary | Probe::ValidatePrimary | Probe::CheckPrimary => self.p,
            Probe::Ack | Probe::CheckAck => self.ack,
            Probe::Peer | Probe::CheckSecondary => self.s,
            Probe::Confirm => self.confirm,
            _ => unreachable!(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
enum Phase {
    #[default]
    Boot,
    Invalidate,
    Publish(usize),
    Magic,
    Notify,
    Read(Probe),
    Wait(Probe),
    Drain,
    Echo(usize),
    Confirm,
    Finish,
    Up,
}

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
struct Endpoint {
    phase: Phase,
    p: u32,
    s: u32,
}

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
struct State {
    window: Window,
    primary: Endpoint,
    secondary: Endpoint,
    lines: [bool; 2],
    resets: u8,
}

impl State {
    fn step(&mut self, primary: bool) {
        use Phase::*;
        let me = if primary {
            &mut self.primary
        } else {
            &mut self.secondary
        };
        let w = &mut self.window;
        let rx = usize::from(!primary);
        let tx = 1 - rx;
        me.phase = match me.phase {
            Boot if primary => {
                me.p = next_nonce(w.p);
                Invalidate
            }
            Boot => {
                me.s = next_nonce(w.s);
                Read(Probe::Magic)
            }
            Invalidate => {
                w.magic = false;
                Publish(0)
            }
            Publish(i) => {
                let stores = publication(me.p);
                w.store(stores[i]);
                if i + 1 == stores.len() {
                    Magic
                } else {
                    Publish(i + 1)
                }
            }
            Magic => {
                w.magic = true;
                Notify
            }
            Notify => {
                self.lines[tx] = true;
                Read(if primary {
                    Probe::Ack
                } else {
                    Probe::CheckPrimary
                })
            }
            Read(probe) => {
                let word = w.observe(probe);
                if probe == Probe::Primary {
                    me.p = word;
                }
                if probe == Probe::Peer {
                    me.s = word;
                }
                match probe.advance(word, me.p, me.s) {
                    Probe::Retry => Read(Probe::Magic),
                    Probe::Park => Wait(match probe {
                        Probe::Peer => Probe::Ack,
                        Probe::Confirm => Probe::CheckPrimary,
                        _ => probe,
                    }),
                    Probe::Ready if probe == Probe::Confirm => Finish,
                    Probe::Ready if me.p == 0 => Read(Probe::Magic),
                    Probe::Ready => Drain,
                    next => Read(next),
                }
            }
            // A pending line is consumed independently of the next read.
            // With no signal allow the registration recheck or a spurious poll.
            Wait(probe) if self.lines[rx] => {
                self.lines[rx] = false;
                Wait(probe)
            }
            Wait(probe) => Read(probe),
            Drain => {
                self.lines[rx] = false;
                if primary { Confirm } else { Echo(0) }
            }
            Echo(i) => {
                let stores = echo(me.p, me.s, 0);
                w.store(stores[i]);
                if i + 1 == stores.len() {
                    Notify
                } else {
                    Echo(i + 1)
                }
            }
            Confirm => {
                w.store(Store::Confirm(me.s));
                Finish
            }
            Finish => {
                if primary {
                    self.lines[tx] = true;
                } else {
                    self.lines[rx] = false;
                }
                Up
            }
            Up if !w.magic || w.p != me.p || w.s != me.s => {
                *me = Endpoint::default();
                Boot
            }
            Up => Up,
        };
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Action {
    Primary,
    Secondary,
    RestartPrimary,
    ClearAndRestartPrimary,
    RestartSecondary,
}
struct Handshake;
impl Model for Handshake {
    type State = State;
    type Action = Action;

    fn init_states(&self) -> Vec<State> {
        vec![State::default()]
    }

    fn actions(&self, state: &State, out: &mut Vec<Action>) {
        use Action::*;
        out.extend([Primary, Secondary]);
        if state.resets < 2 {
            out.extend([RestartPrimary, ClearAndRestartPrimary, RestartSecondary]);
        }
    }

    fn next_state(&self, old: &State, action: Action) -> Option<State> {
        use Action::*;
        let mut state = *old;
        match action {
            Primary => state.step(true),
            Secondary => state.step(false),
            RestartPrimary | ClearAndRestartPrimary => {
                state.resets += 1;
                state.primary = Endpoint::default();
                if matches!(action, ClearAndRestartPrimary) {
                    state.window = Window::default();
                }
            }
            RestartSecondary => {
                state.resets += 1;
                state.secondary = Endpoint::default();
            }
        }
        (state != *old).then_some(state)
    }

    fn properties(&self) -> Vec<Property<Self>> {
        vec![
            Property::<Self>::always("Echo", |_, x| {
                x.primary.phase != Phase::Read(Probe::Peer) || x.window.ack == x.primary.p
            }),
            Property::<Self>::always("Agreement", |_, x| {
                let (a, b, w) = (x.primary, x.secondary, x.window);
                a.phase != Phase::Up
                    || b.phase != Phase::Up
                    || (a.p == b.p && a.s == b.s && a.p == w.p && b.s == w.s)
            }),
            Property::<Self>::sometimes("Erased echo with repeated nonce", |_, x| {
                x.secondary.phase == Phase::Read(Probe::CheckSecondary)
                    && x.window.magic
                    && x.window.p == x.secondary.p
                    && x.window.s == 0
                    && x.secondary.s != 0
            }),
            Property::<Self>::sometimes("Connected after two restarts", |_, x| {
                x.resets == 2 && x.primary.phase == Phase::Up && x.secondary.phase == Phase::Up
            }),
        ]
    }
}

fn main() {
    let checker = Handshake.checker().spawn_bfs().join();
    println!("{} distinct states", checker.unique_state_count());
    if let Some(path) = checker.discovery("Echo") {
        eprintln!("Stale echo: {:?}", path.last_state());
        panic!("Echo violated: {:?}", path.into_actions());
    }
    checker.assert_properties();
}
