//! Building blocks for device handles over an exclusively owned bus, and the
//! frame-link seam ([`can`]) that wired transports take a controller through.

pub mod can;
pub mod i2c;
pub mod i3c;
pub mod spi;
pub mod uart;

/// A bus shared by device handles. Async operations wait for the bus.
/// Blocking operations report contention so they can also be used from an ISR.
pub type SharedBus<B> =
    embassy_sync::mutex::Mutex<embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex, B>;

/// A failure to execute a device operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceError<E> {
    /// Another device is using the bus.
    Busy,
    /// The I3C target has no bound dynamic address.
    UnassignedAddress,
    /// The device or its bus reported a transfer failure.
    Bus(E),
}
