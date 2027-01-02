//! Links the secure stage with the table `consortium-cfg` generates for its
//! i.MX 93 fixture manifest, and one non-secure caller of every entry point.

#![no_std]
#![no_main]

use consortium_pmi_cmse::Cmse;

consortium_pmi_cmse::stage! {
    breadcrumbs: 0x2048_4000,
    reset: [
        policy: [[0x5428_0024, 0xffff_ffff, 0x0000_0044]],
        close: [
            [0x5428_0780, 0x0008_0000, 0x0000_0000],
            [0x5428_2780, 0x0000_0008, 0x0000_0000],
            [0x5428_3580, 0x0000_0008, 0x0000_0000],
        ],
        grants: [
            [0x5428_0460, 0x00f0_0000, 0x0090_0000],
            [0x5428_2440, 0x8888_8800, 0x8888_8800],
            [0x5428_2580, 0x8888_8000, 0x8888_8000],
        ],
        sau: [
            [0xe000_edd0, 0x0000_0003, 0x0000_0000],
            [0xe000_edd8, 0xffff_ffff, 0x0000_0000],
            [0xe000_eddc, 0xffff_ffff, 0x0ffe_2000],
            [0xe000_ede0, 0xffff_ffff, 0x0fff_ffe1],
            [0xe000_edd8, 0xffff_ffff, 0x0000_0001],
            [0xe000_eddc, 0xffff_ffff, 0x0ffe_1fe0],
            [0xe000_ede0, 0xffff_ffff, 0x0ffe_1fe3],
            [0xe000_edd0, 0x0000_0003, 0x0000_0001],
        ],
        core: [
            [0xe000_ed8c, 0x0000_0c00, 0x0000_0c00],
            [0xe000_ed24, 0x0008_0000, 0x0008_0000],
        ],
        ocram: [[0x5902_6440, 0x0000_0888, 0x0000_0888]],
    ],
    clocks: [
        { lpcg: 0x8500, grant: [0x5247_0460, 0x0008_0000, 0x0008_0000] },
        { lpcg: 0x8500, grant: [0x5428_0450, 0x0000_8000, 0x0000_8000] },
        { lpcg: 0x8a00, root: 0x300, grant: [0x5428_0454, 0x8000_0000, 0x8000_0000] },
    ],
    pads: [
        { pad: 0x98, mux: 0x12, daisy: 0x03cc_0000, ctl: 0, ctl_offset: 0x248, ctl_mask: 0,
          gpio: [0, 0, 0] },
        { pad: 0x10, mux: 0x10, daisy: 0, ctl: 0, ctl_offset: 0x1c0, ctl_mask: 0,
          gpio: [0x5381_0010, 1, 1] },
    ],
}

#[unsafe(no_mangle)]
extern "C" fn ns_main() -> ! {
    use consortium_hal::claim::{ClaimBackend, ClockKey};
    // SAFETY: The stage hands over to this function in non-secure state.
    let mut cmse = unsafe { Cmse::new() };
    let _ = cmse.version();
    let _ = cmse.clock_enable(ClockKey(0x8a00));
    let _ = cmse.clock_disable(ClockKey(0x8a00));
    // SAFETY: The fixture never runs; the call only has to link.
    let _ = unsafe {
        consortium_hal::pinctrl::PadApplier::apply(
            &mut cmse,
            consortium_hal::pinctrl::PadId {
                name: "GPIO_IO00",
                bank: None,
            },
            consortium_hal::pinctrl::Mux::Iomuxc {
                mux: 0x10,
                mode: 0,
                input: None,
                config: 0x1c0,
                sion: true,
            },
            &[],
        )
    };
    loop {
        core::hint::spin_loop();
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    loop {
        core::hint::spin_loop();
    }
}
