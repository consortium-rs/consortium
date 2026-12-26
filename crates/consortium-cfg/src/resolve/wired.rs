// SPDX-License-Identifier: Apache-2.0

use super::*;
use consortium_data::config::ipc::WiredConfig;

impl Resolver<'_> {
    pub(super) fn resolve_wired(&self, ir: &mut IrBuilder) {
        let drivers: HashMap<_, _> =
            ir.0.functions
                .iter()
                .filter_map(|f| match f {
                    Function::Driver(d) => Some((d.name.clone(), d.instance)),
                    _ => None,
                })
                .collect();
        for (index, link) in self.config.ipc.wired.iter().enumerate() {
            let Some(&port) = drivers.get(&link.peripheral) else {
                continue;
            };
            let core = self.config.peripheral[&link.peripheral].owner;
            let dma = if let WiredConfig::Uart { dma: Some(dma), .. } = &link.config {
                let Some(&channel) = drivers.get(&dma.channel) else {
                    continue;
                };
                let at = path("ipc")
                    .key("wired")
                    .index(index)
                    .key("config")
                    .key("dma")
                    .key("memory");
                let memory = ir.claim(
                    ResourceKey::Memory(at.to_string()),
                    ResourceInfo::SharedMemory(dma.memory),
                    declared(Owner::Core(core), at),
                );
                Some((channel, memory))
            } else {
                None
            };
            ir.0.functions.push(Function::Wired {
                core,
                link: Box::new(link.clone()),
                port,
                dma,
            });
        }
    }

    fn rx_route(&self, owner: VisibleCore, uart: &str, channel: &str) -> Result<bool, CfgError> {
        let (Some(map), Some(signals)) = (self.target.chipmap(owner)?, self.target.signals()?)
        else {
            return Ok(false);
        };
        let requests = signals.dma_requests_for(uart);
        Ok(requests
            .iter()
            .filter(|r| r.signal.as_deref() == Some("RX"))
            .any(|r| {
                if let Some(dma) = map.edma_channel(channel) {
                    // eDMA3 is fixed. eDMA4 and all EDMA5_n controllers have a mux.
                    let family = dma
                        .controller
                        .trim_start_matches('E')
                        .split('_')
                        .next()
                        .unwrap();
                    family == r.controller
                        && (family != "DMA3" || u16::from(dma.index) == r.request)
                } else {
                    map.peripheral(channel).is_some_and(|p| {
                        p.kind() == "dma_channel" && p.name.starts_with(&r.controller)
                    })
                }
            }))
    }

    pub(super) fn validate_wired(&self, report: &mut Report<'_>) -> Result<(), CfgError> {
        let mut names: BTreeSet<_> = self
            .config
            .ipc
            .channels
            .iter()
            .map(|c| c.name.to_ascii_uppercase())
            .collect();
        let mut used = BTreeSet::new();
        for (index, link) in self.config.ipc.wired.iter().enumerate() {
            let at = path("ipc").key("wired").index(index);
            let mut reject = |field: ManifestPath, message: &str| {
                report(CfgError::Manifest(message.into()), field, None)
            };
            if !pins::identifier(&link.name) || !names.insert(link.name.to_ascii_uppercase()) {
                reject(
                    at.clone().key("name"),
                    "invalid or duplicate IPC channel name",
                )?;
            }
            for (key, ty) in [("tx", &link.tx), ("rx", &link.rx)] {
                if !pins::identifier(ty) {
                    reject(
                        at.clone().key(key),
                        "expected a shared message type identifier",
                    )?;
                }
            }
            if usize::from(link.mtu) < consortium_core::ipc::hello::LEN {
                reject(
                    at.clone().key("mtu"),
                    "wired MTU must fit the 16-byte hello",
                )?;
            }
            let port = at.clone().key("peripheral");
            let Some(driver) = self.config.peripheral.get(&link.peripheral) else {
                reject(port, "wired peripheral must have a peripheral assignment")?;
                continue;
            };
            let owner = driver.owner;
            let map = self.target.chipmap(owner).ok().flatten();
            let kind = map
                .and_then(|m| m.peripheral(&link.peripheral))
                .map(|p| p.kind());
            if !matches!(owner, VisibleCore::Mcore(_))
                || !driver.device.is_empty()
                || !used.insert(&link.peripheral)
            {
                reject(
                    port.clone(),
                    "wired IPC requires a dedicated MCU peripheral",
                )?;
            }
            if !["tx", "rx"].iter().all(|pin| driver.pin.contains_key(*pin)) {
                reject(port.clone(), "wired IPC requires TX and RX pin assignments")?;
            }
            let cfg = at.key("config");
            match &link.config {
                WiredConfig::Can {
                    tx_id,
                    rx_id,
                    extended,
                    bitrate,
                    data_bitrate,
                } => {
                    if !matches!(kind, Some("can" | "fdcan")) {
                        reject(port, "expected a CAN controller")?;
                    }
                    let limit = if *extended { 0x1fff_ffff } else { 0x7ff };
                    for (key, id) in [("tx_id", tx_id), ("rx_id", rx_id)] {
                        if *id > limit {
                            reject(
                                cfg.clone().key(key),
                                "CAN identifier exceeds the selected frame format",
                            )?;
                        }
                    }
                    if tx_id == rx_id {
                        reject(
                            cfg.clone().key("rx_id"),
                            "CAN transmit and receive identifiers must differ",
                        )?;
                    }
                    if *bitrate == 0 || *data_bitrate == Some(0) {
                        reject(cfg, "CAN bit rates must be positive")?;
                    }
                }
                WiredConfig::Uart {
                    baud, rts_cts, dma, ..
                } => {
                    if !matches!(kind, Some("lpuart" | "usart")) {
                        reject(port, "expected a UART peripheral")?;
                    }
                    if *baud == 0 {
                        reject(cfg.clone().key("baud"), "UART baud rate must be positive")?;
                    }
                    let pins = if kind == Some("usart") {
                        ["rts", "cts"]
                    } else {
                        ["rts_b", "cts_b"]
                    };
                    if *rts_cts && !pins.iter().all(|p| driver.pin.contains_key(*p)) {
                        reject(
                            cfg.clone().key("rts_cts"),
                            "RTS/CTS requires both flow-control pins",
                        )?;
                    }
                    if let Some(dma) = dma {
                        let at = cfg.key("dma");
                        if !self
                            .config
                            .peripheral
                            .get(&dma.channel)
                            .is_some_and(|d| d.owner == owner)
                            || !used.insert(&dma.channel)
                        {
                            reject(
                                at.clone().key("channel"),
                                "expected a dedicated DMA channel on the UART's core",
                            )?;
                        } else if !self.rx_route(owner, &link.peripheral, &dma.channel)? {
                            reject(
                                at.clone().key("channel"),
                                "DMA channel cannot route this UART receive request",
                            )?;
                        }
                        if !(64..=16384).contains(&dma.memory.length)
                            || !self.target.database.memory.regions.iter().any(|r| {
                                r.r#type == consortium_data::database::MemoryRegionType::Sram
                                    && r.contains(dma.memory.base, dma.memory.length)
                            })
                        {
                            reject(
                                at.key("memory"),
                                "UART DMA needs 64 to 16384 bytes of dedicated SRAM",
                            )?;
                        }
                    }
                }
            }
        }
        Ok(())
    }
}
