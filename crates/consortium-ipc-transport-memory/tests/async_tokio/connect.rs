use crate::common::doorbell::HostDoorbell;
use consortium_core::UncachedRegion;
use consortium_core::ipc::{Chan, Connect, RecvTransport, SendTransport};
use consortium_ipc_transport_memory::{
    DescriptorLayout, Primary, Secondary, SharedMemoryTransport, get_state,
};

const MTU: usize = 64;
const REGION_LEN: usize = 0x800;

/// Bring-up code that knows only the trait.
///
/// This is the point of [`Connect`]: one call site drives either end of the
/// link, with the protocol role chosen by the transport's `Side` rather than by
/// a branch here. Both sides of the tests below go through this function.
async fn bring_up<T: Connect>(transport: &mut T, params: T::Params) -> Result<(), T::Error> {
    transport.connect(params).await
}

/// Primary and secondary handshake over one shared region, then exchange a
/// message across the descriptor the handshake itself built.
///
/// Unlike the other transport tests, nothing here hand-writes a descriptor: the
/// channel table under test is the one `connect` published and validated.
#[test]
fn connect_builds_a_usable_link_from_both_sides() {
    let mut backing = vec![0u8; REGION_LEN].into_boxed_slice();
    let base_addr = backing.as_mut_ptr() as usize;

    let (a_doorbell, m_doorbell) = HostDoorbell::pair();

    std::thread::scope(|scope| {
        let a_thread = scope.spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .build()
                .expect("create A-side runtime");

            rt.block_on(async move {
                let base = base_addr as *mut u8;
                let ch_tx = unsafe { Chan::new_unchecked(0) };
                let ch_rx = unsafe { Chan::new_unchecked(1) };
                let region = unsafe { UncachedRegion::new(base, REGION_LEN) };
                let mut transport = unsafe {
                    SharedMemoryTransport::<Primary, _, _>::new(ch_tx, ch_rx, a_doorbell, region)
                };

                // The channel table does not exist yet, so no size is knowable.
                assert_eq!(transport.max_send_size(), 0);
                assert_eq!(transport.max_recv_size(), 0);

                bring_up(&mut transport, DescriptorLayout::new(2, MTU))
                    .await
                    .expect("primary connect");

                assert_eq!(transport.max_send_size(), MTU);
                assert_eq!(transport.max_recv_size(), MTU);

                transport.send(b"ping").await.expect("A sends ping");
                let mut buf = [0u8; MTU];
                let n = transport.recv(&mut buf).await.expect("A receives pong");
                assert_eq!(&buf[..n], b"pong");
            });
        });

        let m_thread = scope.spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .build()
                .expect("create M-side runtime");

            rt.block_on(async move {
                let base = base_addr as *mut u8;
                let ch_rx = unsafe { Chan::new_unchecked(0) };
                let ch_tx = unsafe { Chan::new_unchecked(1) };
                let region = unsafe { UncachedRegion::new(base, REGION_LEN) };
                let mut transport = unsafe {
                    SharedMemoryTransport::<Secondary, _, _>::new(ch_tx, ch_rx, m_doorbell, region)
                };

                // Same call as the primary above; the `Side` picks the role.
                bring_up(&mut transport, DescriptorLayout::new(2, MTU))
                    .await
                    .expect("secondary connect");

                assert_eq!(transport.max_send_size(), MTU);
                assert_eq!(transport.max_recv_size(), MTU);

                let mut buf = [0u8; MTU];
                let n = transport.recv(&mut buf).await.expect("M receives ping");
                assert_eq!(&buf[..n], b"ping");
                transport.send(b"pong").await.expect("M sends pong");
            });
        });

        a_thread.join().expect("A-side thread");
        m_thread.join().expect("M-side thread");
    });

    assert_eq!(
        unsafe { get_state(backing.as_ptr()) },
        consortium_ipc_transport_memory::DescState::Ready
    );
}

/// A secondary expecting a different channel count refuses the link, and the
/// failure arrives as the transport's own error type.
///
/// The descriptor is pre-published here rather than handshaken, so the
/// secondary's readiness gate passes immediately and no peer thread is needed.
#[test]
fn connect_secondary_rejects_a_mismatched_channel_count() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("create runtime");
    rt.block_on(secondary_rejects_mismatched_channel_count());
}

