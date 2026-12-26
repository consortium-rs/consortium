// SPDX-License-Identifier: Apache-2.0
use consortium_cfg::{compile_with_diagnostics, emit::rust, render};
use consortium_data::config::VisibleCore;
use std::path::Path;

const IMX: &str = include_str!("../../../examples/melt-pot/imx93/Consortium.wired.toml");
const STM: &str = include_str!("../../../examples/melt-pot/stm32mp25/Consortium.wired.toml");

fn normalized_imx() -> String {
    IMX.lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect::<Vec<_>>()
        .join("\n")
}

fn generate(src: &str) -> String {
    let frozen = compile_with_diagnostics(src, Path::new("Consortium.toml")).unwrap();
    let a = frozen.analyses().unwrap();
    let code = |core| render(rust::initialize(a, core, &syn::parse_quote!(::shared))).unwrap();
    let linux = code(VisibleCore::Ap);
    assert!(!linux.contains("SERIAL") && !linux.contains("BUS"));
    code("cm33".parse().unwrap())
}

#[test]
fn dedicated_links_coexist_with_memory() {
    for (src, uart, can, dma, constructor) in [
        (IMX, "LPUART2", "CAN1", "DMA3_CH19", "Can::new_fd"),
        (STM, "USART6", "FDCAN1", "HPDMA3_Channel0", "Can::new("),
    ] {
        let code = generate(src);
        for token in [
            "channels::SENSOR",
            "channels::SERIAL",
            "channels::BUS",
            if src == STM {
                "Uart::new_with_rtscts"
            } else {
                "Uart::new("
            },
            "into_ring_buffered",
            "CanTransport::new_filtered",
            constructor,
            "Self::FINGERPRINT",
        ] {
            assert!(code.contains(token), "missing {token}");
        }
        assert_eq!(code.contains("DmaNode::new"), src == STM);
        for singleton in [uart, can, dma] {
            assert!(!code.contains(&format!("pub {singleton}:")));
        }
        assert!(!code.contains("_RTS_CTS:"));
    }
}

#[test]
fn wired_only_needs_no_mailbox() {
    let (head, _) = IMX.split_once("[dbg]").unwrap();
    let (_, tail) = IMX.split_once("[clock.lpuart2]").unwrap();
    let src = format!("{head}[clock.lpuart2]{tail}");
    let frozen = compile_with_diagnostics(&src, Path::new("Consortium.toml")).unwrap();
    assert!(frozen.analyses().unwrap().linux.uio.devices.is_empty());
    let code = generate(&src);
    assert!(code.contains("channels::SERIAL") && code.contains("channels::BUS"));
    assert!(!code.contains("impl_channel!"));
}

#[test]
fn interrupt_uart_and_extended_can() {
    let src = normalized_imx()
        .lines()
        .filter(|l| !l.starts_with("dma.") && !l.starts_with("rts_cts"))
        .collect::<Vec<_>>()
        .join("\n");
    let code = generate(&src.replace("rx_id = 0x221", "extended = true\nrx_id = 0x1fff_ffff"));
    assert!(code.contains("Uart::new(") && code.contains("ExtendedId::new"));
    assert!(!code.contains("into_ring_buffered"));
    assert!(code.contains("pub DMA3_CH19:"));
}

#[test]
fn invalid_wiring_reports_manifest_locations() {
    for (old, new, message) in [
        ("rx_id = 0x221", "rx_id = 0x220", "must differ"),
        ("rx_id = 0x221", "rx_id = 0x800", "identifier exceeds"),
        ("name = \"bus\"", "name = \"SENSOR\"", "duplicate IPC"),
        (
            "peripheral = \"can1\"",
            "peripheral = \"lpuart2\"",
            "dedicated MCU",
        ),
        (
            "dma.channel = \"dma3_ch19\"",
            "dma.channel = \"missing\"",
            "dedicated DMA",
        ),
        ("0x00488000", "0x00480000", "overlap"),
        ("0x00488000", "0x00486000", "different owners"),
        (
            "baud = 115_200",
            "baud = 115_200\nrts_cts = true",
            "flow-control",
        ),
        ("dma3_ch19", "dma3_ch18", "cannot route"),
        ("mtu = 128", "mtu = 8", "16-byte hello"),
        ("baud = 115_200", "baud = 0", "positive"),
    ] {
        let src = normalized_imx().replace(old, new);
        let error = compile_with_diagnostics(&src, Path::new("Consortium.toml"))
            .expect_err("invalid link")
            .to_string();
        assert!(
            error.contains(message) && error.contains("Consortium.toml:"),
            "{error}"
        );
    }
}
