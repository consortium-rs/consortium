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

#![cfg(feature = "mimx93")]

use consortium_pac_imx9::peripherals::trdc::{BlockConfig, Glbac, TrdcMbc2, TrdcMbc4};

#[test]
fn secure_grant_registers_match_the_imx93_map() {
    // SAFETY: these are the secure TRDC_A and TRDC_N bases. The test only
    // computes addresses and never reads or writes MMIO.
    let aon = unsafe { TrdcMbc2::from_ptr(0x5427_0000 as *mut ()) };
    // SAFETY: the PAC is used for address arithmetic only.
    let nic = unsafe { TrdcMbc4::from_ptr(0x5901_0000 as *mut ()) };

    assert_eq!(aon.MBC(0).GLBAC(1).as_ptr() as usize, 0x5428_0024);
    let aips1 = aon.MBC(0).DOMAIN(2);
    assert_eq!(aips1.MEM0_CFG(35 / 8).as_ptr() as usize, 0x5428_0450);
    assert_eq!(aips1.MEM0_CFG(47 / 8).as_ptr() as usize, 0x5428_0454);
    assert_eq!(aips1.MEM0_CFG(127 / 8).as_ptr() as usize, 0x5428_047c);
    let tcm = aon.MBC(1).DOMAIN(2);
    assert_eq!(tcm.MEM0_CFG(0).as_ptr() as usize, 0x5428_2440);
    assert_eq!(tcm.MEM1_CFG(0).as_ptr() as usize, 0x5428_2580);
    let ocram = nic.MBC(3).DOMAIN(2);
    assert_eq!(ocram.MEM0_CFG(0).as_ptr() as usize, 0x5902_6440);
    assert_eq!(ocram.MEM1_CFG(0).as_ptr() as usize, 0x5902_6580);
    assert_eq!(ocram.MEM1_CFG(39 / 8).as_ptr() as usize, 0x5902_6590);

    let dram = nic.MRC(0).DOMAIN(3).REGION(0);
    assert_eq!(dram.START().as_ptr() as usize, 0x5902_8340);
    assert_eq!(dram.END().as_ptr() as usize, 0x5902_8344);
}

#[test]
fn block_words_keep_each_policy_and_nse_bit_separate() {
    let mut word = BlockConfig::default();
    word.set_MBACSEL(3, 1);
    word.set_NSE(3, true);
    word.set_NSE(7, true);
    assert_eq!(word.0, 0x8000_9000);

    let mut policy = Glbac::default();
    policy.set_NPR(true);
    policy.set_NUR(true);
    assert_eq!(policy.0, 0x44);
}
