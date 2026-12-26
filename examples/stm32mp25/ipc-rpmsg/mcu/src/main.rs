// SPDX-License-Identifier: Apache-2.0

#![no_std]
#![no_main]

#[path = "../../../shared/fault.rs"]
mod fault;
consortium_runtime_mcu::include_generated!();
include!("../../../../shared/rpmsg/sensor.rs");
