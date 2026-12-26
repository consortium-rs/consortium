//! Drive the same boot and restart interleavings with host and firmware-style bells.
use consortium_core::{
    CachedRegion,
    ipc::{
        Chan, Connect, Doorbell, Primary, RecvTransport, Secondary, SendTransport, Split, TryError,
        TryRecvTransport,
    },
};
use consortium_ipc_memory::{DescriptorError, DescriptorLayout, Error, SharedMemoryTransport};
use futures::{pin_mut, poll};

pub async fn exercise<D: Doorbell + Clone + Send + core::fmt::Debug>(a: D, b: D)
where
    D::Error: core::fmt::Debug,
{
    #[repr(align(64))]
    struct Window([u8; 1024]);
    let mut window = Window([0; 1024]);
    let base = window.0.as_mut_ptr();
    let layout = DescriptorLayout::new(2, 64).with_fingerprint(123);
    let (tx, rx) = unsafe { (Chan::new_unchecked(0), Chan::new_unchecked(1)) };
    let region = unsafe { CachedRegion::new(base, 1024) };
    let mut primary =
        unsafe { SharedMemoryTransport::<Primary, _, _>::new(tx, rx, a, region.clone()) };
    let mut secondary = unsafe { SharedMemoryTransport::<Secondary, _, _>::new(rx, tx, b, region) };
    // Lose the echo while the secondary waits for confirmation. On the
    // firmware path both primary publications use nonce 1. Bound the polls
    // so a missed retry fails the test instead of hanging the executor.
    {
        let s = secondary.connect(layout);
        pin_mut!(s);
        {
            let p = primary.connect(layout);
            pin_mut!(p);
            assert!(poll!(&mut p).is_pending());
            assert!(poll!(&mut s).is_pending());
        }
        // SAFETY: both futures are idle and the test owns the whole mapping.
        unsafe { base.write_bytes(0, 1024) };
        let reconnect = async { futures::join!(primary.connect(layout), s) };
        pin_mut!(reconnect);
        let mut completed = false;
        for _ in 0..8 {
            if let core::task::Poll::Ready((p, s)) = poll!(&mut reconnect) {
                p.unwrap();
                s.unwrap();
                completed = true;
                break;
            }
        }
        assert!(completed, "secondary did not restore its erased echo");
    }
    // A pending edge cannot stand in for the secondary's echo.
    secondary.doorbell().ring(rx).unwrap();
    {
        let p = primary.connect(layout);
        pin_mut!(p);
        assert!(poll!(&mut p).is_pending());
        let (p, s) = futures::join!(p, secondary.connect(layout));
        p.unwrap();
        s.unwrap();
    }
    primary.send(b"stale").await.unwrap();
    let (sender, mut receiver) = secondary.split();
    {
        let p = primary.connect(layout);
        pin_mut!(p);
        assert!(poll!(&mut p).is_pending());
        assert!(matches!(
            receiver.recv(&mut [0; 64]).await,
            Err(Error::PeerRestarted)
        ));
        secondary = SharedMemoryTransport::unsplit(sender, receiver).unwrap();
        let (p, s) = futures::join!(p, secondary.connect(layout));
        p.unwrap();
        s.unwrap();
    }
    assert!(matches!(
        secondary.try_recv(&mut [0; 64]),
        Err(TryError::WouldBlock)
    ));
    // Secondary boots first into a stale but valid publication. Even an
    // intervening UIO zero and another abandoned primary must be recoverable.
    {
        let s = secondary.connect(layout);
        pin_mut!(s);
        assert!(poll!(&mut s).is_pending());
        assert!(matches!(
            primary.recv(&mut [0; 64]).await,
            Err(Error::PeerRestarted)
        ));
        unsafe { base.write_bytes(0, 1024) };
        {
            let p = primary.connect(layout);
            pin_mut!(p);
            assert!(poll!(&mut p).is_pending());
            assert!(poll!(&mut s).is_pending());
        }
        let (p, s) = futures::join!(primary.connect(layout), s);
        p.unwrap();
        s.unwrap();
    }
    secondary.send(b"fresh").await.unwrap();
    let mut buf = [0; 64];
    assert_eq!(primary.recv(&mut buf).await.unwrap(), 5);
    assert_eq!(&buf[..5], b"fresh");
    {
        let p = primary.connect(layout);
        pin_mut!(p);
        assert!(poll!(&mut p).is_pending());
        assert!(matches!(
            secondary.connect(layout.with_fingerprint(456)).await,
            Err(Error::Descriptor(DescriptorError::SchemaMismatch {
                expected: 456,
                actual: 123
            }))
        ));
        assert!(matches!(
            p.await,
            Err(Error::Descriptor(DescriptorError::SchemaMismatch {
                expected: 123,
                actual: 456
            }))
        ));
    }
    unsafe { base.add(4).write_volatile(1) };
    assert!(matches!(
        secondary.connect(layout).await,
        Err(Error::Descriptor(DescriptorError::Header(_)))
    ));
}
