use crate::common::doorbell::HostDoorbell;
use crate::transport_support::{MTU, REGION_LEN, init_two_channel_descriptor};
use consortium_core::UncachedRegion;
use consortium_core::ipc::{
    Chan, Connect, RecvTransport, SendTransport, Split, TryError, TrySendTransport,
};
use consortium_core::wait::yield_now;
use consortium_ipc_memory::{DescriptorLayout, Error, Primary, Secondary, SharedMemoryTransport};
use std::time::Duration;

/// End-to-end ping/pong over the shared-memory transport.
///
/// Both cores are modelled over a *single* shared descriptor and shared slot
/// region — the same memory the real A-core and M-core would map. On real
/// firmware each core's TX/RX perspective is fixed by the build target; here both
/// threads run under `std`, so each transport selects its [`Side`] explicitly to
/// emulate the per-core direction interpretation. Neither side touches the shared
/// memory directly: both drive a real [`SharedMemoryTransport`].
#[test]
fn shared_memory_transport_round_trips_over_one_shared_descriptor() {
    let mut backing = vec![0u8; REGION_LEN].into_boxed_slice();
    let base_addr = backing.as_mut_ptr() as usize;
    init_two_channel_descriptor(base_addr as *mut u8);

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

                let mut buf = [0u8; MTU];
                let n = transport.recv(&mut buf).await.expect("M receives ping");
                assert_eq!(&buf[..n], b"ping");

                transport.send(b"pong").await.expect("M sends pong");
            });
        });

        a_thread.join().expect("A-side thread completes");
        m_thread.join().expect("M-side thread completes");
    });
}

async fn send_when_free(tx: &mut impl TrySendTransport, frame: &[u8]) {
    loop {
        match tx.try_send(frame) {
            Ok(()) => return,
            Err(TryError::WouldBlock) => yield_now().await,
            Err(TryError::Fail(_)) => panic!("send failed"),
        }
    }
}

/// The board suite's load: full-size frames sent back to back while echoes return.
#[test]
fn echoes_back_to_back_full_size_frames() {
    const LOAD_MTU: usize = 495;
    const WINDOW: usize = 16384;
    const FRAMES: u64 = 20_000;
    let frame = |n: u64| {
        let mut frame = [n as u8; LOAD_MTU];
        frame[..8].copy_from_slice(&n.to_le_bytes());
        frame
    };
    let layout = DescriptorLayout::new(2, LOAD_MTU);
    let mut backing = vec![0u64; WINDOW / 8].into_boxed_slice();
    let base = backing.as_mut_ptr() as usize;
    let (a_doorbell, m_doorbell) = HostDoorbell::pair();

    std::thread::scope(|scope| {
        scope.spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap();
            rt.block_on(async move {
                let (tx, rx) = unsafe { (Chan::new_unchecked(1), Chan::new_unchecked(0)) };
                let region = unsafe { UncachedRegion::new(base as *mut u8, WINDOW) };
                let mut link = unsafe {
                    SharedMemoryTransport::<Secondary, _, _>::new(tx, rx, m_doorbell, region)
                };
                link.connect(layout).await.unwrap();
                let (mut tx, mut rx) = link.split();
                let mut buf = [0; LOAD_MTU + 1];
                for _ in 0..FRAMES {
                    let len = rx.recv(&mut buf).await.unwrap();
                    send_when_free(&mut tx, &buf[..len]).await;
                }
            });
        });

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        rt.block_on(async move {
            let (tx, rx) = unsafe { (Chan::new_unchecked(0), Chan::new_unchecked(1)) };
            let region = unsafe { UncachedRegion::new(base as *mut u8, WINDOW) };
            let mut link =
                unsafe { SharedMemoryTransport::<Primary, _, _>::new(tx, rx, a_doorbell, region) };
            link.connect(layout).await.unwrap();
            let (mut tx, mut rx) = link.split();
            let load = async {
                for n in 0..FRAMES {
                    send_when_free(&mut tx, &frame(n)).await;
                }
            };
            let echoes = async {
                let mut buf = [0; LOAD_MTU + 1];
                for n in 0..FRAMES {
                    let len = rx.recv(&mut buf).await.unwrap();
                    assert_eq!(&buf[..len], frame(n), "frame {n}");
                }
            };
            tokio::time::timeout(Duration::from_secs(60), async {
                tokio::join!(load, echoes);
            })
            .await
            .expect("load stalled");
        });
    });
}

/// `send` does not queue: an unread frame makes the next one fail.
#[tokio::test]
async fn send_reports_an_occupied_slot() {
    let mut backing = vec![0u64; REGION_LEN / 8 + 1].into_boxed_slice();
    let base = backing.as_mut_ptr().cast::<u8>();
    init_two_channel_descriptor(base);
    let (doorbell, _peer) = HostDoorbell::pair();
    let (tx, rx) = unsafe { (Chan::new_unchecked(0), Chan::new_unchecked(1)) };
    let region = unsafe { UncachedRegion::new(base, REGION_LEN) };
    let mut link = unsafe { SharedMemoryTransport::<Primary, _, _>::new(tx, rx, doorbell, region) };
    link.send(b"first").await.unwrap();
    assert!(matches!(link.send(b"second").await, Err(Error::NoChannel)));
}
