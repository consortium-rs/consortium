//! Probe-time settings for the device attached to one UART.

/// An attached UART device's default and maximum baud rates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceHwConfig {
    pub baud: u32,
    pub max_baud: Option<u32>,
}
