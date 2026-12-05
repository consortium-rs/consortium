use consortium_hal_stm32mp2::{
    Peri,
    i2c::{Config, I2c},
    peripherals::I2C1,
};

fn raw(peri: Peri<'_, I2C1>) {
    let _ = I2c::new_blocking(peri, Config::default());
}

fn main() {}
