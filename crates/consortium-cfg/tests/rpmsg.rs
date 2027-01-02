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

//! Snapshot whole generated items through the same prettyplease renderer as csti.
use consortium_cfg::{
    compile_with_diagnostics,
    emit::{bsp, rust},
    render,
};
use consortium_data::config::VisibleCore;
use quote::quote;
use std::path::Path;
use syn::Item;

fn snapshot(name: &str, tokens: proc_macro2::TokenStream, keep: impl Fn(&Item) -> bool) {
    let file = syn::parse2::<syn::File>(tokens).unwrap();
    let items = file.items.iter().filter(|item| keep(item));
    let code = render(quote! {#(#items)*}).unwrap();
    assert!(!code.is_empty());
    insta::with_settings!({snapshot_path => "snapshots/rpmsg", prepend_module_to_snapshot => false}, {
        insta::assert_snapshot!(name, code);
    });
}

fn rpmsg_manifest(chip: &str, core: &str, block: &str, foreign: &str) -> String {
    let mut src = format!(
        r#"[profile]
chip="{chip}"
shared="./shared"
deploy_root="/opt"
[endpoints]
"#
    );
    for party in ["linux", core] {
        if foreign != party {
            src.push_str(&format!("{party}='./{party}'\n"))
        }
    }
    src.push_str(&format!(
        r#"[remoteproc.{core}]
index=2
[[ipc.channel]]
name="sensor"
pattern="rpmsg"
doorbell="{block}"
primary="linux"
secondary="{core}"
mtu=495
party.linux={{type="Command", foreign={}}}
party.{core}={{type="Reading", foreign={}}}
"#,
        foreign == "linux",
        foreign == core
    ));
    if foreign == core {
        src.push_str("config.service='vendor'\n")
    }
    src
}

#[test]
fn rpmsg_generated_roles() {
    for (chip, core, block) in [
        ("mimx9352xvv", "cm33", "mu1"),
        ("mimx9596xvt", "cm7", "mu7"),
        ("stm32mp257fak3", "cm33", "ipcc1"),
    ] {
        for foreign in ["none", "linux", core] {
            let src = rpmsg_manifest(chip, core, block, foreign);
            let frozen = compile_with_diagnostics(&src, Path::new("Consortium.toml")).unwrap();
            let a = frozen.analyses().unwrap();
            assert!(a.linux.uio.devices.is_empty());
            let kernel = bsp::kernel_fragment(&frozen).unwrap().render();
            for key in [
                "CONFIG_REMOTEPROC",
                "CONFIG_RPMSG_VIRTIO",
                "CONFIG_RPMSG_CHAR",
                if block == "ipcc1" {
                    "CONFIG_STM32_IPCC"
                } else {
                    "CONFIG_IMX_MBOX"
                },
            ] {
                assert!(kernel.contains(key), "{kernel}")
            }

            let remote = core.parse().unwrap();
            for side in [VisibleCore::Ap, remote] {
                if (side == remote && foreign == core)
                    || (side == VisibleCore::Ap && foreign == "linux")
                {
                    continue;
                }
                let tokens = rust::initialize(a, side, &syn::parse_quote!(::shared));
                let rust = render(tokens.clone()).unwrap();
                assert!(rust.contains("channels::SENSOR"));
                if side == remote {
                    if block == "mu1" {
                        assert!(rust.contains("rpmsg_table_veneers!"));
                        assert!(rust.contains("0xa4000000") && rust.contains("0xa4020000"));
                        assert!(!rust.contains("rsc_table::rpmsg()"));
                    }
                    assert!(rust.contains("__CONSORTIUM_RPMSG.service_interrupt()"));
                    if foreign == "none" {
                        snapshot(&format!("{block}_bus"), tokens.clone(), |item| match item {
                            Item::Type(t) => t.ident == "__RpmsgHw",
                            Item::Static(s) => s.ident == "__CONSORTIUM_RPMSG",
                            Item::Fn(f) => f.sig.ident == "__rpmsg_device" || f.sig.ident == "init",
                            Item::Mod(m) => m.ident == "__consortium_vectors",
                            _ => false,
                        });
                    }
                }
                // The logical endpoints are independent of the physical mailbox.
                if block == "mu1" {
                    let peer = if foreign == "none" {
                        "paired"
                    } else {
                        "foreign"
                    };
                    snapshot(&format!("{side}_{peer}"), tokens, |item| match item {
                        Item::Impl(i) => i.trait_.as_ref().is_some_and(|(path, _)| {
                            path.segments.last().is_some_and(|s| s.ident == "Instance")
                        }),
                        Item::Macro(m) => m
                            .mac
                            .path
                            .segments
                            .last()
                            .is_some_and(|s| s.ident == "impl_endpoint"),
                        _ => false,
                    });
                }
            }
        }
    }
}

#[test]
fn rpmsg_debug_backend() {
    let src = rpmsg_manifest("mimx9352xvv", "cm33", "mu1", "none");
    let debug = "[dbg.cm33]\nbackend='rpmsg'\nlink='sensor'\nmtu=255\n";
    for mode in ["auto", "interface"] {
        let frozen = compile_with_diagnostics(
            &format!("{src}[dbg]\nmode='{mode}'\n{debug}"),
            Path::new("Consortium.toml"),
        )
        .unwrap();
        let a = frozen.analyses().unwrap();
        assert!(a.linux.uio.devices.is_empty());
        for side in [VisibleCore::Ap, "cm33".parse().unwrap()] {
            let tokens = rust::initialize(a, side, &syn::parse_quote!(::shared));
            let code = render(tokens.clone()).unwrap();
            assert!(!code.contains("DbgRingSpec"));
            let name = if side == VisibleCore::Ap {
                assert_eq!(code.contains("Console::spawn"), mode == "auto");
                format!("debug_{mode}")
            } else {
                assert_eq!(
                    code.matches("__CONSORTIUM_RPMSG.service_interrupt()")
                        .count(),
                    1
                );
                if mode == "interface" {
                    continue;
                }
                "debug_firmware".to_owned()
            };
            snapshot(&name, tokens, |item| match item {
                Item::Struct(s) => s.ident == "Peripherals",
                Item::Fn(f) => f.sig.ident == "init" || f.sig.ident == "__consortium_drain",
                Item::Type(t) => t.ident == "__DebugQueue",
                Item::Static(s) => s.ident == "__DEBUG_QUEUE",
                _ => false,
            });
        }
    }
    for bad in [
        debug.replace("sensor", "missing"),
        debug.replace("cm33", "cm7"),
        debug.replace("link='sensor'", ""),
        debug.replace("255", "256"),
        debug.replace("255", "0"),
        format!("{debug}address=53"),
        format!("{debug}address=1024"),
        format!("{debug}memory={{base=0,length=4096}}"),
        format!("config.address=256\n{debug}address=256"),
        debug.replace("rpmsg", "memory"),
    ] {
        assert!(
            compile_with_diagnostics(&format!("{src}{bad}"), Path::new("Consortium.toml")).is_err(),
            "{bad}"
        );
    }
    for foreign in ["linux", "cm33"] {
        let src = rpmsg_manifest("mimx9352xvv", "cm33", "mu1", foreign);
        assert!(
            compile_with_diagnostics(&format!("{src}{debug}"), Path::new("Consortium.toml"))
                .is_err()
        );
    }
}
