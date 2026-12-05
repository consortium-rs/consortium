use consortium_hal_imx9::{
    Peri,
    i2c::{Config, I2c},
    peripherals::LPI2C1,
};

fn raw(peri: Peri<'_, LPI2C1>) {
    let _ = I2c::new_blocking(peri, Config::default());
}

fn main() {}
