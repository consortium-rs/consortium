// Copyright 2026 Ethan Wu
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

//! Compatibility entry points for the configuration builder and codegen.

use std::path::Path;

use consortium_cfg_common::{config::Config, database::ChipDatabase};

use crate::{
    CfgError,
    diag::{DiagCtxt, ErrorGuaranteed, RenderedDiagnostics},
    pipeline::{self, Frozen},
    resolve::{Resolver, Validation},
    source::SourceMap,
    target::Target,
};

/// A parsed manifest bound to the data for its chip.
#[derive(Debug, Clone)]
pub struct Session {
    /// The parsed `Consortium.toml`.
    pub config: Config,
    /// The chip-family database selected by `[profile] chip`.
    pub database: ChipDatabase,
    target: Target,
}

impl Session {
    pub fn from_toml(content: &str) -> Result<Self, CfgError> {
        let config: Config =
            toml::from_str(content).map_err(|err| CfgError::Manifest(err.to_string()))?;
        let target = Target::load(&config.profile.chip)?;
        let session = Self::new(config, target);
        session.validate()?;
        Ok(session)
    }

    pub fn from_toml_with_diagnostics(
        content: &str,
        file: &Path,
    ) -> Result<Self, RenderedDiagnostics> {
        let mut dcx = DiagCtxt::default();
        Self::parse_with_diagnostics(content, &mut dcx)
            .map_err(|_| dcx.render(file, content, &SourceMap::new(content)))
    }

    pub fn parse_with_diagnostics(
        content: &str,
        dcx: &mut DiagCtxt,
    ) -> Result<Self, ErrorGuaranteed> {
        let config = pipeline::parse_manifest(content, dcx)?;
        let target = pipeline::load_target(&config, dcx)?;
        let session = Self::new(config, target);
        // Check the same compilation boundary used when lowering.
        pipeline::freeze_inputs(&session.config, session.target.clone(), dcx)?;
        Ok(session)
    }

    fn new(config: Config, target: Target) -> Self {
        Self {
            config,
            database: target.database.clone(),
            target,
        }
    }

    fn target(&self) -> Result<Target, CfgError> {
        Ok(self
            .target
            .for_session(&self.config.profile.chip, &self.database)?)
    }

    pub fn validate_with_diagnostics(&self, dcx: &mut DiagCtxt) -> Result<(), ErrorGuaranteed> {
        let target = self
            .target()
            .map_err(|error| pipeline::report_target_error(&error, dcx))?;
        pipeline::validate(
            &Resolver {
                config: &self.config,
                target: &target,
            },
            dcx,
        )?;
        Ok(())
    }

    pub fn validate(&self) -> Result<(), CfgError> {
        let target = self.target()?;
        Resolver {
            config: &self.config,
            target: &target,
        }
        .validate_with(Validation::Session, &mut |error, _, _| Err(error))?;
        Ok(())
    }

