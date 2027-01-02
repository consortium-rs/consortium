#[cfg(not(any(feature = "mimx937", feature = "mimx952")))]
pub mod adc;
#[cfg(any(feature = "mimx937", feature = "mimx952"))]
#[path = "adc_mimx952.rs"]
pub mod adc;
#[cfg(not(any(feature = "mimx937", feature = "mimx952")))]
pub mod can;
#[cfg(any(feature = "mimx937", feature = "mimx952"))]
#[path = "can_mimx952.rs"]
pub mod can;
#[cfg(not(any(feature = "mimx937", feature = "mimx952")))]
pub mod ccm;
#[cfg(feature = "mimx937")]
#[path = "ccm_mimx937.rs"]
pub mod ccm;
#[cfg(feature = "mimx952")]
#[path = "ccm_mimx952.rs"]
pub mod ccm;
pub mod dma;
pub mod dma4;
#[cfg(not(feature = "mimx937"))]
pub mod dma5;
#[cfg(feature = "mimx937")]
#[path = "dma5_mimx937.rs"]
pub mod dma5;
pub mod flexio;
// i.MX 937 and 952 have xSPI, not FlexSPI.
#[cfg(not(any(feature = "mimx937", feature = "mimx952")))]
pub mod flexspi;
#[cfg(not(any(feature = "mimx937", feature = "mimx952")))]
pub mod gpc;
#[cfg(any(feature = "mimx937", feature = "mimx952"))]
#[path = "gpc_mimx952.rs"]
pub mod gpc;
#[cfg(not(any(feature = "mimx937", feature = "mimx952")))]
pub mod gpc_global;
#[cfg(any(feature = "mimx937", feature = "mimx952"))]
#[path = "gpc_global_mimx952.rs"]
pub mod gpc_global;
pub mod i3c;
pub mod intm;
#[cfg(not(any(feature = "mimx937", feature = "mimx952")))]
pub mod iomuxc;
#[cfg(feature = "mimx937")]
#[path = "iomuxc_mimx937.rs"]
pub mod iomuxc;
#[cfg(feature = "mimx952")]
#[path = "iomuxc_mimx952.rs"]
pub mod iomuxc;
#[cfg(not(any(feature = "mimx937", feature = "mimx952")))]
pub mod iomuxc_gpr;
#[cfg(any(feature = "mimx937", feature = "mimx952"))]
#[path = "iomuxc_gpr_mimx952.rs"]
pub mod iomuxc_gpr;
#[cfg(not(any(feature = "mimx937", feature = "mimx952")))]
pub mod irqsteer;
#[cfg(any(feature = "mimx937", feature = "mimx952"))]
#[path = "irqsteer_mimx952.rs"]
pub mod irqsteer;
pub mod lpi2c;
pub mod lpit;
pub mod lpspi;
pub mod lptmr;
pub mod lpuart;
pub mod mu;
pub mod rgpio;
pub mod tpm;
#[cfg(feature = "mimx93")]
pub mod trdc;
pub mod wdog;
