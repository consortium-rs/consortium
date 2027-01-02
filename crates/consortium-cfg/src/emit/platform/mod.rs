// Copyright 2026-2027 Ethan Wu
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// SPDX-License-Identifier: Apache-2.0

//! What each family's access control must contain for the manifest to work.
//!
//! i.MX 93's grants are code: a secure stage inside the generated controller
//! module. STM32MP2's belong to boot firmware Consortium does not build, so they
//! are files the user merges into the board's OP-TEE device tree, and i.MX
//! 95/952's belong to the System Manager's configuration, so they are lines the
//! user merges into its `.cfg`.

pub(crate) mod imx93;
pub(crate) mod imx95;
pub(crate) mod stm32mp2;

use crate::{CfgError, Frozen};

/// The files staged under `dist/platform/`, as name and contents. Empty when the
/// family needs none or no controller core owns anything.
pub fn files(frozen: &Frozen) -> Result<Vec<(String, String)>, CfgError> {
    // `freeze` already reported every way the plan can fail.
    let ir = frozen.ir();
    if let Some(plan) = stm32mp2::plan(ir, &mut |error, _, _| Err(error))? {
        return Ok(plan.files());
    }
    let plan = imx95::plan(ir, &mut |error, _, _| Err(error))?;
    Ok(plan.map_or_else(Vec::new, |plan| plan.files()))
}
