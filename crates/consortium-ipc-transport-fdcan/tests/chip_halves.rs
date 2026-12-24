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

//! Both chip HALs' async CAN halves implement the kernel's frame-link seam
//! themselves, so they reach the transport with no adapter. Under the default
//! `std` feature this also proves their futures are `Send`, since `MaybeSend`
//! requires it there.

use consortium_core::ipc::{RecvTransport, SendTransport};
use consortium_hal_imx9::mode::Async;
use consortium_ipc_transport_fdcan::FdcanTransport;

fn assert_transport<T: SendTransport + RecvTransport>() {}

#[test]
fn imx9_halves_fit_the_transport() {
    use consortium_hal_imx9::can::{CanRx, CanTx};
    assert_transport::<FdcanTransport<CanTx<'static, Async>, CanRx<'static, Async>>>();
    assert_transport::<FdcanTransport<CanTx<'static, Async, 64>, CanRx<'static, Async, 64>>>();
    assert_eq!(
        <CanTx<'static, Async, 64> as consortium_ipc_transport_fdcan::CanTx>::MAX_PAYLOAD,
        64
    );
}

#[test]
fn stm32mp2_halves_fit_the_transport() {
    use consortium_hal_stm32mp2::can::{CanRx, CanTx};
    assert_transport::<FdcanTransport<CanTx<'static, Async>, CanRx<'static, Async>>>();
    assert_transport::<FdcanTransport<CanTx<'static, Async, 64>, CanRx<'static, Async, 64>>>();
    assert_eq!(
        <CanTx<'static, Async, 64> as consortium_ipc_transport_fdcan::CanTx>::MAX_PAYLOAD,
        64
    );
}

#[test]
fn filtered_constructor_passes_the_receive_id_to_the_controller() {
    use consortium_core::ipc::Chan;
    use consortium_hal::bus::can::{CanErrorType, CanRx, CanTx, Filters, Frame};
    use consortium_ipc_transport_fdcan::{Error, rx_buf_len};
    use embedded_can::StandardId;

    struct Controller;

    impl CanErrorType for Controller {
        type Error = core::convert::Infallible;
    }

    impl CanTx for Controller {
        type Frame = Frame;

        async fn transmit(&mut self, _: &Frame) -> Result<(), Self::Error> {
            unreachable!("the factory returns a setup error")
        }
    }

    impl CanRx for Controller {
        type Frame = Frame;

        async fn receive(&mut self) -> Result<Frame, Self::Error> {
            unreachable!("the factory returns a setup error")
        }
    }

    type Transport = FdcanTransport<Controller, Controller>;
    let tx_id = StandardId::new(0x101).unwrap().into();
    let rx_id = StandardId::new(0x102).unwrap().into();
    let buf = Box::leak(Box::new([0; rx_buf_len(64)]));
    // SAFETY: this transport uses Chan only as a diagnostic label.
    let chan = unsafe { Chan::new_unchecked(0) };
    let result = Transport::new_filtered(chan, tx_id, rx_id, buf, 64, |filters| {
        assert_eq!(filters, Filters::exact(rx_id));
        Err("controller setup")
    });
    assert!(matches!(result, Err(Error::Can("controller setup"))));
}
