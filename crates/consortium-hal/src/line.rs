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

//! How an interrupt source reaches the core.
//!
//! Most sources drive an NVIC line of their own. On the i.MX 95/952 CM7 some do
//! not: they are inputs to IRQSTEER, a combiner whose outputs are themselves NVIC
//! lines (224 and up), and a source is enabled by unmasking its input there and
//! enabling the output's line. Ordinary peripherals on i.MX 952 (LPSPI9, GPT2–5,
//! SAI6, XSPI1) have no other path, so a driver cannot assume a source is an NVIC
//! line.
//!
//! [`Line`] carries either case as data. `scripts/pac/gen_peripherals.py` computes
//! it from the chip dump for every line a peripheral raises, and each driver's
//! `Instance` exposes the lines it uses. This crate only names the numbers: the
//! IRQSTEER registers live in `consortium-hal-imx9`'s `irqsteer` module, since
//! their layout differs between dies.

/// A CPU interrupt line, by its external interrupt number: on Cortex-M, the
/// NVIC exception number minus 16.
///
/// This is data only. Masking, pending and priority belong to the chip HAL's
/// interrupt controller (its `nvic` module on Cortex-M), reached through
/// [`InterruptController`](crate::interrupt::InterruptController). Prefer the
/// chip PAC's `Interrupt` enum where a line is known statically; this is the
/// form for numbers carried as data, such as a driver's [`Line`] constants.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Irq(pub u16);

/// One interrupt source, as the running core receives it.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Line {
    /// The source drives this NVIC line (external interrupt number) directly.
    Nvic(u16),
    /// The source is an IRQSTEER input, delivered through one of its outputs.
    Steered(Steered),
}

/// A source routed through an IRQSTEER combiner.
///
/// All three numbers come from the chip dump, so a driver never derives one from
/// another: `output` is the group of 64 inputs `input` belongs to, and `line` is
/// that output's NVIC line. Keeping `line` here lets code that only needs the CPU
/// side (priorities, pending state) handle both [`Line`] variants alike.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Steered {
    /// Input index within the IRQSTEER block, counted from 0.
    pub input: u16,
    /// IRQSTEER output (channel output interrupt) the input is grouped under.
    pub output: u8,
    /// The NVIC line that output drives.
    pub line: u16,
}

impl Line {
    /// A steered source: IRQSTEER `input`, grouped under `output`, which drives
    /// NVIC `line`. The constructor generated peripheral maps spell.
    pub const fn steered(input: u16, output: u8, line: u16) -> Self {
        Self::Steered(Steered {
            input,
            output,
            line,
        })
    }

    /// The NVIC line the core takes this source on: the source's own line, or
    /// its IRQSTEER output's, which other sources share.
    pub const fn cpu_line(self) -> Irq {
        match self {
            Self::Nvic(line) => Irq(line),
            Self::Steered(steered) => Irq(steered.line),
        }
    }

    /// The source's own NVIC line, or `None` when it is steered.
    ///
    /// Use this where masking the line must affect only this source: masking a
    /// steered source's output line would silence every other input on it.
    pub const fn nvic(self) -> Option<Irq> {
        match self {
            Self::Nvic(line) => Some(Irq(line)),
            Self::Steered(_) => None,
        }
    }

    /// The IRQSTEER routing, or `None` for a direct NVIC line.
    pub const fn steering(self) -> Option<Steered> {
        match self {
            Self::Nvic(_) => None,
            Self::Steered(steered) => Some(steered),
        }
    }
}

/// Declare a driver's `Lines` struct: one `Option<Line>` field per interrupt
/// signal the driver's block can raise, plus a `NONE` constant with every field
/// `None`, and a `signal` module with one marker type per field for
/// [`InterruptSignal`](crate::interrupt::typelevel::InterruptSignal).
///
/// An instance's constant is built with [`lines_value!`](crate::lines_value) from the line list
/// `gen_peripherals.py` emits, so a field the generator does not list (a line
/// this core does not receive, or one this instance lacks) stays `None`.
///
/// ```
/// consortium_hal::lines! {
///     /// Interrupt lines of a FlexCAN instance.
///     pub struct Lines {
///         /// Message buffers and bus-off.
///         irq,
///         /// Error and warning conditions.
///         error,
///     }
/// }
///
/// use consortium_hal::line::Line;
/// const CAN1: Lines = consortium_hal::lines_value!(Lines { irq: Line::Nvic(8) });
/// assert_eq!(CAN1.irq, Some(Line::Nvic(8)));
/// assert_eq!(CAN1.error, None);
///
/// // The generated lists also name each line's type; `lines_value!` ignores it.
/// const CAN2: Lines = consortium_hal::lines_value!(Lines { irq: Line::Nvic(38) => CAN2 });
/// assert_eq!(CAN2.irq, Some(Line::Nvic(38)));
///
/// // One marker per field.
/// let _: Option<signal::irq> = None;
/// let _: Option<signal::error> = None;
/// ```
#[macro_export]
macro_rules! lines {
    (
        $(#[$meta:meta])*
        $vis:vis struct $name:ident {
            $($(#[$field_meta:meta])* $field:ident),* $(,)?
        }
    ) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
        $vis struct $name {
            $(
                $(#[$field_meta])*
                pub $field: ::core::option::Option<$crate::line::Line>,
            )*
        }

        impl $name {
            /// No line reaches this core.
            pub const NONE: Self = Self {
                $($field: ::core::option::Option::None,)*
            };
        }

        /// One uninhabited marker per interrupt signal, named after its
        /// `Lines` field. A driver bounds an instance with
        /// `consortium_hal::interrupt::typelevel::InterruptSignal<signal::field>`
        /// to require that the signal reaches this core.
        $vis mod signal {
            $(
                $(#[$field_meta])*
                #[allow(non_camel_case_types)]
                #[derive(Debug)]
                pub enum $field {}
            )*
        }
    };
}

/// Build a [`lines!`] struct from a `{ field: line, ... }` list, leaving the
/// fields it does not name `None`. The form generated `impl_*!` invocations
/// pass their line list through.
///
/// Each entry may carry `=> LINE_TYPE`, the line's type-level interrupt, as
/// the generated lists do for [`impl_signals!`](crate::impl_signals). It is
/// ignored here.
#[macro_export]
macro_rules! lines_value {
    ($($ty:ident)::+ { $($field:ident: $line:expr $(=> $irq:ident)?),* $(,)? }) => {{
        // Listing every field leaves the update with nothing to fill.
        #[allow(clippy::needless_update)]
        let lines = $($ty)::+ {
            $($field: ::core::option::Option::Some($line),)*
            ..$($ty)::+::NONE
        };
        lines
    }};
}

#[cfg(test)]
mod tests {
    use super::{Irq, Line, Steered};

    #[test]
    fn direct_line_is_its_own_cpu_line() {
        let line = Line::Nvic(128);
        assert_eq!(line.cpu_line(), Irq(128));
        assert_eq!(line.nvic(), Some(Irq(128)));
        assert_eq!(line.steering(), None);
    }

    /// i.MX 95 MSGINTR1: source 246 is input 12 on output 0 (line 224).
    #[test]
    fn steered_line_reports_its_output() {
        let routing = Steered {
            input: 12,
            output: 0,
            line: 224,
        };
        let line = Line::Steered(routing);
        assert_eq!(Line::steered(12, 0, 224), line);
        assert_eq!(line.cpu_line(), Irq(224));
        assert_eq!(line.nvic(), None);
        assert_eq!(line.steering(), Some(routing));
    }
}