    /// Resolves the session's current inputs and freezes their hardware resources.
    pub fn freeze(&self) -> Result<Frozen, CfgError> {
        pipeline::freeze_first_error(&self.config, self.target()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use consortium_cfg_common::config::{Party, VisibleCore};

    const MANIFEST: &str = include_str!("../Consortium.example.stm32mp257.toml");

    fn cached_manifest(
        chip: &str,
        secondary: &str,
        doorbell: &str,
        base: u32,
        length: u32,
    ) -> String {
        format!(
            r#"
                [profile]
                chip = "{chip}"
                shared = "./shared"
                deploy_root = "/opt/consortium"

                [[ipc.channel]]
                name = "probe"
                doorbell = "{doorbell}"
                pattern = "memory"
                primary = "linux"
                secondary = "{secondary}"
                party.linux = {{ chan = 0, type = "Ping" }}
                party.{secondary} = {{ chan = 1, type = "Pong" }}
                config.memory = {{ base = {base}, length = {length} }}
                config.cache = true
                mtu = 128
            "#
        )
    }

    #[test]
    fn loads_example_manifest() {
        let session = Session::from_toml(MANIFEST).expect("example manifest should load");

        assert_eq!(session.config.profile.chip, "stm32mp257fak3");
        assert_eq!(session.database.name, "STM32MP25");
        assert_eq!(session.config.ipc.channels.len(), 2);
        assert_eq!(session.config.ipc.channels[0].doorbell, "ipcc1");
        assert_eq!(
            session.config.ipc.channels[0].endpoints[&Party::AcoreNonSecure].chan,
            0
        );
        assert_eq!(
            session.config.ipc.channels[0].endpoints[&"cm33".parse::<Party>().unwrap()].r#type,
            "MotionControl"
        );
        assert_eq!(
            session.config.ipc.channels[0].primary,
            Party::AcoreNonSecure
        );
        assert_eq!(
            session.config.ipc.channels[0].secondary,
            "cm33".parse::<Party>().unwrap()
        );
        assert_eq!(session.config.endpoints[&Party::AcoreNonSecure], "./app");
        assert_eq!(
            session
                .config
                .tee
                .as_ref()
                .unwrap()
                .uuid
                .to_string()
                .to_uppercase(),
            "48551DD5-74B2-4D24-BF9D-A09F02F5C56F"
        );

        // `[dbg] mode` flattens alongside the `[dbg.<core>]` tables.
        assert_eq!(
            session.config.dbg.mode,
            consortium_cfg_common::config::DbgMode::Auto
        );
        let cm33_dbg = session.config.dbg.cores[&"cm33".parse::<VisibleCore>().unwrap()];
        assert_eq!(cm33_dbg.mtu, 64);
        assert_eq!(cm33_dbg.memory.length, 0x2000);

        let i2c1 = &session.config.peripheral["i2c1"];
        assert_eq!(i2c1.owner, VisibleCore::Ap);
        assert_eq!(i2c1.pin["sda"], "PA2");

        let spi1 = &session.config.peripheral["spi1"];
        assert_eq!(spi1.owner, "cm33".parse().unwrap());
    }

    #[test]
    fn rejects_unknown_doorbell() {
        let manifest = r#"
            [profile]
            chip = "stm32mp257fak3"
            shared = "./shared"
            deploy_root = "/opt/consortium"

            [[ipc.channel]]
            name = "probe"
            doorbell = "nope"
            pattern = "memory"
            primary = "linux"
            secondary = "cm33"
            party.linux = { chan = 0, type = "Ping" }
            party.cm33 = { chan = 1, type = "Pong" }
            config.memory = { base = 0x00040000, length = 0x00008000 }
            mtu = 128
        "#;

        let err = Session::from_toml(manifest).unwrap_err();
        assert!(matches!(err, CfgError::UnknownDoorbell { .. }));
        // The hint lists real doorbells with their TRM pages.
        assert!(err.to_string().contains("HSEM (TRM p. 1306)"));
    }

    #[test]
    fn rejects_doorbell_party_unavailable() {
        let manifest = r#"
            [profile]
            chip = "stm32mp257fak3"
            shared = "./shared"
            deploy_root = "/opt/consortium"

            [[ipc.channel]]
            name = "probe"
            doorbell = "ipcc1"
            pattern = "memory"
            primary = "linux"
            secondary = "cm0p"
            party.cm0p = { chan = 0, type = "PowerMode" }
            config.memory = { base = 0x00040000, length = 0x00008000 }
            mtu = 128
        "#;

        let err = Session::from_toml(manifest).unwrap_err();
        assert!(matches!(err, CfgError::DoorbellPartyUnavailable { .. }));
        assert!(err.to_string().contains("Configured parties: linux"));
        assert!(err.to_string().contains("TRM"));
    }

    #[test]
    fn rejects_unavailable_doorbell_channel() {
        let manifest = r#"
            [profile]
            chip = "stm32mp257fak3"
            shared = "./shared"
            deploy_root = "/opt/consortium"

            [[ipc.channel]]
            name = "probe"
            doorbell = "ipcc1"
            pattern = "memory"
            primary = "linux"
            secondary = "cm33"
            party.linux = { chan = 32, type = "Ping" }
            config.memory = { base = 0x00040000, length = 0x00008000 }
            mtu = 128
        "#;

        // IPCC1 has 32 channels, so `chan = 32` is one past the last.
        assert!(matches!(
            Session::from_toml(manifest),
            Err(CfgError::DoorbellChannelUnavailable { .. })
        ));
    }

    #[test]
    fn rejects_duplicate_doorbell_channel() {
        let manifest = r#"
            [profile]
            chip = "stm32mp257fak3"
            shared = "./shared"
            deploy_root = "/opt/consortium"

            [[ipc.channel]]
            name = "probe"
            doorbell = "ipcc1"
            pattern = "memory"
            primary = "linux"
            secondary = "cm33"
            party.linux = { chan = 0, type = "Ping" }
            party.cm33 = { chan = 0, type = "Pong" }
            config.memory = { base = 0x00040000, length = 0x00008000 }
            mtu = 128
        "#;

        assert!(matches!(
            Session::from_toml(manifest),
            Err(CfgError::DoorbellChannelDuplicate { .. })
        ));
    }

    /// IPC region `0x40_0000..0x48_0000` sits outside every SRAM window on
    /// STM32MP25 (SRAM1 starts at `0x04_0000`, and the SRAM windows end at
    /// `0x08_0000`), so it must be rejected.
    #[test]
    fn rejects_region_outside_sram() {
        let manifest = r#"
            [profile]
            chip = "stm32mp257fak3"
            shared = "./shared"
            deploy_root = "/opt/consortium"

            [[ipc.channel]]
            name = "probe"
            doorbell = "ipcc1"
            pattern = "memory"
            primary = "linux"
            secondary = "cm33"
            party.linux = { chan = 0, type = "Ping" }
            config.memory = { base = 0x00400000, length = 0x00080000 }
            mtu = 128
        "#;

        assert!(matches!(
            Session::from_toml(manifest),
            Err(CfgError::RegionOutOfBounds { .. })
        ));
    }

    /// A non-power-of-two region length is not MPU-expressible.
    #[test]
    fn rejects_non_power_of_two_region() {
        let manifest = r#"
            [profile]
            chip = "stm32mp257fak3"
            shared = "./shared"
            deploy_root = "/opt/consortium"

            [[ipc.channel]]
            name = "probe"
            doorbell = "ipcc1"
            pattern = "memory"
            primary = "linux"
            secondary = "cm33"
            party.linux = { chan = 0, type = "Ping" }
            config.memory = { base = 0x00400000, length = 0x00006000 }
            mtu = 128
        "#;

        assert!(matches!(
            Session::from_toml(manifest),
            Err(CfgError::RegionNotMpuAligned { .. })
        ));
    }

    /// Manifest with one acknowledgement-capable MU channel, parameterised so each test
    /// can break exactly one thing about it.
    fn imx95_ack_manifest(linux_ack: &str, cm7_ack: &str, ack: bool) -> String {
        format!(
            r#"
            [profile]
            chip = "mimx9596xvt"
            shared = "./shared"
            deploy_root = "/opt/consortium"

            [[ipc.channel]]
            name = "sensor"
            doorbell = "mu7"
            pattern = "memory"
            primary = "linux"
            secondary = "cm7"
            party.linux = {{ chan = 6, {linux_ack} type = "SensorData" }}
            party.cm7 = {{ chan = 7, {cm7_ack} type = "MotionControl" }}
            config.memory = {{ base = 0x88300000, length = 0x4000 }}
            config.ack = {ack}
            mtu = 128
        "#
        )
    }

    #[test]
    fn accepts_ack_channels_alongside_the_data_lines() {
        let manifest = imx95_ack_manifest("ack_chan = 0,", "ack_chan = 1,", true);
        Session::from_toml(&manifest).expect("distinct ack lines should be valid");
    }

    /// Acknowledgement needs a line of its own, so opting in without naming one is a
    /// configuration error rather than a silent fallback.
    #[test]
    fn rejects_ack_without_an_ack_channel() {
        let manifest = imx95_ack_manifest("", "ack_chan = 1,", true);
        let err = Session::from_toml(&manifest).unwrap_err();
        assert!(matches!(err, CfgError::IpcAckChannelMissing { .. }));
        assert!(err.to_string().contains("ack_chan"));
    }

    /// The mirror image: a line declared for a capability the channel never enables would
    /// silently reserve a doorbell channel that nothing rings.
    #[test]
    fn rejects_an_ack_channel_without_the_capability() {
        let manifest = imx95_ack_manifest("ack_chan = 0,", "ack_chan = 1,", false);
        assert!(matches!(
            Session::from_toml(&manifest),
            Err(CfgError::IpcAckChannelUnexpected { .. })
        ));
    }

    /// An acknowledgement line is a doorbell channel like any other, so it goes through the
    /// same collision check — here it aliases the peer's data line, which would make the
    /// peer's receive half and this side's acknowledgement wait share one line.
    #[test]
    fn rejects_an_ack_channel_that_aliases_a_data_line() {
        let manifest = imx95_ack_manifest("ack_chan = 7,", "ack_chan = 1,", true);
        assert!(matches!(
            Session::from_toml(&manifest),
            Err(CfgError::DoorbellChannelDuplicate { channel: 7, .. })
        ));
    }

    /// ...and through the same bounds check: MU exposes eight channels.
    #[test]
    fn rejects_an_out_of_range_ack_channel() {
        let manifest = imx95_ack_manifest("ack_chan = 0,", "ack_chan = 64,", true);
        assert!(matches!(
            Session::from_toml(&manifest),
            Err(CfgError::DoorbellChannelUnavailable { channel: 64, .. })
        ));
    }

    #[test]
    fn accepts_cached_non_power_of_two_region() {
        let manifest = cached_manifest("mimx9596xvt", "cm7", "mu7", 0x8830_0000, 0x6000);
        Session::from_toml(&manifest).expect("cache-line-aligned cached region should be valid");
    }

    #[test]
    fn rejects_region_too_small_for_aligned_slot_pair() {
        let manifest = cached_manifest("mimx9596xvt", "cm7", "mu7", 0x8830_0000, 0x200);
        let err = Session::from_toml(&manifest).unwrap_err();
        assert!(matches!(
            err,
            CfgError::IpcRegionTooSmall {
                length: 0x200,
                mtu: 128,
                required: 0x24c,
                ..
            }
        ));
        assert!(err.to_string().contains("bidirectional slot pair"));
    }

    #[test]
    fn accepts_smallest_cache_aligned_region_for_slot_pair() {
        let manifest = cached_manifest("mimx9596xvt", "cm7", "mu7", 0x8830_0000, 0x280);
        Session::from_toml(&manifest)
            .expect("0x280 bytes contains both aligned 128-byte-MTU slots");
    }

    #[test]
    fn rejects_cached_region_with_partial_cache_line() {
        for (base, length) in [(0x8830_0000, 0x4020), (0x8830_0020, 0x4000)] {
            let manifest = cached_manifest("mimx9596xvt", "cm7", "mu7", base, length);
            assert!(matches!(
                Session::from_toml(&manifest),
                Err(CfgError::RegionNotCacheAligned { .. })
            ));
        }
    }

    #[test]
    fn rejects_cached_region_on_cacheless_controller() {
        let manifest = cached_manifest("mimx9352", "cm33", "mu1", 0x0048_8000, 0x4000);
        let err = Session::from_toml(&manifest).unwrap_err();
        assert!(matches!(err, CfgError::IpcCacheUnsupported { .. }));
        assert!(err.to_string().contains("cm33"));
    }

    /// The i.MX 95 System Manager grants the M7 no OCRAM, so a channel placed there
    /// is rejected before it reaches the board, where it would bus-fault.
    #[test]
    fn rejects_a_region_the_controller_cannot_access() {
        let manifest = r#"
            [profile]
            chip = "mimx9596xvt"
            shared = "./shared"
            deploy_root = "/opt/consortium"

            [[ipc.channel]]
            name = "probe"
            doorbell = "mu7"
            pattern = "memory"
            primary = "linux"
            secondary = "cm7"
            party.linux = { chan = 0, type = "Ping" }
            party.cm7 = { chan = 1, type = "Pong" }
            config.memory = { base = 0x004C0000, length = 0x4000 }
            mtu = 128
        "#;
        let err = Session::from_toml(manifest).unwrap_err();
        assert!(
            matches!(&err, CfgError::RegionNotVisible { window, core, .. }
                if window == "OCRAM" && core == "cm7"),
            "{err}"
        );
    }

    /// A debug ring is drained by the AP, so it needs the AP's access as well as
    /// its own core's.
    #[test]
    fn rejects_a_dbg_ring_the_ap_cannot_drain() {
        let manifest = r#"
            [profile]
            chip = "mimx9596xvt"
            shared = "./shared"
            deploy_root = "/opt/consortium"

            [dbg.cm7]
            memory = { base = 0x004C0000, length = 0x2000 }
            mtu = 64
        "#;
        assert!(matches!(
            Session::from_toml(manifest),
            Err(CfgError::RegionNotVisible { .. })
        ));
    }

    /// A region whose base is not aligned to its (power-of-two) size is not
    /// MPU-expressible.
    #[test]
    fn rejects_misaligned_region() {
        // length 0x4000 (16 KiB) but base 0x402000 is only 8 KiB-aligned.
        let manifest = r#"
            [profile]
            chip = "stm32mp257fak3"
            shared = "./shared"
            deploy_root = "/opt/consortium"

            [[ipc.channel]]
            name = "probe"
            doorbell = "ipcc1"
            pattern = "memory"
            primary = "linux"
            secondary = "cm33"
            party.linux = { chan = 0, type = "Ping" }
            config.memory = { base = 0x00402000, length = 0x00004000 }
            mtu = 128
        "#;

        let err = Session::from_toml(manifest).unwrap_err();
        assert!(matches!(err, CfgError::RegionNotMpuAligned { .. }));
        assert!(err.to_string().contains("aligned"));
    }

    /// A region smaller than the ARMv7-M minimum (32 bytes) is rejected.
    #[test]
    fn rejects_subminimal_region() {
        let manifest = r#"
            [profile]
            chip = "stm32mp257fak3"
            shared = "./shared"
            deploy_root = "/opt/consortium"

            [[ipc.channel]]
            name = "probe"
            doorbell = "ipcc1"
            pattern = "memory"
            primary = "linux"
            secondary = "cm33"
            party.linux = { chan = 0, type = "Ping" }
            config.memory = { base = 0x00400000, length = 0x10 }
            mtu = 128
        "#;

        assert!(matches!(
            Session::from_toml(manifest),
            Err(CfgError::RegionNotMpuAligned { .. })
        ));
    }

    /// `[dbg.ap]` is rejected: the AP is always the host, never a logger.
    #[test]
    fn rejects_dbg_on_application_processor() {
        let manifest = r#"
            [profile]
            chip = "stm32mp257fak3"
            shared = "./shared"
            deploy_root = "/opt/consortium"

            [dbg.ap]
            memory = { base = 0x00044000, length = 0x00002000 }
            mtu = 64
        "#;

        assert!(matches!(
            Session::from_toml(manifest),
            Err(CfgError::DbgHostNotLoggable)
        ));
    }

    /// A `[dbg.<core>]` table naming a core the chip does not expose is rejected.
    #[test]
    fn rejects_dbg_on_unknown_core() {
        let manifest = r#"
            [profile]
            chip = "stm32mp257fak3"
            shared = "./shared"
            deploy_root = "/opt/consortium"

            [dbg.cm7]
            memory = { base = 0x00044000, length = 0x00002000 }
            mtu = 64
        "#;

        assert!(matches!(
            Session::from_toml(manifest),
            Err(CfgError::DbgCoreNotVisible { .. })
        ));
    }

    #[test]
    fn rejects_overlapping_regions() {
        let manifest = r#"
            [profile]
            chip = "stm32mp257fak3"
            shared = "./shared"
            deploy_root = "/opt/consortium"

            [dbg.cm33]
            memory = { base = 0x00044000, length = 0x00002000 }
            mtu = 64

            [[ipc.channel]]
            name = "probe"
            doorbell = "ipcc1"
            pattern = "memory"
            primary = "linux"
            secondary = "cm33"
            party.linux = { chan = 0, type = "Ping" }
            config.memory = { base = 0x00040000, length = 0x00008000 }
            mtu = 128
        "#;

        assert!(matches!(
            Session::from_toml(manifest),
            Err(CfgError::RegionOverlap { .. })
        ));
    }

    /// A coprocessor-owned peripheral present in that core's chip map validates.
    #[test]
    fn accepts_peripheral_present_on_core() {
        let manifest = r#"
            [profile]
            chip = "stm32mp257fak3"
            shared = "./shared"
            deploy_root = "/opt/consortium"

            [[ipc.channel]]
            name = "probe"
            doorbell = "ipcc1"
            pattern = "memory"
            primary = "linux"
            secondary = "cm33"
            party.linux = { chan = 0, type = "Ping" }
            config.memory = { base = 0x00040000, length = 0x00002000 }
            mtu = 128

            [peripheral.i2c1]
            owner = "cm33"
            clock = 64000000
            frequency = 100000
        "#;

        assert!(Session::from_toml(manifest).is_ok());
    }

    /// A coprocessor-owned peripheral absent from that core's chip map is
    /// rejected: the map is the accessibility filter.
    #[test]
    fn rejects_peripheral_absent_on_core() {
        let manifest = r#"
            [profile]
            chip = "stm32mp257fak3"
            shared = "./shared"
            deploy_root = "/opt/consortium"

            [[ipc.channel]]
            name = "probe"
            doorbell = "ipcc1"
            pattern = "memory"
            primary = "linux"
            secondary = "cm33"
            party.linux = { chan = 0, type = "Ping" }
            config.memory = { base = 0x00040000, length = 0x00002000 }
            mtu = 128

            [peripheral.nonexistent99]
            owner = "cm33"
        "#;

        assert!(matches!(
            Session::from_toml(manifest),
            Err(CfgError::PeripheralNotOnCore { .. })
        ));
    }

    const IMX952_MANIFEST: &str = include_str!("../Consortium.example.mimx952.toml");

    /// The i.MX 952 example loads against its own database, not i.MX 95's: its
    /// pins validate against the i.MX 952 signal map, and its MU7/MU8 channels
    /// resolve to the WAKEUP-domain windows that moved on this die.
    #[test]
    fn loads_imx952_example_manifest() {
        let session = Session::from_toml(IMX952_MANIFEST).expect("i.MX 952 example should load");
        assert_eq!(session.database.name, "MIMX952");
        assert_eq!(session.config.ipc.channels.len(), 2);
        let mu7 = session
            .database
            .peripheral
            .doorbells
            .iter()
            .find(|bell| bell.name == "MU7")
            .expect("i.MX 952 declares MU7");
        let cm7 = mu7
            .parties
            .iter()
            .find(|party| party.core.to_string() == "cm7")
            .expect("the CM7 drives MU7");
        assert_eq!(cm7.memory, 0x0206_0000);
    }

    /// As on i.MX 95, the System Manager grants the M7 no OCRAM (imx-sm
    /// `mx952evk.cfg`), so a CM7 debug ring there is refused; the shared DDR
    /// window is the place for it.
    #[test]
    fn imx952_cm7_ring_needs_the_shared_ddr_window() {
        let manifest = |base: u32| {
            format!(
                r#"
                    [profile]
                    chip = "mimx9529avzxn"
                    shared = "./shared"
                    deploy_root = "/opt/consortium"

                    [endpoints]
                    linux = "./app"
                    cm7 = "./firmware"

                    [dbg.cm7]
                    memory = {{ base = {base:#x}, length = 0x2000 }}
                    mtu = 64
                "#
            )
        };
        assert!(matches!(
            Session::from_toml(&manifest(0x004C_0000)),
            Err(CfgError::RegionNotVisible { .. })
        ));
        Session::from_toml(&manifest(0x8830_0000)).expect("a CM7 ring in shared DDR is valid");
    }

    const MP235_MANIFEST: &str = include_str!("../Consortium.example.stm32mp235.toml");

    /// An STM32MP23 manifest with one CM33 channel and `extra` appended.
    fn mp235_manifest(doorbell: &str, secondary: &str, base: u32, extra: &str) -> String {
        format!(
            r#"
                [profile]
                chip = "stm32mp235fak3"
                shared = "./shared"
                deploy_root = "/opt/consortium"

                [[ipc.channel]]
                name = "probe"
                doorbell = "{doorbell}"
                pattern = "memory"
                primary = "linux"
                secondary = "{secondary}"
                party.linux = {{ chan = 0, type = "Ping" }}
                party.{secondary} = {{ chan = 1, type = "Pong" }}
                config.memory = {{ base = {base}, length = 0x4000 }}
                mtu = 128

                {extra}
            "#
        )
    }

    #[test]
    fn loads_mp235_example_manifest() {
        let session = Session::from_toml(MP235_MANIFEST).expect("MP235 example should load");
        assert_eq!(session.database.name, "STM32MP23");
        assert_eq!(session.config.ipc.channels.len(), 1);
    }

    /// IPCC2 is the MP25 CM0+'s mailbox; MP23 has no CM0+ and no IPCC2.
    #[test]
    fn mp235_rejects_ipcc2() {
        let manifest = mp235_manifest("ipcc2", "cm33", 0x0006_4000, "");
        assert!(matches!(
            Session::from_toml(&manifest),
            Err(CfgError::UnknownDoorbell { .. })
        ));
    }

    #[test]
    fn mp235_rejects_a_cm0p_endpoint() {
        let manifest = mp235_manifest("ipcc1", "cm0p", 0x0006_4000, "");
        assert!(Session::from_toml(&manifest).is_err());
    }

    /// I2C3 exists on MP25 but not MP23 (DS14634: 4x I2C, i.e. I2C1/2/7/8).
    #[test]
    fn mp235_rejects_an_mp25_only_peripheral() {
        let i2c = |name: &str| format!("[peripheral.{name}]\nowner = \"cm33\"");
        let absent = mp235_manifest("ipcc1", "cm33", 0x0006_4000, &i2c("i2c3"));
        assert!(matches!(
            Session::from_toml(&absent),
            Err(CfgError::PeripheralNotOnCore { .. })
        ));
        let present = mp235_manifest("ipcc1", "cm33", 0x0006_4000, &i2c("i2c8"));
        assert!(Session::from_toml(&present).is_ok());
    }

    /// The 32 KB MP23 lacks against MP25 is LPSRAM1-3 (776 KB vs 808 KB).
    #[test]
    fn mp235_rejects_an_lpsram_window() {
        let manifest = mp235_manifest("ipcc1", "cm33", 0x000C_4000, "");
        assert!(Session::from_toml(&manifest).is_err());
    }

    /// A manifest with only `[profile]` and the given peripheral tables.
    fn pins_manifest(chip: &str, peripherals: &str) -> String {
        format!(
            r#"
            [profile]
            chip = "{chip}"
            shared = "./shared"
            deploy_root = "/opt/consortium"

            {peripherals}
            "#
        )
    }

    /// STM32MP257FAK is the VFBGA424 part (the DK board's). I2C1_SDA reaches
    /// PA2 (AF10), PI1, and PJ10 (AF9), and PJ10 is bonded out only on TFBGA436.
    #[test]
    fn accepts_pins_the_pad_can_carry() {
        let manifest = pins_manifest(
            "stm32mp257fak3",
            "[peripheral.i2c1]\nowner = \"ap\"\npin.sda = \"PA2\"\npin.scl = \"pa3\"",
        );
        assert!(Session::from_toml(&manifest).is_ok());
    }

    #[test]
    fn rejects_a_pad_that_cannot_carry_the_signal() {
        let manifest = pins_manifest(
            "stm32mp257fak3",
            "[peripheral.i2c1]\nowner = \"ap\"\npin.sda = \"PB0\"",
        );
        match Session::from_toml(&manifest) {
            Err(CfgError::PinCannotCarry { pad, allowed, .. }) => {
                assert_eq!(pad, "PB0");
                assert_eq!(allowed, "PA2, PI1, PJ10");
            }
            other => panic!("expected PinCannotCarry, got {other:?}"),
        }
    }

    /// Pin keys are the vendor's signal names: NXP LPSPI has `sin`/`sout`,
    /// not `miso`/`mosi`.
    #[test]
    fn rejects_a_signal_the_peripheral_does_not_have() {
        let manifest = pins_manifest(
            "mimx9596xvt",
            "[peripheral.lpspi2]\nowner = \"ap\"\npin.miso = \"UART1_RXD\"",
        );
        assert!(matches!(
            Session::from_toml(&manifest),
            Err(CfgError::PinSignalUnknown { function, .. }) if function == "LPSPI2_MISO"
        ));
        let manifest = pins_manifest(
            "mimx9596xvt",
            "[peripheral.lpspi2]\nowner = \"ap\"\npin.sin = \"UART1_RXD\"",
        );
        assert!(Session::from_toml(&manifest).is_ok());
    }

    /// The package comes from `[profile] chip`; a chip name too short to pick
    /// one leaves the package check off.
    #[test]
    fn rejects_a_pad_the_package_does_not_bond_out() {
        let peripheral = "[peripheral.i2c1]\nowner = \"ap\"\npin.sda = \"PJ10\"";
        match Session::from_toml(&pins_manifest("stm32mp257fak3", peripheral)) {
            Err(CfgError::PinNotInPackage { package, .. }) => assert_eq!(package, "VFBGA424"),
            other => panic!("expected PinNotInPackage, got {other:?}"),
        }
        assert!(Session::from_toml(&pins_manifest("stm32mp257fai3", peripheral)).is_ok());
        assert!(Session::from_toml(&pins_manifest("stm32mp257", peripheral)).is_ok());
    }

    /// One pad, two signals: PE4 carries both SPI1_MOSI and FDCAN1_TX.
    #[test]
    fn rejects_a_pad_assigned_twice() {
        let manifest = pins_manifest(
            "stm32mp257fak3",
            "[peripheral.spi1]\nowner = \"ap\"\npin.mosi = \"PE4\"\n\n\
             [peripheral.fdcan1]\nowner = \"ap\"\npin.tx = \"PE4\"",
        );
        match Session::from_toml(&manifest) {
            Err(CfgError::PinConflict { first, second, .. }) => {
                assert_eq!(
                    (first.as_str(), second.as_str()),
                    ("fdcan1.tx", "spi1.mosi")
                );
            }
            other => panic!("expected PinConflict, got {other:?}"),
        }
    }
}
