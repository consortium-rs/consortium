use consortium_hal_imx9::{Assigned, gpio, peripherals::LPSPI1, spi};

fn device(
    peripheral: Assigned<'_, LPSPI1>,
    select: gpio::Assigned<'_, gpio::OutputMode>,
) -> Result<(), spi::DeviceError<spi::Error, spi::ConfigError>> {
    let bus = spi::SharedBus::new(
        spi::Spi::new_blocking(peripheral, spi::Config::default())
            .map_err(spi::DeviceError::Configuration)?,
    );
    let hw = spi::DeviceHwConfig {
        mode: embedded_hal::spi::MODE_3,
        frequency: 8_000_000,
        lsb_first: false,
        polarity: gpio::Polarity::ActiveLow,
    };
    // SAFETY: The fixture's GPIO assignment and settings represent the declared target.
    let device = unsafe { spi::Device::new_gpio(select, hw) };
    let mut device = spi::SpiDevice::new(&bus, device);
    embedded_hal::spi::SpiDevice::write(&mut device, &[1])
}

fn main() {}
