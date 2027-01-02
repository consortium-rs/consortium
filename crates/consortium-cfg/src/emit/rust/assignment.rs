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

//! Lower validated controller assignments into the fields and statements of init.

use consortium_data::config::{
    BitOrder, GpioMode, Initial, PadConfig, Polarity, VisibleCore,
    pin::{Bias, Drive, Edge, Speed},
};
use proc_macro2::{Ident, TokenStream};
use quote::{format_ident, quote};
use syn::Path;

use crate::{ir::HwConfig, target::Family};

use super::peripheral::{PeripheralInstance, Peripherals, ident};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct DriverAssignment {
    pub module: Option<&'static str>,
    pub hw: HwConfig,
    pub clock_hz: Option<u32>,
    pub watchdog_ticks: Option<u16>,
    pub gpio_cs_pcs: Option<u8>,
    pub pins: Vec<(String, Pad)>,
    pub devices: Vec<Device>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Pad {
    pub name: String,
    pub config: PadConfig,
}

#[derive(Debug, Clone)]
pub(crate) struct GpioAssignment {
    pub owner: VisibleCore,
    pub name: String,
    pub pad: Pad,
    pub mode: GpioMode,
    pub active: Polarity,
    pub initial: Initial,
    /// The manifest edge and the line it arrives on, for an async input.
    pub interrupt: Option<(Edge, super::peripheral::PeripheralInterrupt)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Device {
    pub name: String,
    pub kind: DeviceKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DeviceKind {
    Spi {
        cs: Select,
        mode: u8,
        bit_order: BitOrder,
        frequency: u32,
        active: Polarity,
    },
    I2c(u16),
    I3c {
        static_address: Option<u8>,
        pid: Option<u64>,
        assigned_address: Option<u8>,
    },
    Uart {
        baud: u32,
        max_baud: Option<u32>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Select {
    Hardware(u8),
    Gpio(Pad),
}

pub(super) struct Codegen {
    pub consumed: TokenStream,
    pub definition: TokenStream,
    pub init: TokenStream,
    pub value: TokenStream,
    pub takes_singletons: bool,
}

/// Who answers the core's platform-management requests, and so what
/// `Peripherals::PLATFORM` holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Platform {
    /// The core writes the clock and pad registers itself through the chip
    /// HAL (STM32MP2, and the i.MX 93 all-secure opt-out). There is no
    /// `PLATFORM` field yet: a register-backed provider is not built.
    Mmio,
    /// No platform backend at all: nothing answers the core's claims or pads.
    /// No core is lowered this way yet, so emitting it is unimplemented.
    #[expect(dead_code, reason = "reserved for a core with no platform backend")]
    None,
    /// The i.MX 93 secure stage's CMSE services.
    Cmse,
    /// The System Manager over SCMI (i.MX 95/952), from the generated agent.
    Scmi,
}

#[derive(Default)]
struct Fields {
    definitions: Vec<TokenStream>,
    values: Vec<TokenStream>,
}

impl Fields {
    fn push(&mut self, name: Ident, ty: TokenStream, value: TokenStream) {
        self.definitions.push(quote! { pub #name: #ty });
        self.values.push(quote! { #name: #value });
    }
}

impl Peripherals {
    pub(super) fn assignment(
        &self,
        core: VisibleCore,
        platform: Platform,
        wired: &std::collections::BTreeSet<String>,
    ) -> Codegen {
        let hal: Path = syn::parse_str(&self.hal_crate).expect("valid HAL path");
        let mut fields = Fields::default();
        let mut consumed = TokenStream::new();
        let mut init = TokenStream::new();
        for instance in self.instances.iter().filter(|p| p.owner == core) {
            let singleton = ident(&instance.singleton);
            let assignment = &instance.assignment;
            let site = format!("peripheral.{}", instance.key);
            if !assignment.pins.is_empty() {
                let pins = assignment.pins.iter().map(|(signal, pad)| {
                    let signal = ident(&signal.to_ascii_uppercase());
                    let name = ident(&pad.name);
                    let config = pad_config(&hal, self.family, pad.config);
                    quote! { #signal: __p.#name => [#(#config),*] }
                });
                init.extend(quote! {
                    #hal::assign_pins!(&__p.#singleton, { #(#pins,)* })
                        .unwrap_or_else(|error| error.panic_for(#site));
                });
            }
            if wired.contains(&instance.singleton) {
                let hw = hardware(&hal, self.family, instance).expect("wired driver hardware");
                consumed.extend(quote! {
                    /// SAFETY: The assigned peripheral and routes are consumed only by this link.
                    #[allow(non_snake_case)]
                    let #singleton = unsafe { #hal::Assigned::new(__p.#singleton, #hw) };
                });
                continue;
            }
            if let Some(hw) = hardware(&hal, self.family, instance) {
                fields.push(
                    singleton.clone(),
                    quote! { #hal::Assigned<'static, #hal::peripherals::#singleton> },
                    quote! {{
                        /// SAFETY: This instance has its validated settings and declared pad routes.
                        let assigned = unsafe { #hal::Assigned::new(__p.#singleton, #hw) };
                        assigned
                    }},
                );
            } else {
                fields.push(
                    singleton.clone(),
                    quote! { #hal::Peri<'static, #hal::peripherals::#singleton> },
                    quote! { __p.#singleton },
                );
            }
            if assignment.module == Some("uart") {
                let has = |names: &[&str]| {
                    assignment
                        .pins
                        .iter()
                        .any(|(name, _)| names.contains(&name.as_str()))
                };
                let stm = self.family == Family::Stm32mp2;
                let rts = if stm { "rts" } else { "rts_b" };
                let cts = if stm { "cts" } else { "cts_b" };
                for (present, suffix, kind) in [
                    (has(&[rts]) && has(&[cts]), "RTS_CTS", ident("RtsCts")),
                    (
                        if stm { has(&["de"]) } else { has(&[rts]) },
                        "DE",
                        ident("De"),
                    ),
                ] {
                    if present {
                        fields.push(
                            format_ident!("{}_{}", singleton, suffix),
                            quote! { #hal::uart::#kind<#hal::peripherals::#singleton> },
                            quote! {{
                                // SAFETY: Generated init has applied and reserved the required routes.
                                unsafe { #hal::uart::#kind::new() }
                            }},
                        );
                    }
                }
            }
            for device in &assignment.devices {
                let (ty, value) = device_tokens(&hal, self.family, &site, device);
                let field = format_ident!("{}_{}", singleton, device.name.to_ascii_uppercase());
                fields.push(field, ty, value);
            }
        }
        for gpio in self.gpios.iter().filter(|gpio| gpio.owner == core) {
            let field = ident(&gpio.name.to_ascii_uppercase());
            let mode = gpio_mode(gpio.mode);
            let site = format!("gpio.{}", gpio.pad.name);
            let value = gpio_value(
                &hal,
                self.family,
                &gpio.pad,
                gpio.mode,
                gpio.active,
                gpio.initial,
                &site,
            );
            let prepare = match gpio.mode {
                GpioMode::Output => Some(quote! { #hal::gpio::prepare_output(&pin); }),
                GpioMode::Analog => Some(quote! { #hal::gpio::prepare_analog(&pin); }),
                GpioMode::Input | GpioMode::Flex => None,
            };
            let value = if let Some(prepare) = prepare {
                quote! {{ let pin = #value; #prepare pin }}
            } else {
                value
            };
            if let Some((edge, _)) = gpio.interrupt {
                let pad = ident(&gpio.pad.name);
                fields.push(
                    field,
                    quote! {
                        #hal::gpio::Assigned<
                            'static,
                            #hal::gpio::InterruptMode<#hal::peripherals::#pad>,
                        >
                    },
                    interrupt_value(&hal, self.family, &gpio.pad, gpio.active, edge, &site),
                );
                continue;
            }
            fields.push(
                field,
                quote! { #hal::gpio::Assigned<'static, #hal::gpio::#mode> },
                value,
            );
        }
        let takes_singletons = !fields.definitions.is_empty() || !consumed.is_empty();
        match platform {
            Platform::Mmio => {}
            Platform::None => unimplemented!("{core}: a core with no platform backend"),
            Platform::Cmse => fields.push(
                ident("PLATFORM"),
                quote! { ::consortium_pmi_cmse::Cmse },
                quote! { __platform },
            ),
            Platform::Scmi => fields.push(
                ident("PLATFORM"),
                quote! { PlatformProvider },
                quote! { __scmi.platform() },
            ),
        }
        let Fields {
            definitions,
            values,
        } = fields;
        Codegen {
            consumed,
            takes_singletons,
            definition: quote! {
                /// Hardware assigned to this endpoint.
                #[cfg(target_arch = "arm")]
                #[allow(non_snake_case)]
                pub struct Peripherals {
                    #(#definitions,)*
                }
            },
            init,
            value: quote! { Peripherals { #(#values,)* } },
        }
    }
}

fn hardware(hal: &Path, family: Family, instance: &PeripheralInstance) -> Option<TokenStream> {
    let assignment = &instance.assignment;
    let module = assignment.module?;
    let name = ident(module);
    let ty = quote! { #hal::#name::HwConfig };
    let stm = family == Family::Stm32mp2;
    let rate = assignment.clock_hz;
    let rate_tokens = || {
        // i.MX 93 reads CCM (the snapshot, or live); i.MX 95/952 the SCMI
        // snapshot generated `init()` installed before building these.
        if matches!(family, Family::Imx93 | Family::Imx95) {
            let instance = &instance.singleton;
            let live = quote! {
                #hal::clock::frequency(#instance)
                    .and_then(|rate| u32::try_from(rate.whole_hz()).ok())
            };
            if let Some(hz) = rate {
                quote! { #live.unwrap_or(#hz) }
            } else {
                quote! { #live.expect(concat!("cannot read the functional clock for ", #instance)) }
            }
        } else {
            let hz = rate.expect("validated functional clock rate");
            quote! { #hz }
        }
    };
    let hw = &assignment.hw;
    Some(match (module, stm) {
        ("i2c", _) => {
            let frequency = hw.frequency.unwrap_or(100_000);
            let clock = (!stm).then(|| {
                let hz = rate_tokens();
                quote! { clock_hz: #hz, }
            });
            quote! { #ty { #clock frequency: #frequency } }
        }
        ("i3c", _) => {
            let push_pull_hz = hw.frequency.unwrap_or(4_000_000);
            let i2c_hz = hw.i2c_frequency.unwrap_or(400_000);
            let clock = (!stm).then(|| {
                let hz = rate_tokens();
                quote! { clock_hz: #hz, }
            });
            quote! { #ty { #clock push_pull_hz: #push_pull_hz, i2c_hz: #i2c_hz } }
        }
        ("uart", _) => {
            let device = option_tokens(assignment.devices.iter().find_map(
                |device| match device.kind {
                    DeviceKind::Uart { baud, max_baud } => Some(uart_device(hal, baud, max_baud)),
                    _ => None,
                },
            ));
            let clock_or_swap = if stm {
                let swap = hw.swap_rx_tx.unwrap_or_default();
                quote! { swap_rx_tx: #swap }
            } else {
                let hz = rate_tokens();
                quote! { clock_hz: #hz }
            };
            quote! { #ty { #clock_or_swap, device: #device } }
        }
        ("spi", false) => {
            let clock_hz = rate_tokens();
            let gpio_pcs = option_tokens(assignment.gpio_cs_pcs);
            let active_high_pcs = assignment
                .devices
                .iter()
                .fold(0u8, |mask, device| match device.kind {
                    DeviceKind::Spi {
                        cs: Select::Hardware(index),
                        active: Polarity::High,
                        ..
                    } => mask | (1 << index),
                    _ => mask,
                });
            quote! { #ty { clock_hz: #clock_hz, gpio_pcs: #gpio_pcs, active_high_pcs: #active_high_pcs } }
        }
        ("timer" | "can", false) => {
            let clock_hz = rate_tokens();
            quote! { #ty { clock_hz: #clock_hz } }
        }
        ("can", true) => {
            let index: usize = instance
                .singleton
                .trim_start_matches("FDCAN")
                .parse()
                .expect("FDCAN singleton index");
            // The 10 KiB message RAM is shared by up to three instances.
            // Reserve a word-aligned third of it for each instance in hardware order.
            let offset = (index - 1) * ((10 * 1024 / 3) & !3);
            quote! { #ty { msg_ram_base: 0x4031_0000usize as *mut (), msg_ram_offset: #offset } }
        }
        ("adc", false) => quote! { #ty { full_speed_clock: false } },
        ("watchdog", _) => {
            let ticks = assignment.watchdog_ticks.expect("validated watchdog ticks");
            let field = ident(if stm { "reload" } else { "timeout_ticks" });
            quote! { #ty { #field: #ticks } }
        }
        _ => ty,
    })
}

fn device_tokens(
    hal: &Path,
    family: Family,
    site: &str,
    device: &Device,
) -> (TokenStream, TokenStream) {
    match &device.kind {
        DeviceKind::Spi {
            cs,
            mode,
            bit_order,
            frequency,
            active,
        } => {
            let mode = format_ident!("MODE_{}", mode);
            let lsb_first = *bit_order == BitOrder::Lsb;
            let polarity = polarity(hal, *active);
            let hw = quote! {
                #hal::spi::DeviceHwConfig {
                    mode: #hal::hal::bus::spi::#mode, lsb_first: #lsb_first,
                    frequency: #frequency, polarity: #polarity,
                }
            };
            let value = match cs {
                Select::Hardware(index) => quote! {{
                    /// SAFETY: The manifest reserves this hardware chip select for the device.
                    let device = unsafe { #hal::spi::Device::new_hardware(#index, #hw) };
                    device
                }},
                Select::Gpio(pad) => {
                    let site = format!("{site}.device.{}.cs.pin", device.name);
                    let pin = gpio_value(
                        hal,
                        family,
                        pad,
                        GpioMode::Output,
                        *active,
                        Initial::Inactive,
                        &site,
                    );
                    quote! {{
                        let pin = #pin;
                        /// SAFETY: The manifest reserves this GPIO chip select for the device.
                        let device = unsafe { #hal::spi::Device::new_gpio(pin, #hw) };
                        device
                    }}
                }
            };
            (quote! { #hal::spi::Device<'static> }, value)
        }
        DeviceKind::I2c(address) => {
            let (width, value) = if *address < 128 {
                let address = *address as u8;
                (quote! { u8 }, quote! { #address })
            } else {
                (quote! { u16 }, quote! { #address })
            };
            (
                quote! { #hal::i2c::Device<#width> },
                quote! {{
                    /// SAFETY: The address and width come from the validated device assignment.
                    let device = unsafe {
                        #hal::i2c::Device::new(#hal::i2c::DeviceHwConfig { address: #value })
                    };
                    device
                }},
            )
        }
        DeviceKind::I3c {
            static_address,
            pid,
            assigned_address,
        } => {
            let static_address = option_tokens(*static_address);
            let pid = option_tokens(*pid);
            let assigned_address = option_tokens(*assigned_address);
            (
                quote! { #hal::i3c::Device },
                quote! {
                    #hal::i3c::Device::from_manifest(#hal::i3c::DeviceHwConfig { static_address: #static_address, pid: #pid, assigned_address: #assigned_address })
                },
            )
        }
        DeviceKind::Uart { baud, max_baud } => (
            quote! { #hal::uart::DeviceHwConfig },
            uart_device(hal, *baud, *max_baud),
        ),
    }
}

fn uart_device(hal: &Path, baud: u32, max_baud: Option<u32>) -> TokenStream {
    let max_baud = option_tokens(max_baud);
    quote! { #hal::uart::DeviceHwConfig { baud: #baud, max_baud: #max_baud } }
}

fn option_tokens(value: Option<impl quote::ToTokens>) -> TokenStream {
    value.map_or_else(
        || quote! { ::core::option::Option::None },
        |value| quote! { ::core::option::Option::Some(#value) },
    )
}

fn polarity(hal: &Path, active: Polarity) -> TokenStream {
    let variant = ident(match active {
        Polarity::High => "ActiveHigh",
        Polarity::Low => "ActiveLow",
    });
    quote! { #hal::gpio::Polarity::#variant }
}

fn gpio_mode(mode: GpioMode) -> Ident {
    ident(match mode {
        GpioMode::Input => "InputMode",
        GpioMode::Output => "OutputMode",
        GpioMode::Flex => "FlexMode",
        GpioMode::Analog => "AnalogMode",
    })
}

fn gpio_value(
    hal: &Path,
    family: Family,
    pad: &Pad,
    mode: GpioMode,
    active: Polarity,
    initial: Initial,
    site: &str,
) -> TokenStream {
    let mode = gpio_mode(mode);
    let pad_name = ident(&pad.name);
    let polarity = polarity(hal, active);
    let initial = ident(match initial {
        Initial::Active => "Active",
        Initial::Inactive => "Inactive",
    });
    let config = pad_config(hal, family, pad.config);
    quote! {{
        /// SAFETY: The manifest assigns this pad, its GPIO access and its electrical settings.
        let assigned = unsafe {
            #hal::gpio::assign::<#hal::gpio::#mode, _>(
                __p.#pad_name, #polarity, #hal::gpio::Initial::#initial,
                const { &[#(#config),*] },
            )
        };
        assigned.unwrap_or_else(|error| error.panic_for(#site))
    }}
}

/// Assign an input pad with its manifest edge, for `gpio::Input::new`.
fn interrupt_value(
    hal: &Path,
    family: Family,
    pad: &Pad,
    active: Polarity,
    edge: Edge,
    site: &str,
) -> TokenStream {
    let pad_name = ident(&pad.name);
    let polarity = polarity(hal, active);
    let edge = ident(match edge {
        Edge::Rising => "Rising",
        Edge::Falling => "Falling",
        Edge::Both => "Both",
    });
    let config = pad_config(hal, family, pad.config);
    quote! {{
        /// SAFETY: The manifest assigns this pad, its GPIO access, its edge line and its electrical settings.
        let assigned = unsafe {
            #hal::gpio::assign_interrupt(
                __p.#pad_name, #polarity, #hal::gpio::Edge::#edge,
                const { &[#(#config),*] },
            )
        };
        assigned.unwrap_or_else(|error| error.panic_for(#site))
    }}
}

fn pad_config(hal: &Path, family: Family, config: PadConfig) -> Vec<TokenStream> {
    let ty = quote! { #hal::pinctrl::PinConfig };
    let mut settings = Vec::new();
    if let Some(bias) = config.bias {
        let variant = ident(match bias {
            Bias::Disable => "BiasDisable",
            Bias::PullUp => "PullUp",
            Bias::PullDown => "PullDown",
        });
        settings.push(quote! { #ty::#variant });
    }
    if let Some(drive) = config.drive {
        let variant = ident(match drive {
            Drive::OpenDrain => "OpenDrain",
            Drive::PushPull => "PushPull",
        });
        settings.push(quote! { #ty::#variant });
    }
    if let Some(speed) = config.speed {
        let grade = ident(match speed {
            Speed::Low => "Low",
            Speed::Medium => "Medium",
            Speed::High => "High",
            Speed::VeryHigh => "VeryHigh",
        });
        let speed = quote! { #hal::pinctrl::speed(#hal::pinctrl::Speed::#grade) };
        if family == Family::Stm32mp2 {
            settings.push(speed);
        } else {
            settings.extend([quote! { #speed[0] }, quote! { #speed[1] }]);
        }
    }
    if let Some(schmitt) = config.schmitt {
        settings.push(quote! { #ty::InputSchmitt(#schmitt) });
    }
    if let Some(strength) = config.vendor.dse {
        let strength = u32::from(strength);
        settings.push(quote! { #ty::DriveStrength(#strength) });
    }
    settings
}