async fn secondary_rejects_mismatched_channel_count() {
    let mut backing = vec![0u8; REGION_LEN].into_boxed_slice();
    let base = backing.as_mut_ptr();
    crate::transport_support::init_two_channel_descriptor(base);

    let (_a_doorbell, m_doorbell) = HostDoorbell::pair();
    let ch_rx = unsafe { Chan::new_unchecked(0) };
    let ch_tx = unsafe { Chan::new_unchecked(1) };
    let region = unsafe { UncachedRegion::new(base, REGION_LEN) };
    let mut transport =
        unsafe { SharedMemoryTransport::<Secondary, _, _>::new(ch_tx, ch_rx, m_doorbell, region) };

    let err = bring_up(&mut transport, DescriptorLayout::new(4, MTU))
        .await
        .expect_err("secondary should reject a 2-channel descriptor");

    assert!(
        matches!(
            err,
            consortium_ipc_transport_memory::Error::Descriptor(
                consortium_ipc_transport_memory::DescriptorError::InvalidChannelCount {
                    expected: 4,
                    actual: 2,
                }
            )
        ),
        "unexpected error: {err:?}"
    );
    // A refused handshake leaves the transport with no usable MTU.
    assert_eq!(transport.max_send_size(), 0);
}

#[tokio::test]
async fn restart_and_reconnect() {
    let (a, b) = HostDoorbell::pair();
    tokio::time::timeout(
        std::time::Duration::from_secs(2),
        crate::sessions::exercise(a, b),
    )
    .await
    .unwrap();
}

#[test]
fn unsplit_rejects_different_windows() {
    use consortium_core::ipc::Split;
    let mut a = [0u32; 128];
    let mut b = [0u32; 128];
    let (x, y) = HostDoorbell::pair();
    let build = |base, db| unsafe {
        SharedMemoryTransport::<Primary, _, _>::new(
            Chan::new_unchecked(0),
            Chan::new_unchecked(1),
            db,
            UncachedRegion::new(base, 512),
        )
    };
    let (tx, _) = build(a.as_mut_ptr().cast(), x).split();
    let (_, rx) = build(b.as_mut_ptr().cast(), y).split();
    assert!(matches!(
        SharedMemoryTransport::unsplit(tx, rx),
        Err(consortium_ipc_transport_memory::Error::MismatchedHalves)
    ));
}

/// Finish the primary synchronously inside the secondary's ACK, before it
/// can check CONFIRM or register a second wait.
#[tokio::test]
async fn fast_confirmation_leaves_the_first_command_line_free() {
    use consortium_core::ipc::Doorbell;
    use futures::{FutureExt, poll};
    use std::sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    };

    struct LatchedBell<'a, F> {
        pending: &'a [AtomicBool; 2],
        on_ring: F,
    }

    impl<F: Fn() + Sync> Doorbell for LatchedBell<'_, F> {
        type Error = std::io::Error;

        fn ring(&self, ch: Chan) -> Result<(), Self::Error> {
            if self.pending[ch.id() as usize].swap(true, Ordering::Release) {
                return Err(std::io::ErrorKind::WouldBlock.into());
            }
            (self.on_ring)();
            Ok(())
        }

        async fn wait(&self, ch: Chan) -> Result<Chan, Self::Error> {
            while !self.pending[ch.id() as usize].swap(false, Ordering::Acquire) {
                tokio::task::yield_now().await;
            }
            Ok(ch)
        }
    }

    let mut backing = [0u32; REGION_LEN / 4];
    let region = unsafe { UncachedRegion::new(backing.as_mut_ptr().cast(), REGION_LEN) };
    let pending = &[AtomicBool::new(false), AtomicBool::new(false)];
    let (tx, rx) = unsafe { (Chan::new_unchecked(0), Chan::new_unchecked(1)) };
    let bell = LatchedBell {
        pending,
        on_ring: || {},
    };
    let mut primary =
        unsafe { SharedMemoryTransport::<Primary, _, _>::new(tx, rx, bell, region.clone()) };
    let layout = DescriptorLayout::new(2, MTU);
    {
        let p = Mutex::new(Box::pin(primary.connect(layout)));
        let bell = LatchedBell {
            pending,
            on_ring: || {
                assert!(matches!(
                    p.lock().unwrap().as_mut().now_or_never(),
                    Some(Ok(()))
                ));
            },
        };
        let mut secondary =
            unsafe { SharedMemoryTransport::<Secondary, _, _>::new(rx, tx, bell, region) };
        let mut s = core::pin::pin!(secondary.connect(layout));
        assert!(poll!(&mut s).is_pending());
        assert!(p.lock().unwrap().as_mut().now_or_never().is_none());
        assert!(matches!(s.now_or_never(), Some(Ok(()))));
    }
    assert!(!pending[0].load(Ordering::Acquire));
    assert!(!pending[1].load(Ordering::Acquire));
    assert!(primary.send(b"ping").await.is_ok());
}
