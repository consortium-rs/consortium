#![allow(non_camel_case_types)]
#![allow(non_snake_case)]
#![allow(non_upper_case_globals)]
#![doc = "Peripheral access API (generated using chiptool v0.1.0 (bcf538a 2026-05-18))"]
#[doc = "Advanced timer register layout"]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct TIM {
    ptr: *mut u8,
}
unsafe impl Send for TIM {}
unsafe impl Sync for TIM {}
impl TIM {
    #[inline(always)]
    pub const unsafe fn from_ptr(ptr: *mut ()) -> Self {
        Self { ptr: ptr as _ }
    }
    #[inline(always)]
    pub const fn as_ptr(&self) -> *mut () {
        self.ptr as _
    }
    #[doc = "TIM control register 1"]
    #[inline(always)]
    pub const fn CR1(self) -> crate::common::Reg<TIM_CR1, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0usize) as _) }
    }
    #[doc = "TIM control register 2"]
    #[inline(always)]
    pub const fn CR2(self) -> crate::common::Reg<TIM_CR2, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x04usize) as _) }
    }
    #[doc = "TIM slave mode control register"]
    #[inline(always)]
    pub const fn SMCR(self) -> crate::common::Reg<TIM_SMCR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x08usize) as _) }
    }
    #[doc = "TIM DMA/interrupt enable register"]
    #[inline(always)]
    pub const fn DIER(self) -> crate::common::Reg<TIM_DIER, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0cusize) as _) }
    }
    #[doc = "TIM status register"]
    #[inline(always)]
    pub const fn SR(self) -> crate::common::Reg<TIM_SR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x10usize) as _) }
    }
    #[doc = "TIM event generation register"]
    #[inline(always)]
    pub const fn EGR(self) -> crate::common::Reg<TIM_EGR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x14usize) as _) }
    }
    #[inline(always)]
    pub const fn CCMR_OUTPUT(
        self,
        n: usize,
    ) -> crate::common::Reg<TIM_CCMR_OUTPUT, crate::common::RW> {
        assert!(n < 2usize);
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x18usize + n * 4usize) as _) }
    }
    #[doc = "TIM capture/compare enable register"]
    #[inline(always)]
    pub const fn CCER(self) -> crate::common::Reg<TIM_CCER, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x20usize) as _) }
    }
    #[doc = "TIM counter register"]
    #[inline(always)]
    pub const fn CNT(self) -> crate::common::Reg<TIM_CNT, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x24usize) as _) }
    }
    #[doc = "TIM prescaler"]
    #[inline(always)]
    pub const fn PSC(self) -> crate::common::Reg<TIM_PSC, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x28usize) as _) }
    }
    #[doc = "TIM auto-reload register"]
    #[inline(always)]
    pub const fn ARR(self) -> crate::common::Reg<TIM_ARR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x2cusize) as _) }
    }
    #[doc = "TIM repetition counter register"]
    #[inline(always)]
    pub const fn RCR(self) -> crate::common::Reg<TIM_RCR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x30usize) as _) }
    }
    #[inline(always)]
    pub const fn CCR(self, n: usize) -> crate::common::Reg<TIM_CCR, crate::common::RW> {
        assert!(n < 4usize);
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x34usize + n * 4usize) as _) }
    }
    #[doc = "TIM break and dead-time register"]
    #[inline(always)]
    pub const fn BDTR(self) -> crate::common::Reg<TIM_BDTR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x44usize) as _) }
    }
    #[doc = "TIM capture/compare register 5"]
    #[inline(always)]
    pub const fn CCR5(self) -> crate::common::Reg<TIM_CCR5, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x48usize) as _) }
    }
    #[doc = "TIM capture/compare register 6"]
    #[inline(always)]
    pub const fn CCR6(self) -> crate::common::Reg<TIM_CCR6, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x4cusize) as _) }
    }
    #[doc = "TIM capture/compare mode register 3"]
    #[inline(always)]
    pub const fn CCMR3(self) -> crate::common::Reg<TIM_CCMR3, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x50usize) as _) }
    }
    #[doc = "TIM timer deadtime register 2"]
    #[inline(always)]
    pub const fn DTR2(self) -> crate::common::Reg<TIM_DTR2, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x54usize) as _) }
    }
    #[doc = "TIM timer encoder control register"]
    #[inline(always)]
    pub const fn ECR(self) -> crate::common::Reg<TIM_ECR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x58usize) as _) }
    }
    #[doc = "TIM timer Input Selection register"]
    #[inline(always)]
    pub const fn TISEL(self) -> crate::common::Reg<TIM_TISEL, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x5cusize) as _) }
    }
    #[doc = "TIM alternate function option register 1"]
    #[inline(always)]
    pub const fn AF1(self) -> crate::common::Reg<TIM_AF1, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x60usize) as _) }
    }
    #[doc = "TIM alternate function option register 2"]
    #[inline(always)]
    pub const fn AF2(self) -> crate::common::Reg<TIM_AF2, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x64usize) as _) }
    }
    #[doc = "TIM DMA control register"]
    #[inline(always)]
    pub const fn DCR(self) -> crate::common::Reg<TIM_DCR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x03dcusize) as _) }
    }
    #[doc = "TIM DMA address for full transfer"]
    #[inline(always)]
    pub const fn DMAR(self) -> crate::common::Reg<TIM_DMAR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x03e0usize) as _) }
    }
    #[doc = "TIM hardware configuration 2 register"]
    #[inline(always)]
    pub const fn HWCFGR2(self) -> crate::common::Reg<TIM_HWCFGR2, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x03ecusize) as _) }
    }
    #[doc = "TIM hardware configuration 1 register"]
    #[inline(always)]
    pub const fn HWCFGR1(self) -> crate::common::Reg<TIM_HWCFGR1, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x03f0usize) as _) }
    }
    #[doc = "TIM version register"]
    #[inline(always)]
    pub const fn VERR(self) -> crate::common::Reg<TIM_VERR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x03f4usize) as _) }
    }
    #[doc = "TIM IP identification register"]
    #[inline(always)]
    pub const fn IPIDR(self) -> crate::common::Reg<TIM_IPIDR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x03f8usize) as _) }
    }
    #[doc = "TIM size ID register"]
    #[inline(always)]
    pub const fn SIDR(self) -> crate::common::Reg<TIM_SIDR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x03fcusize) as _) }
    }
}
#[doc = "Basic timer register layout"]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct TIM_BASIC {
    ptr: *mut u8,
}
unsafe impl Send for TIM_BASIC {}
unsafe impl Sync for TIM_BASIC {}
impl TIM_BASIC {
    #[inline(always)]
    pub const unsafe fn from_ptr(ptr: *mut ()) -> Self {
        Self { ptr: ptr as _ }
    }
    #[inline(always)]
    pub const fn as_ptr(&self) -> *mut () {
        self.ptr as _
    }
    #[doc = "TIM control register 1"]
    #[inline(always)]
    pub const fn CR1(self) -> crate::common::Reg<TIM_CR1, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0usize) as _) }
    }
    #[doc = "TIM control register 2"]
    #[inline(always)]
    pub const fn CR2(self) -> crate::common::Reg<TIM_CR2, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x04usize) as _) }
    }
    #[doc = "TIM DMA/interrupt enable register"]
    #[inline(always)]
    pub const fn DIER(self) -> crate::common::Reg<TIM_DIER, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0cusize) as _) }
    }
    #[doc = "TIM status register"]
    #[inline(always)]
    pub const fn SR(self) -> crate::common::Reg<TIM_SR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x10usize) as _) }
    }
    #[doc = "TIM event generation register"]
    #[inline(always)]
    pub const fn EGR(self) -> crate::common::Reg<TIM_EGR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x14usize) as _) }
    }
    #[doc = "TIM counter register"]
    #[inline(always)]
    pub const fn CNT(self) -> crate::common::Reg<TIM_CNT, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x24usize) as _) }
    }
    #[doc = "TIM prescaler"]
    #[inline(always)]
    pub const fn PSC(self) -> crate::common::Reg<TIM_PSC, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x28usize) as _) }
    }
    #[doc = "TIM auto-reload register"]
    #[inline(always)]
    pub const fn ARR(self) -> crate::common::Reg<TIM_ARR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x2cusize) as _) }
    }
}
#[doc = "Four-channel general-purpose timer register layout"]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct TIM_GENERAL_PURPOSE {
    ptr: *mut u8,
}
unsafe impl Send for TIM_GENERAL_PURPOSE {}
unsafe impl Sync for TIM_GENERAL_PURPOSE {}
impl TIM_GENERAL_PURPOSE {
    #[inline(always)]
    pub const unsafe fn from_ptr(ptr: *mut ()) -> Self {
        Self { ptr: ptr as _ }
    }
    #[inline(always)]
    pub const fn as_ptr(&self) -> *mut () {
        self.ptr as _
    }
    #[doc = "TIM control register 1"]
    #[inline(always)]
    pub const fn CR1(self) -> crate::common::Reg<TIM_CR1, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0usize) as _) }
    }
    #[doc = "TIM control register 2"]
    #[inline(always)]
    pub const fn CR2(self) -> crate::common::Reg<TIM_CR2, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x04usize) as _) }
    }
    #[doc = "TIM slave mode control register"]
    #[inline(always)]
    pub const fn SMCR(self) -> crate::common::Reg<TIM_SMCR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x08usize) as _) }
    }
    #[doc = "TIM DMA/interrupt enable register"]
    #[inline(always)]
    pub const fn DIER(self) -> crate::common::Reg<TIM_DIER, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0cusize) as _) }
    }
    #[doc = "TIM status register"]
    #[inline(always)]
    pub const fn SR(self) -> crate::common::Reg<TIM_SR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x10usize) as _) }
    }
    #[doc = "TIM event generation register"]
    #[inline(always)]
    pub const fn EGR(self) -> crate::common::Reg<TIM_EGR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x14usize) as _) }
    }
    #[inline(always)]
    pub const fn CCMR_OUTPUT(
        self,
        n: usize,
    ) -> crate::common::Reg<TIM_CCMR_OUTPUT, crate::common::RW> {
        assert!(n < 2usize);
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x18usize + n * 4usize) as _) }
    }
    #[doc = "TIM capture/compare enable register"]
    #[inline(always)]
    pub const fn CCER(self) -> crate::common::Reg<TIM_CCER, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x20usize) as _) }
    }
    #[doc = "TIM counter register"]
    #[inline(always)]
    pub const fn CNT(self) -> crate::common::Reg<TIM_CNT, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x24usize) as _) }
    }
    #[doc = "TIM prescaler"]
    #[inline(always)]
    pub const fn PSC(self) -> crate::common::Reg<TIM_PSC, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x28usize) as _) }
    }
    #[doc = "TIM auto-reload register"]
    #[inline(always)]
    pub const fn ARR(self) -> crate::common::Reg<TIM_ARR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x2cusize) as _) }
    }
    #[inline(always)]
    pub const fn CCR(self, n: usize) -> crate::common::Reg<TIM_CCR, crate::common::RW> {
        assert!(n < 4usize);
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x34usize + n * 4usize) as _) }
    }
    #[doc = "TIM timer encoder control register"]
    #[inline(always)]
    pub const fn ECR(self) -> crate::common::Reg<TIM_ECR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x58usize) as _) }
    }
    #[doc = "TIM timer Input Selection register"]
    #[inline(always)]
    pub const fn TISEL(self) -> crate::common::Reg<TIM_TISEL, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x5cusize) as _) }
    }
    #[doc = "TIM alternate function option register 1"]
    #[inline(always)]
    pub const fn AF1(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x60usize) as _) }
    }
    #[doc = "TIM DMA control register"]
    #[inline(always)]
    pub const fn DCR(self) -> crate::common::Reg<TIM_DCR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x03dcusize) as _) }
    }
    #[doc = "TIM DMA address for full transfer"]
    #[inline(always)]
    pub const fn DMAR(self) -> crate::common::Reg<TIM_DMAR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x03e0usize) as _) }
    }
    #[doc = "TIM hardware configuration 2 register"]
    #[inline(always)]
    pub const fn HWCFGR2(self) -> crate::common::Reg<TIM_HWCFGR2, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x03ecusize) as _) }
    }
    #[doc = "TIM hardware configuration 1 register"]
    #[inline(always)]
    pub const fn HWCFGR1(self) -> crate::common::Reg<TIM_HWCFGR1, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x03f0usize) as _) }
    }
    #[doc = "TIM version register"]
    #[inline(always)]
    pub const fn VERR(self) -> crate::common::Reg<TIM_VERR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x03f4usize) as _) }
    }
    #[doc = "TIM IP identification register"]
    #[inline(always)]
    pub const fn IPIDR(self) -> crate::common::Reg<TIM_IPIDR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x03f8usize) as _) }
    }
    #[doc = "TIM size ID register"]
    #[inline(always)]
    pub const fn SIDR(self) -> crate::common::Reg<TIM_SIDR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x03fcusize) as _) }
    }
}
#[doc = "Input-mode overlay for channels 1 through 4"]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct TIM_INPUT {
    ptr: *mut u8,
}
unsafe impl Send for TIM_INPUT {}
unsafe impl Sync for TIM_INPUT {}
impl TIM_INPUT {
    #[inline(always)]
    pub const unsafe fn from_ptr(ptr: *mut ()) -> Self {
        Self { ptr: ptr as _ }
    }
    #[inline(always)]
    pub const fn as_ptr(&self) -> *mut () {
        self.ptr as _
    }
    #[inline(always)]
    pub const fn CCMR_INPUT(
        self,
        n: usize,
    ) -> crate::common::Reg<TIM_CCMR_INPUT, crate::common::RW> {
        assert!(n < 2usize);
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x18usize + n * 4usize) as _) }
    }
}
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct TIM_AF1(pub u32);
impl TIM_AF1 {
    #[doc = "Break input enable"]
    #[must_use]
    #[inline(always)]
    pub const fn BKINE(&self) -> bool {
        let val = (self.0 >> 0usize) & 0x01;
        val != 0
    }
    #[doc = "Break input enable"]
    #[inline(always)]
    pub const fn set_BKINE(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 0usize)) | (((val as u32) & 0x01) << 0usize);
    }
    #[doc = "Enable the instance-specific MDF1 break input"]
    #[must_use]
    #[inline(always)]
    pub const fn BKMDF1BKE(&self) -> bool {
        let val = (self.0 >> 8usize) & 0x01;
        val != 0
    }
    #[doc = "Enable the instance-specific MDF1 break input"]
    #[inline(always)]
    pub const fn set_BKMDF1BKE(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 8usize)) | (((val as u32) & 0x01) << 8usize);
    }
    #[doc = "Break input polarity"]
    #[must_use]
    #[inline(always)]
    pub const fn BKINP(&self) -> bool {
        let val = (self.0 >> 9usize) & 0x01;
        val != 0
    }
    #[doc = "Break input polarity"]
    #[inline(always)]
    pub const fn set_BKINP(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 9usize)) | (((val as u32) & 0x01) << 9usize);
    }
    #[doc = "External trigger source selection"]
    #[must_use]
    #[inline(always)]
    pub const fn ETRSEL(&self) -> u8 {
        let val = (self.0 >> 14usize) & 0x0f;
        val as u8
    }
    #[doc = "External trigger source selection"]
    #[inline(always)]
    pub const fn set_ETRSEL(&mut self, val: u8) {
        self.0 = (self.0 & !(0x0f << 14usize)) | (((val as u32) & 0x0f) << 14usize);
    }
}
impl Default for TIM_AF1 {
    #[inline(always)]
    fn default() -> TIM_AF1 {
        TIM_AF1(0)
    }
}
impl core::fmt::Debug for TIM_AF1 {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("TIM_AF1")
            .field("BKINE", &self.BKINE())
            .field("BKMDF1BKE", &self.BKMDF1BKE())
            .field("BKINP", &self.BKINP())
            .field("ETRSEL", &self.ETRSEL())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for TIM_AF1 {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "TIM_AF1 {{ BKINE: {=bool:?}, BKMDF1BKE: {=bool:?}, BKINP: {=bool:?}, ETRSEL: {=u8:?} }}",
            self.BKINE(),
            self.BKMDF1BKE(),
            self.BKINP(),
            self.ETRSEL()
        )
    }
}
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct TIM_AF2(pub u32);
impl TIM_AF2 {
    #[doc = "Break 2 input enable"]
    #[must_use]
    #[inline(always)]
    pub const fn BK2INE(&self) -> bool {
        let val = (self.0 >> 0usize) & 0x01;
        val != 0
    }
    #[doc = "Break 2 input enable"]
    #[inline(always)]
    pub const fn set_BK2INE(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 0usize)) | (((val as u32) & 0x01) << 0usize);
    }
    #[doc = "Enable the instance-specific MDF1 break 2 input"]
    #[must_use]
    #[inline(always)]
    pub const fn BK2MDF1BKE(&self) -> bool {
        let val = (self.0 >> 8usize) & 0x01;
        val != 0
    }
    #[doc = "Enable the instance-specific MDF1 break 2 input"]
    #[inline(always)]
    pub const fn set_BK2MDF1BKE(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 8usize)) | (((val as u32) & 0x01) << 8usize);
    }
    #[doc = "Break 2 input polarity"]
    #[must_use]
    #[inline(always)]
    pub const fn BK2INP(&self) -> bool {
        let val = (self.0 >> 9usize) & 0x01;
        val != 0
    }
    #[doc = "Break 2 input polarity"]
    #[inline(always)]
    pub const fn set_BK2INP(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 9usize)) | (((val as u32) & 0x01) << 9usize);
    }
    #[doc = "Output compare clear source selection"]
    #[must_use]
    #[inline(always)]
    pub const fn OCRSEL(&self) -> u8 {
        let val = (self.0 >> 16usize) & 0x07;
        val as u8
    }
    #[doc = "Output compare clear source selection"]
    #[inline(always)]
    pub const fn set_OCRSEL(&mut self, val: u8) {
        self.0 = (self.0 & !(0x07 << 16usize)) | (((val as u32) & 0x07) << 16usize);
    }
}
impl Default for TIM_AF2 {
    #[inline(always)]
    fn default() -> TIM_AF2 {
        TIM_AF2(0)
    }
}
impl core::fmt::Debug for TIM_AF2 {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("TIM_AF2")
            .field("BK2INE", &self.BK2INE())
            .field("BK2MDF1BKE", &self.BK2MDF1BKE())
            .field("BK2INP", &self.BK2INP())
            .field("OCRSEL", &self.OCRSEL())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for TIM_AF2 {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "TIM_AF2 {{ BK2INE: {=bool:?}, BK2MDF1BKE: {=bool:?}, BK2INP: {=bool:?}, OCRSEL: {=u8:?} }}",
            self.BK2INE(),
            self.BK2MDF1BKE(),
            self.BK2INP(),
            self.OCRSEL()
        )
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct TIM_ARR(pub u32);
impl TIM_ARR {
    #[doc = "Actual auto-reload Value"]
    #[must_use]
    #[inline(always)]
    pub const fn ARR(&self) -> u32 {
        let val = (self.0 >> 0usize) & 0xffff_ffff;
        val as u32
    }
    #[doc = "Actual auto-reload Value"]
    #[inline(always)]
    pub const fn set_ARR(&mut self, val: u32) {
        self.0 = (self.0 & !(0xffff_ffff << 0usize)) | (((val as u32) & 0xffff_ffff) << 0usize);
    }
}
impl Default for TIM_ARR {
    #[inline(always)]
    fn default() -> TIM_ARR {
        TIM_ARR(0)
    }
}
impl core::fmt::Debug for TIM_ARR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("TIM_ARR").field("ARR", &self.ARR()).finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for TIM_ARR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(f, "TIM_ARR {{ ARR: {=u32:?} }}", self.ARR())
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct TIM_BDTR(pub u32);
impl TIM_BDTR {
    #[doc = "DTG\\[0:7\\] bits (Dead-Time Generator set-up)"]
    #[must_use]
    #[inline(always)]
    pub const fn DTG(&self) -> u8 {
        let val = (self.0 >> 0usize) & 0xff;
        val as u8
    }
    #[doc = "DTG\\[0:7\\] bits (Dead-Time Generator set-up)"]
    #[inline(always)]
    pub const fn set_DTG(&mut self, val: u8) {
        self.0 = (self.0 & !(0xff << 0usize)) | (((val as u32) & 0xff) << 0usize);
    }
    #[doc = "LOCK\\[1:0\\] bits (Lock Configuration)"]
    #[must_use]
    #[inline(always)]
    pub const fn LOCK(&self) -> u8 {
        let val = (self.0 >> 8usize) & 0x03;
        val as u8
    }
    #[doc = "LOCK\\[1:0\\] bits (Lock Configuration)"]
    #[inline(always)]
    pub const fn set_LOCK(&mut self, val: u8) {
        self.0 = (self.0 & !(0x03 << 8usize)) | (((val as u32) & 0x03) << 8usize);
    }
    #[doc = "Off-State Selection for Idle mode"]
    #[must_use]
    #[inline(always)]
    pub const fn OSSI(&self) -> bool {
        let val = (self.0 >> 10usize) & 0x01;
        val != 0
    }
    #[doc = "Off-State Selection for Idle mode"]
    #[inline(always)]
    pub const fn set_OSSI(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 10usize)) | (((val as u32) & 0x01) << 10usize);
    }
    #[doc = "Off-State Selection for Run mode"]
    #[must_use]
    #[inline(always)]
    pub const fn OSSR(&self) -> bool {
        let val = (self.0 >> 11usize) & 0x01;
        val != 0
    }
    #[doc = "Off-State Selection for Run mode"]
    #[inline(always)]
    pub const fn set_OSSR(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 11usize)) | (((val as u32) & 0x01) << 11usize);
    }
    #[doc = "Break enable for Break 1"]
    #[must_use]
    #[inline(always)]
    pub const fn BKE(&self) -> bool {
        let val = (self.0 >> 12usize) & 0x01;
        val != 0
    }
    #[doc = "Break enable for Break 1"]
    #[inline(always)]
    pub const fn set_BKE(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 12usize)) | (((val as u32) & 0x01) << 12usize);
    }
    #[doc = "Break Polarity for Break 1"]
    #[must_use]
    #[inline(always)]
    pub const fn BKP(&self) -> bool {
        let val = (self.0 >> 13usize) & 0x01;
        val != 0
    }
    #[doc = "Break Polarity for Break 1"]
    #[inline(always)]
    pub const fn set_BKP(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 13usize)) | (((val as u32) & 0x01) << 13usize);
    }
    #[doc = "Automatic Output enable"]
    #[must_use]
    #[inline(always)]
    pub const fn AOE(&self) -> bool {
        let val = (self.0 >> 14usize) & 0x01;
        val != 0
    }
    #[doc = "Automatic Output enable"]
    #[inline(always)]
    pub const fn set_AOE(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 14usize)) | (((val as u32) & 0x01) << 14usize);
    }
    #[doc = "Main Output enable"]
    #[must_use]
    #[inline(always)]
    pub const fn MOE(&self) -> bool {
        let val = (self.0 >> 15usize) & 0x01;
        val != 0
    }
    #[doc = "Main Output enable"]
    #[inline(always)]
    pub const fn set_MOE(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 15usize)) | (((val as u32) & 0x01) << 15usize);
    }
    #[doc = "Break Filter for Break 1"]
    #[must_use]
    #[inline(always)]
    pub const fn BKF(&self) -> u8 {
        let val = (self.0 >> 16usize) & 0x0f;
        val as u8
    }
    #[doc = "Break Filter for Break 1"]
    #[inline(always)]
    pub const fn set_BKF(&mut self, val: u8) {
        self.0 = (self.0 & !(0x0f << 16usize)) | (((val as u32) & 0x0f) << 16usize);
    }
    #[doc = "Break Filter for Break 2"]
    #[must_use]
    #[inline(always)]
    pub const fn BK2F(&self) -> u8 {
        let val = (self.0 >> 20usize) & 0x0f;
        val as u8
    }
    #[doc = "Break Filter for Break 2"]
    #[inline(always)]
    pub const fn set_BK2F(&mut self, val: u8) {
        self.0 = (self.0 & !(0x0f << 20usize)) | (((val as u32) & 0x0f) << 20usize);
    }
    #[doc = "Break enable for Break 2"]
    #[must_use]
    #[inline(always)]
    pub const fn BK2E(&self) -> bool {
        let val = (self.0 >> 24usize) & 0x01;
        val != 0
    }
    #[doc = "Break enable for Break 2"]
    #[inline(always)]
    pub const fn set_BK2E(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 24usize)) | (((val as u32) & 0x01) << 24usize);
    }
    #[doc = "Break Polarity for Break 2"]
    #[must_use]
    #[inline(always)]
    pub const fn BK2P(&self) -> bool {
        let val = (self.0 >> 25usize) & 0x01;
        val != 0
    }
    #[doc = "Break Polarity for Break 2"]
    #[inline(always)]
    pub const fn set_BK2P(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 25usize)) | (((val as u32) & 0x01) << 25usize);
    }
    #[doc = "Break disarming/re-arming"]
    #[must_use]
    #[inline(always)]
    pub const fn BKDSRM(&self) -> bool {
        let val = (self.0 >> 26usize) & 0x01;
        val != 0
    }
    #[doc = "Break disarming/re-arming"]
    #[inline(always)]
    pub const fn set_BKDSRM(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 26usize)) | (((val as u32) & 0x01) << 26usize);
    }
    #[doc = "Break2 disarming/re-arming"]
    #[must_use]
    #[inline(always)]
    pub const fn BK2DSRM(&self) -> bool {
        let val = (self.0 >> 27usize) & 0x01;
        val != 0
    }
    #[doc = "Break2 disarming/re-arming"]
    #[inline(always)]
    pub const fn set_BK2DSRM(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 27usize)) | (((val as u32) & 0x01) << 27usize);
    }
    #[doc = "Break BIDirectional"]
    #[must_use]
    #[inline(always)]
    pub const fn BKBID(&self) -> bool {
        let val = (self.0 >> 28usize) & 0x01;
        val != 0
    }
    #[doc = "Break BIDirectional"]
    #[inline(always)]
    pub const fn set_BKBID(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 28usize)) | (((val as u32) & 0x01) << 28usize);
    }
    #[doc = "Break2 BIDirectional"]
    #[must_use]
    #[inline(always)]
    pub const fn BK2BID(&self) -> bool {
        let val = (self.0 >> 29usize) & 0x01;
        val != 0
    }
    #[doc = "Break2 BIDirectional"]
    #[inline(always)]
    pub const fn set_BK2BID(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 29usize)) | (((val as u32) & 0x01) << 29usize);
    }
}
impl Default for TIM_BDTR {
    #[inline(always)]
    fn default() -> TIM_BDTR {
        TIM_BDTR(0)
    }
}
impl core::fmt::Debug for TIM_BDTR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("TIM_BDTR")
            .field("DTG", &self.DTG())
            .field("LOCK", &self.LOCK())
            .field("OSSI", &self.OSSI())
            .field("OSSR", &self.OSSR())
            .field("BKE", &self.BKE())
            .field("BKP", &self.BKP())
            .field("AOE", &self.AOE())
            .field("MOE", &self.MOE())
            .field("BKF", &self.BKF())
            .field("BK2F", &self.BK2F())
            .field("BK2E", &self.BK2E())
            .field("BK2P", &self.BK2P())
            .field("BKDSRM", &self.BKDSRM())
            .field("BK2DSRM", &self.BK2DSRM())
            .field("BKBID", &self.BKBID())
            .field("BK2BID", &self.BK2BID())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for TIM_BDTR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "TIM_BDTR {{ DTG: {=u8:?}, LOCK: {=u8:?}, OSSI: {=bool:?}, OSSR: {=bool:?}, BKE: {=bool:?}, BKP: {=bool:?}, AOE: {=bool:?}, MOE: {=bool:?}, BKF: {=u8:?}, BK2F: {=u8:?}, BK2E: {=bool:?}, BK2P: {=bool:?}, BKDSRM: {=bool:?}, BK2DSRM: {=bool:?}, BKBID: {=bool:?}, BK2BID: {=bool:?} }}",
            self.DTG(),
            self.LOCK(),
            self.OSSI(),
            self.OSSR(),
            self.BKE(),
            self.BKP(),
            self.AOE(),
            self.MOE(),
            self.BKF(),
            self.BK2F(),
            self.BK2E(),
            self.BK2P(),
            self.BKDSRM(),
            self.BK2DSRM(),
            self.BKBID(),
            self.BK2BID()
        )
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct TIM_CCER(pub u32);
impl TIM_CCER {
    #[doc = "Capture/Compare output enable"]
    #[must_use]
    #[inline(always)]
    pub const fn CCE(&self, n: usize) -> bool {
        assert!(n < 4usize);
        let offs = 0usize + n * 4usize;
        let val = (self.0 >> offs) & 0x01;
        val != 0
    }
    #[doc = "Capture/Compare output enable"]
    #[inline(always)]
    pub const fn set_CCE(&mut self, n: usize, val: bool) {
        assert!(n < 4usize);
        let offs = 0usize + n * 4usize;
        self.0 = (self.0 & !(0x01 << offs)) | (((val as u32) & 0x01) << offs);
    }
    #[doc = "Capture/Compare output Polarity"]
    #[must_use]
    #[inline(always)]
    pub const fn CCP(&self, n: usize) -> bool {
        assert!(n < 4usize);
        let offs = 1usize + n * 4usize;
        let val = (self.0 >> offs) & 0x01;
        val != 0
    }
    #[doc = "Capture/Compare output Polarity"]
    #[inline(always)]
    pub const fn set_CCP(&mut self, n: usize, val: bool) {
        assert!(n < 4usize);
        let offs = 1usize + n * 4usize;
        self.0 = (self.0 & !(0x01 << offs)) | (((val as u32) & 0x01) << offs);
    }
    #[doc = "Capture/Compare Complementary output enable"]
    #[must_use]
    #[inline(always)]
    pub const fn CCNE(&self, n: usize) -> bool {
        assert!(n < 4usize);
        let offs = 2usize + n * 4usize;
        let val = (self.0 >> offs) & 0x01;
        val != 0
    }
    #[doc = "Capture/Compare Complementary output enable"]
    #[inline(always)]
    pub const fn set_CCNE(&mut self, n: usize, val: bool) {
        assert!(n < 4usize);
        let offs = 2usize + n * 4usize;
        self.0 = (self.0 & !(0x01 << offs)) | (((val as u32) & 0x01) << offs);
    }
    #[doc = "Capture/Compare Complementary output Polarity"]
    #[must_use]
    #[inline(always)]
    pub const fn CCNP(&self, n: usize) -> bool {
        assert!(n < 4usize);
        let offs = 3usize + n * 4usize;
        let val = (self.0 >> offs) & 0x01;
        val != 0
    }
    #[doc = "Capture/Compare Complementary output Polarity"]
    #[inline(always)]
    pub const fn set_CCNP(&mut self, n: usize, val: bool) {
        assert!(n < 4usize);
        let offs = 3usize + n * 4usize;
        self.0 = (self.0 & !(0x01 << offs)) | (((val as u32) & 0x01) << offs);
    }
    #[doc = "Capture/Compare 5 output enable"]
    #[must_use]
    #[inline(always)]
    pub const fn CC5E(&self) -> bool {
        let val = (self.0 >> 16usize) & 0x01;
        val != 0
    }
    #[doc = "Capture/Compare 5 output enable"]
    #[inline(always)]
    pub const fn set_CC5E(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 16usize)) | (((val as u32) & 0x01) << 16usize);
    }
    #[doc = "Capture/Compare 5 output Polarity"]
    #[must_use]
    #[inline(always)]
    pub const fn CC5P(&self) -> bool {
        let val = (self.0 >> 17usize) & 0x01;
        val != 0
    }
    #[doc = "Capture/Compare 5 output Polarity"]
    #[inline(always)]
    pub const fn set_CC5P(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 17usize)) | (((val as u32) & 0x01) << 17usize);
    }
    #[doc = "Capture/Compare 6 output enable"]
    #[must_use]
    #[inline(always)]
    pub const fn CC6E(&self) -> bool {
        let val = (self.0 >> 20usize) & 0x01;
        val != 0
    }
    #[doc = "Capture/Compare 6 output enable"]
    #[inline(always)]
    pub const fn set_CC6E(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 20usize)) | (((val as u32) & 0x01) << 20usize);
    }
    #[doc = "Capture/Compare 6 output Polarity"]
    #[must_use]
    #[inline(always)]
    pub const fn CC6P(&self) -> bool {
        let val = (self.0 >> 21usize) & 0x01;
        val != 0
    }
    #[doc = "Capture/Compare 6 output Polarity"]
    #[inline(always)]
    pub const fn set_CC6P(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 21usize)) | (((val as u32) & 0x01) << 21usize);
    }
}
impl Default for TIM_CCER {
    #[inline(always)]
    fn default() -> TIM_CCER {
        TIM_CCER(0)
    }
}
impl core::fmt::Debug for TIM_CCER {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("TIM_CCER")
            .field("CCE[0]", &self.CCE(0usize))
            .field("CCE[1]", &self.CCE(1usize))
            .field("CCE[2]", &self.CCE(2usize))
            .field("CCE[3]", &self.CCE(3usize))
            .field("CCP[0]", &self.CCP(0usize))
            .field("CCP[1]", &self.CCP(1usize))
            .field("CCP[2]", &self.CCP(2usize))
            .field("CCP[3]", &self.CCP(3usize))
            .field("CCNE[0]", &self.CCNE(0usize))
            .field("CCNE[1]", &self.CCNE(1usize))
            .field("CCNE[2]", &self.CCNE(2usize))
            .field("CCNE[3]", &self.CCNE(3usize))
            .field("CCNP[0]", &self.CCNP(0usize))
            .field("CCNP[1]", &self.CCNP(1usize))
            .field("CCNP[2]", &self.CCNP(2usize))
            .field("CCNP[3]", &self.CCNP(3usize))
            .field("CC5E", &self.CC5E())
            .field("CC5P", &self.CC5P())
            .field("CC6E", &self.CC6E())
            .field("CC6P", &self.CC6P())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for TIM_CCER {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "TIM_CCER {{ CCE[0]: {=bool:?}, CCE[1]: {=bool:?}, CCE[2]: {=bool:?}, CCE[3]: {=bool:?}, CCP[0]: {=bool:?}, CCP[1]: {=bool:?}, CCP[2]: {=bool:?}, CCP[3]: {=bool:?}, CCNE[0]: {=bool:?}, CCNE[1]: {=bool:?}, CCNE[2]: {=bool:?}, CCNE[3]: {=bool:?}, CCNP[0]: {=bool:?}, CCNP[1]: {=bool:?}, CCNP[2]: {=bool:?}, CCNP[3]: {=bool:?}, CC5E: {=bool:?}, CC5P: {=bool:?}, CC6E: {=bool:?}, CC6P: {=bool:?} }}",
            self.CCE(0usize),
            self.CCE(1usize),
            self.CCE(2usize),
            self.CCE(3usize),
            self.CCP(0usize),
            self.CCP(1usize),
            self.CCP(2usize),
            self.CCP(3usize),
            self.CCNE(0usize),
            self.CCNE(1usize),
            self.CCNE(2usize),
            self.CCNE(3usize),
            self.CCNP(0usize),
            self.CCNP(1usize),
            self.CCNP(2usize),
            self.CCNP(3usize),
            self.CC5E(),
            self.CC5P(),
            self.CC6E(),
            self.CC6P()
        )
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct TIM_CCMR3(pub u32);
impl TIM_CCMR3 {
    #[doc = "Output Compare 5 Fast enable"]
    #[must_use]
    #[inline(always)]
    pub const fn OC5FE(&self) -> bool {
        let val = (self.0 >> 2usize) & 0x01;
        val != 0
    }
    #[doc = "Output Compare 5 Fast enable"]
    #[inline(always)]
    pub const fn set_OC5FE(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 2usize)) | (((val as u32) & 0x01) << 2usize);
    }
    #[doc = "Output Compare 5 Preload enable"]
    #[must_use]
    #[inline(always)]
    pub const fn OC5PE(&self) -> bool {
        let val = (self.0 >> 3usize) & 0x01;
        val != 0
    }
    #[doc = "Output Compare 5 Preload enable"]
    #[inline(always)]
    pub const fn set_OC5PE(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 3usize)) | (((val as u32) & 0x01) << 3usize);
    }
    #[doc = "OC5M\\[3:0\\] bits (Output Compare 5 Mode)"]
    #[must_use]
    #[inline(always)]
    pub const fn OC5M(&self) -> u8 {
        let mut val = 0;
        val += (((self.0 >> 4usize) & 0x07) << 0usize);
        val += (((self.0 >> 16usize) & 0x01) << 3usize);
        val as u8
    }
    #[doc = "OC5M\\[3:0\\] bits (Output Compare 5 Mode)"]
    #[inline(always)]
    pub const fn set_OC5M(&mut self, val: u8) {
        self.0 = (self.0 & !(0x07 << 4usize)) | (((val as u32 >> 0usize) & 0x07) << 4usize);
        self.0 = (self.0 & !(0x01 << 16usize)) | (((val as u32 >> 3usize) & 0x01) << 16usize);
    }
    #[doc = "Output Compare 5 Clear Enable"]
    #[must_use]
    #[inline(always)]
    pub const fn OC5CE(&self) -> bool {
        let val = (self.0 >> 7usize) & 0x01;
        val != 0
    }
    #[doc = "Output Compare 5 Clear Enable"]
    #[inline(always)]
    pub const fn set_OC5CE(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 7usize)) | (((val as u32) & 0x01) << 7usize);
    }
    #[doc = "Output Compare 6 Fast enable"]
    #[must_use]
    #[inline(always)]
    pub const fn OC6FE(&self) -> bool {
        let val = (self.0 >> 10usize) & 0x01;
        val != 0
    }
    #[doc = "Output Compare 6 Fast enable"]
    #[inline(always)]
    pub const fn set_OC6FE(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 10usize)) | (((val as u32) & 0x01) << 10usize);
    }
    #[doc = "Output Compare 6 Preload enable"]
    #[must_use]
    #[inline(always)]
    pub const fn OC6PE(&self) -> bool {
        let val = (self.0 >> 11usize) & 0x01;
        val != 0
    }
    #[doc = "Output Compare 6 Preload enable"]
    #[inline(always)]
    pub const fn set_OC6PE(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 11usize)) | (((val as u32) & 0x01) << 11usize);
    }
    #[doc = "OC6M\\[3:0\\] bits (Output Compare 6 Mode)"]
    #[must_use]
    #[inline(always)]
    pub const fn OC6M(&self) -> u8 {
        let mut val = 0;
        val += (((self.0 >> 12usize) & 0x07) << 0usize);
        val += (((self.0 >> 24usize) & 0x01) << 3usize);
        val as u8
    }
    #[doc = "OC6M\\[3:0\\] bits (Output Compare 6 Mode)"]
    #[inline(always)]
    pub const fn set_OC6M(&mut self, val: u8) {
        self.0 = (self.0 & !(0x07 << 12usize)) | (((val as u32 >> 0usize) & 0x07) << 12usize);
        self.0 = (self.0 & !(0x01 << 24usize)) | (((val as u32 >> 3usize) & 0x01) << 24usize);
    }
    #[doc = "Output Compare 6 Clear Enable"]
    #[must_use]
    #[inline(always)]
    pub const fn OC6CE(&self) -> bool {
        let val = (self.0 >> 15usize) & 0x01;
        val != 0
    }
    #[doc = "Output Compare 6 Clear Enable"]
    #[inline(always)]
    pub const fn set_OC6CE(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 15usize)) | (((val as u32) & 0x01) << 15usize);
    }
}
impl Default for TIM_CCMR3 {
    #[inline(always)]
    fn default() -> TIM_CCMR3 {
        TIM_CCMR3(0)
    }
}
impl core::fmt::Debug for TIM_CCMR3 {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("TIM_CCMR3")
            .field("OC5FE", &self.OC5FE())
            .field("OC5PE", &self.OC5PE())
            .field("OC5M", &self.OC5M())
            .field("OC5CE", &self.OC5CE())
            .field("OC6FE", &self.OC6FE())
            .field("OC6PE", &self.OC6PE())
            .field("OC6M", &self.OC6M())
            .field("OC6CE", &self.OC6CE())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for TIM_CCMR3 {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "TIM_CCMR3 {{ OC5FE: {=bool:?}, OC5PE: {=bool:?}, OC5M: {=u8:?}, OC5CE: {=bool:?}, OC6FE: {=bool:?}, OC6PE: {=bool:?}, OC6M: {=u8:?}, OC6CE: {=bool:?} }}",
            self.OC5FE(),
            self.OC5PE(),
            self.OC5M(),
            self.OC5CE(),
            self.OC6FE(),
            self.OC6PE(),
            self.OC6M(),
            self.OC6CE()
        )
    }
}
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct TIM_CCMR_INPUT(pub u32);
impl TIM_CCMR_INPUT {
    #[doc = "Capture/compare selection"]
    #[must_use]
    #[inline(always)]
    pub const fn CCS(&self, n: usize) -> u8 {
        assert!(n < 2usize);
        let offs = 0usize + n * 8usize;
        let val = (self.0 >> offs) & 0x03;
        val as u8
    }
    #[doc = "Capture/compare selection"]
    #[inline(always)]
    pub const fn set_CCS(&mut self, n: usize, val: u8) {
        assert!(n < 2usize);
        let offs = 0usize + n * 8usize;
        self.0 = (self.0 & !(0x03 << offs)) | (((val as u32) & 0x03) << offs);
    }
    #[doc = "Input capture prescaler"]
    #[must_use]
    #[inline(always)]
    pub const fn ICPSC(&self, n: usize) -> u8 {
        assert!(n < 2usize);
        let offs = 2usize + n * 8usize;
        let val = (self.0 >> offs) & 0x03;
        val as u8
    }
    #[doc = "Input capture prescaler"]
    #[inline(always)]
    pub const fn set_ICPSC(&mut self, n: usize, val: u8) {
        assert!(n < 2usize);
        let offs = 2usize + n * 8usize;
        self.0 = (self.0 & !(0x03 << offs)) | (((val as u32) & 0x03) << offs);
    }
    #[doc = "Input capture filter"]
    #[must_use]
    #[inline(always)]
    pub const fn ICF(&self, n: usize) -> u8 {
        assert!(n < 2usize);
        let offs = 4usize + n * 8usize;
        let val = (self.0 >> offs) & 0x0f;
        val as u8
    }
    #[doc = "Input capture filter"]
    #[inline(always)]
    pub const fn set_ICF(&mut self, n: usize, val: u8) {
        assert!(n < 2usize);
        let offs = 4usize + n * 8usize;
        self.0 = (self.0 & !(0x0f << offs)) | (((val as u32) & 0x0f) << offs);
    }
}
impl Default for TIM_CCMR_INPUT {
    #[inline(always)]
    fn default() -> TIM_CCMR_INPUT {
        TIM_CCMR_INPUT(0)
    }
}
impl core::fmt::Debug for TIM_CCMR_INPUT {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("TIM_CCMR_INPUT")
            .field("CCS[0]", &self.CCS(0usize))
            .field("CCS[1]", &self.CCS(1usize))
            .field("ICPSC[0]", &self.ICPSC(0usize))
            .field("ICPSC[1]", &self.ICPSC(1usize))
            .field("ICF[0]", &self.ICF(0usize))
            .field("ICF[1]", &self.ICF(1usize))
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for TIM_CCMR_INPUT {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "TIM_CCMR_INPUT {{ CCS[0]: {=u8:?}, CCS[1]: {=u8:?}, ICPSC[0]: {=u8:?}, ICPSC[1]: {=u8:?}, ICF[0]: {=u8:?}, ICF[1]: {=u8:?} }}",
            self.CCS(0usize),
            self.CCS(1usize),
            self.ICPSC(0usize),
            self.ICPSC(1usize),
            self.ICF(0usize),
            self.ICF(1usize)
        )
    }
}
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct TIM_CCMR_OUTPUT(pub u32);
impl TIM_CCMR_OUTPUT {
    #[doc = "Capture/compare selection"]
    #[must_use]
    #[inline(always)]
    pub const fn CCS(&self, n: usize) -> u8 {
        assert!(n < 2usize);
        let offs = 0usize + n * 8usize;
        let val = (self.0 >> offs) & 0x03;
        val as u8
    }
    #[doc = "Capture/compare selection"]
    #[inline(always)]
    pub const fn set_CCS(&mut self, n: usize, val: u8) {
        assert!(n < 2usize);
        let offs = 0usize + n * 8usize;
        self.0 = (self.0 & !(0x03 << offs)) | (((val as u32) & 0x03) << offs);
    }
    #[doc = "Output compare fast enable"]
    #[must_use]
    #[inline(always)]
    pub const fn OCFE(&self, n: usize) -> bool {
        assert!(n < 2usize);
        let offs = 2usize + n * 8usize;
        let val = (self.0 >> offs) & 0x01;
        val != 0
    }
    #[doc = "Output compare fast enable"]
    #[inline(always)]
    pub const fn set_OCFE(&mut self, n: usize, val: bool) {
        assert!(n < 2usize);
        let offs = 2usize + n * 8usize;
        self.0 = (self.0 & !(0x01 << offs)) | (((val as u32) & 0x01) << offs);
    }
    #[doc = "Output compare preload enable"]
    #[must_use]
    #[inline(always)]
    pub const fn OCPE(&self, n: usize) -> bool {
        assert!(n < 2usize);
        let offs = 3usize + n * 8usize;
        let val = (self.0 >> offs) & 0x01;
        val != 0
    }
    #[doc = "Output compare preload enable"]
    #[inline(always)]
    pub const fn set_OCPE(&mut self, n: usize, val: bool) {
        assert!(n < 2usize);
        let offs = 3usize + n * 8usize;
        self.0 = (self.0 & !(0x01 << offs)) | (((val as u32) & 0x01) << offs);
    }
    #[doc = "Output compare mode"]
    #[must_use]
    #[inline(always)]
    pub const fn OCM(&self, n: usize) -> u8 {
        assert!(n < 2usize);
        let mut val = 0;
        let offs = 4usize + n * 8usize;
        val += (((self.0 >> offs) & 0x07) << 0usize);
        let offs = 16usize + n * 8usize;
        val += (((self.0 >> offs) & 0x01) << 3usize);
        val as u8
    }
    #[doc = "Output compare mode"]
    #[inline(always)]
    pub const fn set_OCM(&mut self, n: usize, val: u8) {
        assert!(n < 2usize);
        let offs = 4usize + n * 8usize;
        self.0 = (self.0 & !(0x07 << offs)) | (((val as u32 >> 0usize) & 0x07) << offs);
        let offs = 16usize + n * 8usize;
        self.0 = (self.0 & !(0x01 << offs)) | (((val as u32 >> 3usize) & 0x01) << offs);
    }
    #[doc = "Output compare clear enable"]
    #[must_use]
    #[inline(always)]
    pub const fn OCCE(&self, n: usize) -> bool {
        assert!(n < 2usize);
        let offs = 7usize + n * 8usize;
        let val = (self.0 >> offs) & 0x01;
        val != 0
    }
    #[doc = "Output compare clear enable"]
    #[inline(always)]
    pub const fn set_OCCE(&mut self, n: usize, val: bool) {
        assert!(n < 2usize);
        let offs = 7usize + n * 8usize;
        self.0 = (self.0 & !(0x01 << offs)) | (((val as u32) & 0x01) << offs);
    }
}
impl Default for TIM_CCMR_OUTPUT {
    #[inline(always)]
    fn default() -> TIM_CCMR_OUTPUT {
        TIM_CCMR_OUTPUT(0)
    }
}
impl core::fmt::Debug for TIM_CCMR_OUTPUT {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("TIM_CCMR_OUTPUT")
            .field("CCS[0]", &self.CCS(0usize))
            .field("CCS[1]", &self.CCS(1usize))
            .field("OCFE[0]", &self.OCFE(0usize))
            .field("OCFE[1]", &self.OCFE(1usize))
            .field("OCPE[0]", &self.OCPE(0usize))
            .field("OCPE[1]", &self.OCPE(1usize))
            .field("OCM[0]", &self.OCM(0usize))
            .field("OCM[1]", &self.OCM(1usize))
            .field("OCCE[0]", &self.OCCE(0usize))
            .field("OCCE[1]", &self.OCCE(1usize))
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for TIM_CCMR_OUTPUT {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "TIM_CCMR_OUTPUT {{ CCS[0]: {=u8:?}, CCS[1]: {=u8:?}, OCFE[0]: {=bool:?}, OCFE[1]: {=bool:?}, OCPE[0]: {=bool:?}, OCPE[1]: {=bool:?}, OCM[0]: {=u8:?}, OCM[1]: {=u8:?}, OCCE[0]: {=bool:?}, OCCE[1]: {=bool:?} }}",
            self.CCS(0usize),
            self.CCS(1usize),
            self.OCFE(0usize),
            self.OCFE(1usize),
            self.OCPE(0usize),
            self.OCPE(1usize),
            self.OCM(0usize),
            self.OCM(1usize),
            self.OCCE(0usize),
            self.OCCE(1usize)
        )
    }
}
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct TIM_CCR(pub u32);
impl TIM_CCR {
    #[doc = "Capture/compare value"]
    #[must_use]
    #[inline(always)]
    pub const fn CCR(&self) -> u32 {
        let val = (self.0 >> 0usize) & 0xffff_ffff;
        val as u32
    }
    #[doc = "Capture/compare value"]
    #[inline(always)]
    pub const fn set_CCR(&mut self, val: u32) {
        self.0 = (self.0 & !(0xffff_ffff << 0usize)) | (((val as u32) & 0xffff_ffff) << 0usize);
    }
}
impl Default for TIM_CCR {
    #[inline(always)]
    fn default() -> TIM_CCR {
        TIM_CCR(0)
    }
}
impl core::fmt::Debug for TIM_CCR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("TIM_CCR").field("CCR", &self.CCR()).finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for TIM_CCR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(f, "TIM_CCR {{ CCR: {=u32:?} }}", self.CCR())
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct TIM_CCR5(pub u32);
impl TIM_CCR5 {
    #[doc = "Capture/Compare 5 Value"]
    #[must_use]
    #[inline(always)]
    pub const fn CCR5(&self) -> u32 {
        let val = (self.0 >> 0usize) & 0x000f_ffff;
        val as u32
    }
    #[doc = "Capture/Compare 5 Value"]
    #[inline(always)]
    pub const fn set_CCR5(&mut self, val: u32) {
        self.0 = (self.0 & !(0x000f_ffff << 0usize)) | (((val as u32) & 0x000f_ffff) << 0usize);
    }
    #[doc = "Group Channel 5 and Channel 1"]
    #[must_use]
    #[inline(always)]
    pub const fn GC5C1(&self) -> bool {
        let val = (self.0 >> 29usize) & 0x01;
        val != 0
    }
    #[doc = "Group Channel 5 and Channel 1"]
    #[inline(always)]
    pub const fn set_GC5C1(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 29usize)) | (((val as u32) & 0x01) << 29usize);
    }
    #[doc = "Group Channel 5 and Channel 2"]
    #[must_use]
    #[inline(always)]
    pub const fn GC5C2(&self) -> bool {
        let val = (self.0 >> 30usize) & 0x01;
        val != 0
    }
    #[doc = "Group Channel 5 and Channel 2"]
    #[inline(always)]
    pub const fn set_GC5C2(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 30usize)) | (((val as u32) & 0x01) << 30usize);
    }
    #[doc = "Group Channel 5 and Channel 3"]
    #[must_use]
    #[inline(always)]
    pub const fn GC5C3(&self) -> bool {
        let val = (self.0 >> 31usize) & 0x01;
        val != 0
    }
    #[doc = "Group Channel 5 and Channel 3"]
    #[inline(always)]
    pub const fn set_GC5C3(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 31usize)) | (((val as u32) & 0x01) << 31usize);
    }
}
impl Default for TIM_CCR5 {
    #[inline(always)]
    fn default() -> TIM_CCR5 {
        TIM_CCR5(0)
    }
}
impl core::fmt::Debug for TIM_CCR5 {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("TIM_CCR5")
            .field("CCR5", &self.CCR5())
            .field("GC5C1", &self.GC5C1())
            .field("GC5C2", &self.GC5C2())
            .field("GC5C3", &self.GC5C3())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for TIM_CCR5 {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "TIM_CCR5 {{ CCR5: {=u32:?}, GC5C1: {=bool:?}, GC5C2: {=bool:?}, GC5C3: {=bool:?} }}",
            self.CCR5(),
            self.GC5C1(),
            self.GC5C2(),
            self.GC5C3()
        )
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct TIM_CCR6(pub u32);
impl TIM_CCR6 {
    #[doc = "Capture/Compare 6 Value"]
    #[must_use]
    #[inline(always)]
    pub const fn CCR6(&self) -> u32 {
        let val = (self.0 >> 0usize) & 0x000f_ffff;
        val as u32
    }
    #[doc = "Capture/Compare 6 Value"]
    #[inline(always)]
    pub const fn set_CCR6(&mut self, val: u32) {
        self.0 = (self.0 & !(0x000f_ffff << 0usize)) | (((val as u32) & 0x000f_ffff) << 0usize);
    }
}
impl Default for TIM_CCR6 {
    #[inline(always)]
    fn default() -> TIM_CCR6 {
        TIM_CCR6(0)
    }
}
impl core::fmt::Debug for TIM_CCR6 {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("TIM_CCR6")
            .field("CCR6", &self.CCR6())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for TIM_CCR6 {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(f, "TIM_CCR6 {{ CCR6: {=u32:?} }}", self.CCR6())
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct TIM_CNT(pub u32);
impl TIM_CNT {
    #[doc = "Counter Value"]
    #[must_use]
    #[inline(always)]
    pub const fn CNT(&self) -> u32 {
        let val = (self.0 >> 0usize) & 0xffff_ffff;
        val as u32
    }
    #[doc = "Counter Value"]
    #[inline(always)]
    pub const fn set_CNT(&mut self, val: u32) {
        self.0 = (self.0 & !(0xffff_ffff << 0usize)) | (((val as u32) & 0xffff_ffff) << 0usize);
    }
    #[doc = "Update interrupt flag copy (if UIFREMAP=1)"]
    #[must_use]
    #[inline(always)]
    pub const fn UIFCPY(&self) -> bool {
        let val = (self.0 >> 31usize) & 0x01;
        val != 0
    }
    #[doc = "Update interrupt flag copy (if UIFREMAP=1)"]
    #[inline(always)]
    pub const fn set_UIFCPY(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 31usize)) | (((val as u32) & 0x01) << 31usize);
    }
}
impl Default for TIM_CNT {
    #[inline(always)]
    fn default() -> TIM_CNT {
        TIM_CNT(0)
    }
}
impl core::fmt::Debug for TIM_CNT {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("TIM_CNT")
            .field("CNT", &self.CNT())
            .field("UIFCPY", &self.UIFCPY())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for TIM_CNT {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "TIM_CNT {{ CNT: {=u32:?}, UIFCPY: {=bool:?} }}",
            self.CNT(),
            self.UIFCPY()
        )
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct TIM_CR1(pub u32);
impl TIM_CR1 {
    #[doc = "Counter enable"]
    #[must_use]
    #[inline(always)]
    pub const fn CEN(&self) -> bool {
        let val = (self.0 >> 0usize) & 0x01;
        val != 0
    }
    #[doc = "Counter enable"]
    #[inline(always)]
    pub const fn set_CEN(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 0usize)) | (((val as u32) & 0x01) << 0usize);
    }
    #[doc = "Update disable"]
    #[must_use]
    #[inline(always)]
    pub const fn UDIS(&self) -> bool {
        let val = (self.0 >> 1usize) & 0x01;
        val != 0
    }
    #[doc = "Update disable"]
    #[inline(always)]
    pub const fn set_UDIS(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 1usize)) | (((val as u32) & 0x01) << 1usize);
    }
    #[doc = "Update request source"]
    #[must_use]
    #[inline(always)]
    pub const fn URS(&self) -> bool {
        let val = (self.0 >> 2usize) & 0x01;
        val != 0
    }
    #[doc = "Update request source"]
    #[inline(always)]
    pub const fn set_URS(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 2usize)) | (((val as u32) & 0x01) << 2usize);
    }
    #[doc = "One pulse mode"]
    #[must_use]
    #[inline(always)]
    pub const fn OPM(&self) -> bool {
        let val = (self.0 >> 3usize) & 0x01;
        val != 0
    }
    #[doc = "One pulse mode"]
    #[inline(always)]
    pub const fn set_OPM(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 3usize)) | (((val as u32) & 0x01) << 3usize);
    }
    #[doc = "Direction"]
    #[must_use]
    #[inline(always)]
    pub const fn DIR(&self) -> bool {
        let val = (self.0 >> 4usize) & 0x01;
        val != 0
    }
    #[doc = "Direction"]
    #[inline(always)]
    pub const fn set_DIR(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 4usize)) | (((val as u32) & 0x01) << 4usize);
    }
    #[doc = "CMS\\[1:0\\] bits (Center-aligned mode selection)"]
    #[must_use]
    #[inline(always)]
    pub const fn CMS(&self) -> u8 {
        let val = (self.0 >> 5usize) & 0x03;
        val as u8
    }
    #[doc = "CMS\\[1:0\\] bits (Center-aligned mode selection)"]
    #[inline(always)]
    pub const fn set_CMS(&mut self, val: u8) {
        self.0 = (self.0 & !(0x03 << 5usize)) | (((val as u32) & 0x03) << 5usize);
    }
    #[doc = "Auto-reload preload enable"]
    #[must_use]
    #[inline(always)]
    pub const fn ARPE(&self) -> bool {
        let val = (self.0 >> 7usize) & 0x01;
        val != 0
    }
    #[doc = "Auto-reload preload enable"]
    #[inline(always)]
    pub const fn set_ARPE(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 7usize)) | (((val as u32) & 0x01) << 7usize);
    }
    #[doc = "CKD\\[1:0\\] bits (clock division)"]
    #[must_use]
    #[inline(always)]
    pub const fn CKD(&self) -> u8 {
        let val = (self.0 >> 8usize) & 0x03;
        val as u8
    }
    #[doc = "CKD\\[1:0\\] bits (clock division)"]
    #[inline(always)]
    pub const fn set_CKD(&mut self, val: u8) {
        self.0 = (self.0 & !(0x03 << 8usize)) | (((val as u32) & 0x03) << 8usize);
    }
    #[doc = "Update interrupt flag remap"]
    #[must_use]
    #[inline(always)]
    pub const fn UIFREMAP(&self) -> bool {
        let val = (self.0 >> 11usize) & 0x01;
        val != 0
    }
    #[doc = "Update interrupt flag remap"]
    #[inline(always)]
    pub const fn set_UIFREMAP(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 11usize)) | (((val as u32) & 0x01) << 11usize);
    }
    #[doc = "Dithering enable"]
    #[must_use]
    #[inline(always)]
    pub const fn DITHEN(&self) -> bool {
        let val = (self.0 >> 12usize) & 0x01;
        val != 0
    }
    #[doc = "Dithering enable"]
    #[inline(always)]
    pub const fn set_DITHEN(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 12usize)) | (((val as u32) & 0x01) << 12usize);
    }
}
impl Default for TIM_CR1 {
    #[inline(always)]
    fn default() -> TIM_CR1 {
        TIM_CR1(0)
    }
}
impl core::fmt::Debug for TIM_CR1 {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("TIM_CR1")
            .field("CEN", &self.CEN())
            .field("UDIS", &self.UDIS())
            .field("URS", &self.URS())
            .field("OPM", &self.OPM())
            .field("DIR", &self.DIR())
            .field("CMS", &self.CMS())
            .field("ARPE", &self.ARPE())
            .field("CKD", &self.CKD())
            .field("UIFREMAP", &self.UIFREMAP())
            .field("DITHEN", &self.DITHEN())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for TIM_CR1 {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "TIM_CR1 {{ CEN: {=bool:?}, UDIS: {=bool:?}, URS: {=bool:?}, OPM: {=bool:?}, DIR: {=bool:?}, CMS: {=u8:?}, ARPE: {=bool:?}, CKD: {=u8:?}, UIFREMAP: {=bool:?}, DITHEN: {=bool:?} }}",
            self.CEN(),
            self.UDIS(),
            self.URS(),
            self.OPM(),
            self.DIR(),
            self.CMS(),
            self.ARPE(),
            self.CKD(),
            self.UIFREMAP(),
            self.DITHEN()
        )
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct TIM_CR2(pub u32);
impl TIM_CR2 {
    #[doc = "Capture/Compare Preloaded Control"]
    #[must_use]
    #[inline(always)]
    pub const fn CCPC(&self) -> bool {
        let val = (self.0 >> 0usize) & 0x01;
        val != 0
    }
    #[doc = "Capture/Compare Preloaded Control"]
    #[inline(always)]
    pub const fn set_CCPC(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 0usize)) | (((val as u32) & 0x01) << 0usize);
    }
    #[doc = "Capture/Compare Control Update Selection"]
    #[must_use]
    #[inline(always)]
    pub const fn CCUS(&self) -> bool {
        let val = (self.0 >> 2usize) & 0x01;
        val != 0
    }
    #[doc = "Capture/Compare Control Update Selection"]
    #[inline(always)]
    pub const fn set_CCUS(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 2usize)) | (((val as u32) & 0x01) << 2usize);
    }
    #[doc = "Capture/Compare DMA Selection"]
    #[must_use]
    #[inline(always)]
    pub const fn CCDS(&self) -> bool {
        let val = (self.0 >> 3usize) & 0x01;
        val != 0
    }
    #[doc = "Capture/Compare DMA Selection"]
    #[inline(always)]
    pub const fn set_CCDS(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 3usize)) | (((val as u32) & 0x01) << 3usize);
    }
    #[doc = "MMS\\[3:0\\] bits (Master Mode Selection)"]
    #[must_use]
    #[inline(always)]
    pub const fn MMS(&self) -> u8 {
        let mut val = 0;
        val += (((self.0 >> 4usize) & 0x07) << 0usize);
        val += (((self.0 >> 25usize) & 0x01) << 3usize);
        val as u8
    }
    #[doc = "MMS\\[3:0\\] bits (Master Mode Selection)"]
    #[inline(always)]
    pub const fn set_MMS(&mut self, val: u8) {
        self.0 = (self.0 & !(0x07 << 4usize)) | (((val as u32 >> 0usize) & 0x07) << 4usize);
        self.0 = (self.0 & !(0x01 << 25usize)) | (((val as u32 >> 3usize) & 0x01) << 25usize);
    }
    #[doc = "TI1 Selection"]
    #[must_use]
    #[inline(always)]
    pub const fn TI1S(&self) -> bool {
        let val = (self.0 >> 7usize) & 0x01;
        val != 0
    }
    #[doc = "TI1 Selection"]
    #[inline(always)]
    pub const fn set_TI1S(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 7usize)) | (((val as u32) & 0x01) << 7usize);
    }
    #[doc = "Output Idle state 1 (OC1 output)"]
    #[must_use]
    #[inline(always)]
    pub const fn OIS1(&self) -> bool {
        let val = (self.0 >> 8usize) & 0x01;
        val != 0
    }
    #[doc = "Output Idle state 1 (OC1 output)"]
    #[inline(always)]
    pub const fn set_OIS1(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 8usize)) | (((val as u32) & 0x01) << 8usize);
    }
    #[doc = "Output Idle state 1 (OC1N output)"]
    #[must_use]
    #[inline(always)]
    pub const fn OIS1N(&self) -> bool {
        let val = (self.0 >> 9usize) & 0x01;
        val != 0
    }
    #[doc = "Output Idle state 1 (OC1N output)"]
    #[inline(always)]
    pub const fn set_OIS1N(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 9usize)) | (((val as u32) & 0x01) << 9usize);
    }
    #[doc = "Output Idle state 2 (OC2 output)"]
    #[must_use]
    #[inline(always)]
    pub const fn OIS2(&self) -> bool {
        let val = (self.0 >> 10usize) & 0x01;
        val != 0
    }
    #[doc = "Output Idle state 2 (OC2 output)"]
    #[inline(always)]
    pub const fn set_OIS2(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 10usize)) | (((val as u32) & 0x01) << 10usize);
    }
    #[doc = "Output Idle state 2 (OC2N output)"]
    #[must_use]
    #[inline(always)]
    pub const fn OIS2N(&self) -> bool {
        let val = (self.0 >> 11usize) & 0x01;
        val != 0
    }
    #[doc = "Output Idle state 2 (OC2N output)"]
    #[inline(always)]
    pub const fn set_OIS2N(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 11usize)) | (((val as u32) & 0x01) << 11usize);
    }
    #[doc = "Output Idle state 3 (OC3 output)"]
    #[must_use]
    #[inline(always)]
    pub const fn OIS3(&self) -> bool {
        let val = (self.0 >> 12usize) & 0x01;
        val != 0
    }
    #[doc = "Output Idle state 3 (OC3 output)"]
    #[inline(always)]
    pub const fn set_OIS3(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 12usize)) | (((val as u32) & 0x01) << 12usize);
    }
    #[doc = "Output Idle state 3 (OC3N output)"]
    #[must_use]
    #[inline(always)]
    pub const fn OIS3N(&self) -> bool {
        let val = (self.0 >> 13usize) & 0x01;
        val != 0
    }
    #[doc = "Output Idle state 3 (OC3N output)"]
    #[inline(always)]
    pub const fn set_OIS3N(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 13usize)) | (((val as u32) & 0x01) << 13usize);
    }
    #[doc = "Output Idle state 4 (OC4 output)"]
    #[must_use]
    #[inline(always)]
    pub const fn OIS4(&self) -> bool {
        let val = (self.0 >> 14usize) & 0x01;
        val != 0
    }
    #[doc = "Output Idle state 4 (OC4 output)"]
    #[inline(always)]
    pub const fn set_OIS4(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 14usize)) | (((val as u32) & 0x01) << 14usize);
    }
    #[doc = "Output Idle state 4 (OC4N output)"]
    #[must_use]
    #[inline(always)]
    pub const fn OIS4N(&self) -> bool {
        let val = (self.0 >> 15usize) & 0x01;
        val != 0
    }
    #[doc = "Output Idle state 4 (OC4N output)"]
    #[inline(always)]
    pub const fn set_OIS4N(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 15usize)) | (((val as u32) & 0x01) << 15usize);
    }
    #[doc = "Output Idle state 5 (OC5 output)"]
    #[must_use]
    #[inline(always)]
    pub const fn OIS5(&self) -> bool {
        let val = (self.0 >> 16usize) & 0x01;
        val != 0
    }
    #[doc = "Output Idle state 5 (OC5 output)"]
    #[inline(always)]
    pub const fn set_OIS5(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 16usize)) | (((val as u32) & 0x01) << 16usize);
    }
    #[doc = "Output Idle state 6 (OC6 output)"]
    #[must_use]
    #[inline(always)]
    pub const fn OIS6(&self) -> bool {
        let val = (self.0 >> 18usize) & 0x01;
        val != 0
    }
    #[doc = "Output Idle state 6 (OC6 output)"]
    #[inline(always)]
    pub const fn set_OIS6(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 18usize)) | (((val as u32) & 0x01) << 18usize);
    }
    #[doc = "MMS\\[2:0\\] bits (Master Mode Selection)"]
    #[must_use]
    #[inline(always)]
    pub const fn MMS2(&self) -> u8 {
        let val = (self.0 >> 20usize) & 0x0f;
        val as u8
    }
    #[doc = "MMS\\[2:0\\] bits (Master Mode Selection)"]
    #[inline(always)]
    pub const fn set_MMS2(&mut self, val: u8) {
        self.0 = (self.0 & !(0x0f << 20usize)) | (((val as u32) & 0x0f) << 20usize);
    }
}
impl Default for TIM_CR2 {
    #[inline(always)]
    fn default() -> TIM_CR2 {
        TIM_CR2(0)
    }
}
impl core::fmt::Debug for TIM_CR2 {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("TIM_CR2")
            .field("CCPC", &self.CCPC())
            .field("CCUS", &self.CCUS())
            .field("CCDS", &self.CCDS())
            .field("MMS", &self.MMS())
            .field("TI1S", &self.TI1S())
            .field("OIS1", &self.OIS1())
            .field("OIS1N", &self.OIS1N())
            .field("OIS2", &self.OIS2())
            .field("OIS2N", &self.OIS2N())
            .field("OIS3", &self.OIS3())
            .field("OIS3N", &self.OIS3N())
            .field("OIS4", &self.OIS4())
            .field("OIS4N", &self.OIS4N())
            .field("OIS5", &self.OIS5())
            .field("OIS6", &self.OIS6())
            .field("MMS2", &self.MMS2())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for TIM_CR2 {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "TIM_CR2 {{ CCPC: {=bool:?}, CCUS: {=bool:?}, CCDS: {=bool:?}, MMS: {=u8:?}, TI1S: {=bool:?}, OIS1: {=bool:?}, OIS1N: {=bool:?}, OIS2: {=bool:?}, OIS2N: {=bool:?}, OIS3: {=bool:?}, OIS3N: {=bool:?}, OIS4: {=bool:?}, OIS4N: {=bool:?}, OIS5: {=bool:?}, OIS6: {=bool:?}, MMS2: {=u8:?} }}",
            self.CCPC(),
            self.CCUS(),
            self.CCDS(),
            self.MMS(),
            self.TI1S(),
            self.OIS1(),
            self.OIS1N(),
            self.OIS2(),
            self.OIS2N(),
            self.OIS3(),
            self.OIS3N(),
            self.OIS4(),
            self.OIS4N(),
            self.OIS5(),
            self.OIS6(),
            self.MMS2()
        )
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct TIM_DCR(pub u32);
impl TIM_DCR {
    #[doc = "DBA\\[4:0\\] bits (DMA Base Address)"]
    #[must_use]
    #[inline(always)]
    pub const fn DBA(&self) -> u8 {
        let val = (self.0 >> 0usize) & 0x1f;
        val as u8
    }
    #[doc = "DBA\\[4:0\\] bits (DMA Base Address)"]
    #[inline(always)]
    pub const fn set_DBA(&mut self, val: u8) {
        self.0 = (self.0 & !(0x1f << 0usize)) | (((val as u32) & 0x1f) << 0usize);
    }
    #[doc = "DBL\\[4:0\\] bits (DMA Burst Length)"]
    #[must_use]
    #[inline(always)]
    pub const fn DBL(&self) -> u8 {
        let val = (self.0 >> 8usize) & 0x1f;
        val as u8
    }
    #[doc = "DBL\\[4:0\\] bits (DMA Burst Length)"]
    #[inline(always)]
    pub const fn set_DBL(&mut self, val: u8) {
        self.0 = (self.0 & !(0x1f << 8usize)) | (((val as u32) & 0x1f) << 8usize);
    }
    #[doc = "DBSS\\[19:16\\] bits (DMA Burst Source Selection)"]
    #[must_use]
    #[inline(always)]
    pub const fn DBSS(&self) -> u8 {
        let val = (self.0 >> 16usize) & 0x0f;
        val as u8
    }
    #[doc = "DBSS\\[19:16\\] bits (DMA Burst Source Selection)"]
    #[inline(always)]
    pub const fn set_DBSS(&mut self, val: u8) {
        self.0 = (self.0 & !(0x0f << 16usize)) | (((val as u32) & 0x0f) << 16usize);
    }
}
impl Default for TIM_DCR {
    #[inline(always)]
    fn default() -> TIM_DCR {
        TIM_DCR(0)
    }
}
impl core::fmt::Debug for TIM_DCR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("TIM_DCR")
            .field("DBA", &self.DBA())
            .field("DBL", &self.DBL())
            .field("DBSS", &self.DBSS())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for TIM_DCR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "TIM_DCR {{ DBA: {=u8:?}, DBL: {=u8:?}, DBSS: {=u8:?} }}",
            self.DBA(),
            self.DBL(),
            self.DBSS()
        )
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct TIM_DIER(pub u32);
impl TIM_DIER {
    #[doc = "Update interrupt enable"]
    #[must_use]
    #[inline(always)]
    pub const fn UIE(&self) -> bool {
        let val = (self.0 >> 0usize) & 0x01;
        val != 0
    }
    #[doc = "Update interrupt enable"]
    #[inline(always)]
    pub const fn set_UIE(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 0usize)) | (((val as u32) & 0x01) << 0usize);
    }
    #[doc = "Capture/Compare interrupt enable"]
    #[must_use]
    #[inline(always)]
    pub const fn CCIE(&self, n: usize) -> bool {
        assert!(n < 4usize);
        let offs = 1usize + n * 1usize;
        let val = (self.0 >> offs) & 0x01;
        val != 0
    }
    #[doc = "Capture/Compare interrupt enable"]
    #[inline(always)]
    pub const fn set_CCIE(&mut self, n: usize, val: bool) {
        assert!(n < 4usize);
        let offs = 1usize + n * 1usize;
        self.0 = (self.0 & !(0x01 << offs)) | (((val as u32) & 0x01) << offs);
    }
    #[doc = "COM interrupt enable"]
    #[must_use]
    #[inline(always)]
    pub const fn COMIE(&self) -> bool {
        let val = (self.0 >> 5usize) & 0x01;
        val != 0
    }
    #[doc = "COM interrupt enable"]
    #[inline(always)]
    pub const fn set_COMIE(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 5usize)) | (((val as u32) & 0x01) << 5usize);
    }
    #[doc = "Trigger interrupt enable"]
    #[must_use]
    #[inline(always)]
    pub const fn TIE(&self) -> bool {
        let val = (self.0 >> 6usize) & 0x01;
        val != 0
    }
    #[doc = "Trigger interrupt enable"]
    #[inline(always)]
    pub const fn set_TIE(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 6usize)) | (((val as u32) & 0x01) << 6usize);
    }
    #[doc = "Break interrupt enable"]
    #[must_use]
    #[inline(always)]
    pub const fn BIE(&self) -> bool {
        let val = (self.0 >> 7usize) & 0x01;
        val != 0
    }
    #[doc = "Break interrupt enable"]
    #[inline(always)]
    pub const fn set_BIE(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 7usize)) | (((val as u32) & 0x01) << 7usize);
    }
    #[doc = "Update DMA request enable"]
    #[must_use]
    #[inline(always)]
    pub const fn UDE(&self) -> bool {
        let val = (self.0 >> 8usize) & 0x01;
        val != 0
    }
    #[doc = "Update DMA request enable"]
    #[inline(always)]
    pub const fn set_UDE(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 8usize)) | (((val as u32) & 0x01) << 8usize);
    }
    #[doc = "Capture/Compare DMA request enable"]
    #[must_use]
    #[inline(always)]
    pub const fn CCDE(&self, n: usize) -> bool {
        assert!(n < 4usize);
        let offs = 9usize + n * 1usize;
        let val = (self.0 >> offs) & 0x01;
        val != 0
    }
    #[doc = "Capture/Compare DMA request enable"]
    #[inline(always)]
    pub const fn set_CCDE(&mut self, n: usize, val: bool) {
        assert!(n < 4usize);
        let offs = 9usize + n * 1usize;
        self.0 = (self.0 & !(0x01 << offs)) | (((val as u32) & 0x01) << offs);
    }
    #[doc = "COM DMA request enable"]
    #[must_use]
    #[inline(always)]
    pub const fn COMDE(&self) -> bool {
        let val = (self.0 >> 13usize) & 0x01;
        val != 0
    }
    #[doc = "COM DMA request enable"]
    #[inline(always)]
    pub const fn set_COMDE(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 13usize)) | (((val as u32) & 0x01) << 13usize);
    }
    #[doc = "Trigger DMA request enable"]
    #[must_use]
    #[inline(always)]
    pub const fn TDE(&self) -> bool {
        let val = (self.0 >> 14usize) & 0x01;
        val != 0
    }
    #[doc = "Trigger DMA request enable"]
    #[inline(always)]
    pub const fn set_TDE(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 14usize)) | (((val as u32) & 0x01) << 14usize);
    }
    #[doc = "Encoder index interrupt enable"]
    #[must_use]
    #[inline(always)]
    pub const fn IDXIE(&self) -> bool {
        let val = (self.0 >> 20usize) & 0x01;
        val != 0
    }
    #[doc = "Encoder index interrupt enable"]
    #[inline(always)]
    pub const fn set_IDXIE(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 20usize)) | (((val as u32) & 0x01) << 20usize);
    }
    #[doc = "Encoder direction change interrupt enable"]
    #[must_use]
    #[inline(always)]
    pub const fn DIRIE(&self) -> bool {
        let val = (self.0 >> 21usize) & 0x01;
        val != 0
    }
    #[doc = "Encoder direction change interrupt enable"]
    #[inline(always)]
    pub const fn set_DIRIE(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 21usize)) | (((val as u32) & 0x01) << 21usize);
    }
    #[doc = "Encoder index error enable"]
    #[must_use]
    #[inline(always)]
    pub const fn IERRIE(&self) -> bool {
        let val = (self.0 >> 22usize) & 0x01;
        val != 0
    }
    #[doc = "Encoder index error enable"]
    #[inline(always)]
    pub const fn set_IERRIE(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 22usize)) | (((val as u32) & 0x01) << 22usize);
    }
    #[doc = "Encoder transition error enable"]
    #[must_use]
    #[inline(always)]
    pub const fn TERRIE(&self) -> bool {
        let val = (self.0 >> 23usize) & 0x01;
        val != 0
    }
    #[doc = "Encoder transition error enable"]
    #[inline(always)]
    pub const fn set_TERRIE(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 23usize)) | (((val as u32) & 0x01) << 23usize);
    }
}
impl Default for TIM_DIER {
    #[inline(always)]
    fn default() -> TIM_DIER {
        TIM_DIER(0)
    }
}
impl core::fmt::Debug for TIM_DIER {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("TIM_DIER")
            .field("UIE", &self.UIE())
            .field("CCIE[0]", &self.CCIE(0usize))
            .field("CCIE[1]", &self.CCIE(1usize))
            .field("CCIE[2]", &self.CCIE(2usize))
            .field("CCIE[3]", &self.CCIE(3usize))
            .field("COMIE", &self.COMIE())
            .field("TIE", &self.TIE())
            .field("BIE", &self.BIE())
            .field("UDE", &self.UDE())
            .field("CCDE[0]", &self.CCDE(0usize))
            .field("CCDE[1]", &self.CCDE(1usize))
            .field("CCDE[2]", &self.CCDE(2usize))
            .field("CCDE[3]", &self.CCDE(3usize))
            .field("COMDE", &self.COMDE())
            .field("TDE", &self.TDE())
            .field("IDXIE", &self.IDXIE())
            .field("DIRIE", &self.DIRIE())
            .field("IERRIE", &self.IERRIE())
            .field("TERRIE", &self.TERRIE())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for TIM_DIER {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "TIM_DIER {{ UIE: {=bool:?}, CCIE[0]: {=bool:?}, CCIE[1]: {=bool:?}, CCIE[2]: {=bool:?}, CCIE[3]: {=bool:?}, COMIE: {=bool:?}, TIE: {=bool:?}, BIE: {=bool:?}, UDE: {=bool:?}, CCDE[0]: {=bool:?}, CCDE[1]: {=bool:?}, CCDE[2]: {=bool:?}, CCDE[3]: {=bool:?}, COMDE: {=bool:?}, TDE: {=bool:?}, IDXIE: {=bool:?}, DIRIE: {=bool:?}, IERRIE: {=bool:?}, TERRIE: {=bool:?} }}",
            self.UIE(),
            self.CCIE(0usize),
            self.CCIE(1usize),
            self.CCIE(2usize),
            self.CCIE(3usize),
            self.COMIE(),
            self.TIE(),
            self.BIE(),
            self.UDE(),
            self.CCDE(0usize),
            self.CCDE(1usize),
            self.CCDE(2usize),
            self.CCDE(3usize),
            self.COMDE(),
            self.TDE(),
            self.IDXIE(),
            self.DIRIE(),
            self.IERRIE(),
            self.TERRIE()
        )
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct TIM_DMAR(pub u32);
impl TIM_DMAR {
    #[doc = "DMA register for burst accesses"]
    #[must_use]
    #[inline(always)]
    pub const fn DMAB(&self) -> u32 {
        let val = (self.0 >> 0usize) & 0xffff_ffff;
        val as u32
    }
    #[doc = "DMA register for burst accesses"]
    #[inline(always)]
    pub const fn set_DMAB(&mut self, val: u32) {
        self.0 = (self.0 & !(0xffff_ffff << 0usize)) | (((val as u32) & 0xffff_ffff) << 0usize);
    }
}
impl Default for TIM_DMAR {
    #[inline(always)]
    fn default() -> TIM_DMAR {
        TIM_DMAR(0)
    }
}
impl core::fmt::Debug for TIM_DMAR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("TIM_DMAR")
            .field("DMAB", &self.DMAB())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for TIM_DMAR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(f, "TIM_DMAR {{ DMAB: {=u32:?} }}", self.DMAB())
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct TIM_DTR2(pub u32);
impl TIM_DTR2 {
    #[doc = "DTGF\\[7:0\\] bits (Deadtime falling edge generator setup)"]
    #[must_use]
    #[inline(always)]
    pub const fn DTGF(&self) -> u8 {
        let val = (self.0 >> 0usize) & 0xff;
        val as u8
    }
    #[doc = "DTGF\\[7:0\\] bits (Deadtime falling edge generator setup)"]
    #[inline(always)]
    pub const fn set_DTGF(&mut self, val: u8) {
        self.0 = (self.0 & !(0xff << 0usize)) | (((val as u32) & 0xff) << 0usize);
    }
    #[doc = "Deadtime asymmetric enable"]
    #[must_use]
    #[inline(always)]
    pub const fn DTAE(&self) -> bool {
        let val = (self.0 >> 16usize) & 0x01;
        val != 0
    }
    #[doc = "Deadtime asymmetric enable"]
    #[inline(always)]
    pub const fn set_DTAE(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 16usize)) | (((val as u32) & 0x01) << 16usize);
    }
    #[doc = "Deadtime prelaod enable"]
    #[must_use]
    #[inline(always)]
    pub const fn DTPE(&self) -> bool {
        let val = (self.0 >> 17usize) & 0x01;
        val != 0
    }
    #[doc = "Deadtime prelaod enable"]
    #[inline(always)]
    pub const fn set_DTPE(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 17usize)) | (((val as u32) & 0x01) << 17usize);
    }
}
impl Default for TIM_DTR2 {
    #[inline(always)]
    fn default() -> TIM_DTR2 {
        TIM_DTR2(0)
    }
}
impl core::fmt::Debug for TIM_DTR2 {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("TIM_DTR2")
            .field("DTGF", &self.DTGF())
            .field("DTAE", &self.DTAE())
            .field("DTPE", &self.DTPE())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for TIM_DTR2 {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "TIM_DTR2 {{ DTGF: {=u8:?}, DTAE: {=bool:?}, DTPE: {=bool:?} }}",
            self.DTGF(),
            self.DTAE(),
            self.DTPE()
        )
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct TIM_ECR(pub u32);
impl TIM_ECR {
    #[doc = "Index enable"]
    #[must_use]
    #[inline(always)]
    pub const fn IE(&self) -> bool {
        let val = (self.0 >> 0usize) & 0x01;
        val != 0
    }
    #[doc = "Index enable"]
    #[inline(always)]
    pub const fn set_IE(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 0usize)) | (((val as u32) & 0x01) << 0usize);
    }
    #[doc = "IDIR\\[1:0\\] bits (Index direction)"]
    #[must_use]
    #[inline(always)]
    pub const fn IDIR(&self) -> u8 {
        let val = (self.0 >> 1usize) & 0x03;
        val as u8
    }
    #[doc = "IDIR\\[1:0\\] bits (Index direction)"]
    #[inline(always)]
    pub const fn set_IDIR(&mut self, val: u8) {
        self.0 = (self.0 & !(0x03 << 1usize)) | (((val as u32) & 0x03) << 1usize);
    }
    #[doc = "IBLK\\[1:0\\] bits (Index blanking)"]
    #[must_use]
    #[inline(always)]
    pub const fn IBLK(&self) -> u8 {
        let val = (self.0 >> 3usize) & 0x03;
        val as u8
    }
    #[doc = "IBLK\\[1:0\\] bits (Index blanking)"]
    #[inline(always)]
    pub const fn set_IBLK(&mut self, val: u8) {
        self.0 = (self.0 & !(0x03 << 3usize)) | (((val as u32) & 0x03) << 3usize);
    }
    #[doc = "First index enable"]
    #[must_use]
    #[inline(always)]
    pub const fn FIDX(&self) -> bool {
        let val = (self.0 >> 5usize) & 0x01;
        val != 0
    }
    #[doc = "First index enable"]
    #[inline(always)]
    pub const fn set_FIDX(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 5usize)) | (((val as u32) & 0x01) << 5usize);
    }
    #[doc = "IPOS\\[1:0\\] bits (Index positioning)"]
    #[must_use]
    #[inline(always)]
    pub const fn IPOS(&self) -> u8 {
        let val = (self.0 >> 6usize) & 0x03;
        val as u8
    }
    #[doc = "IPOS\\[1:0\\] bits (Index positioning)"]
    #[inline(always)]
    pub const fn set_IPOS(&mut self, val: u8) {
        self.0 = (self.0 & !(0x03 << 6usize)) | (((val as u32) & 0x03) << 6usize);
    }
    #[doc = "PW\\[7:0\\] bits (Pulse width)"]
    #[must_use]
    #[inline(always)]
    pub const fn PW(&self) -> u8 {
        let val = (self.0 >> 16usize) & 0xff;
        val as u8
    }
    #[doc = "PW\\[7:0\\] bits (Pulse width)"]
    #[inline(always)]
    pub const fn set_PW(&mut self, val: u8) {
        self.0 = (self.0 & !(0xff << 16usize)) | (((val as u32) & 0xff) << 16usize);
    }
    #[doc = "PWPRSC\\[2:0\\] bits (Pulse width prescaler)"]
    #[must_use]
    #[inline(always)]
    pub const fn PWPRSC(&self) -> u8 {
        let val = (self.0 >> 24usize) & 0x07;
        val as u8
    }
    #[doc = "PWPRSC\\[2:0\\] bits (Pulse width prescaler)"]
    #[inline(always)]
    pub const fn set_PWPRSC(&mut self, val: u8) {
        self.0 = (self.0 & !(0x07 << 24usize)) | (((val as u32) & 0x07) << 24usize);
    }
}
impl Default for TIM_ECR {
    #[inline(always)]
    fn default() -> TIM_ECR {
        TIM_ECR(0)
    }
}
impl core::fmt::Debug for TIM_ECR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("TIM_ECR")
            .field("IE", &self.IE())
            .field("IDIR", &self.IDIR())
            .field("IBLK", &self.IBLK())
            .field("FIDX", &self.FIDX())
            .field("IPOS", &self.IPOS())
            .field("PW", &self.PW())
            .field("PWPRSC", &self.PWPRSC())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for TIM_ECR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "TIM_ECR {{ IE: {=bool:?}, IDIR: {=u8:?}, IBLK: {=u8:?}, FIDX: {=bool:?}, IPOS: {=u8:?}, PW: {=u8:?}, PWPRSC: {=u8:?} }}",
            self.IE(),
            self.IDIR(),
            self.IBLK(),
            self.FIDX(),
            self.IPOS(),
            self.PW(),
            self.PWPRSC()
        )
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct TIM_EGR(pub u32);
impl TIM_EGR {
    #[doc = "Update Generation"]
    #[must_use]
    #[inline(always)]
    pub const fn UG(&self) -> bool {
        let val = (self.0 >> 0usize) & 0x01;
        val != 0
    }
    #[doc = "Update Generation"]
    #[inline(always)]
    pub const fn set_UG(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 0usize)) | (((val as u32) & 0x01) << 0usize);
    }
    #[doc = "Capture/Compare 1 Generation"]
    #[must_use]
    #[inline(always)]
    pub const fn CC1G(&self) -> bool {
        let val = (self.0 >> 1usize) & 0x01;
        val != 0
    }
    #[doc = "Capture/Compare 1 Generation"]
    #[inline(always)]
    pub const fn set_CC1G(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 1usize)) | (((val as u32) & 0x01) << 1usize);
    }
    #[doc = "Capture/Compare 2 Generation"]
    #[must_use]
    #[inline(always)]
    pub const fn CC2G(&self) -> bool {
        let val = (self.0 >> 2usize) & 0x01;
        val != 0
    }
    #[doc = "Capture/Compare 2 Generation"]
    #[inline(always)]
    pub const fn set_CC2G(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 2usize)) | (((val as u32) & 0x01) << 2usize);
    }
    #[doc = "Capture/Compare 3 Generation"]
    #[must_use]
    #[inline(always)]
    pub const fn CC3G(&self) -> bool {
        let val = (self.0 >> 3usize) & 0x01;
        val != 0
    }
    #[doc = "Capture/Compare 3 Generation"]
    #[inline(always)]
    pub const fn set_CC3G(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 3usize)) | (((val as u32) & 0x01) << 3usize);
    }
    #[doc = "Capture/Compare 4 Generation"]
    #[must_use]
    #[inline(always)]
    pub const fn CC4G(&self) -> bool {
        let val = (self.0 >> 4usize) & 0x01;
        val != 0
    }
    #[doc = "Capture/Compare 4 Generation"]
    #[inline(always)]
    pub const fn set_CC4G(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 4usize)) | (((val as u32) & 0x01) << 4usize);
    }
    #[doc = "Capture/Compare Control Update Generation"]
    #[must_use]
    #[inline(always)]
    pub const fn COMG(&self) -> bool {
        let val = (self.0 >> 5usize) & 0x01;
        val != 0
    }
    #[doc = "Capture/Compare Control Update Generation"]
    #[inline(always)]
    pub const fn set_COMG(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 5usize)) | (((val as u32) & 0x01) << 5usize);
    }
    #[doc = "Trigger Generation"]
    #[must_use]
    #[inline(always)]
    pub const fn TG(&self) -> bool {
        let val = (self.0 >> 6usize) & 0x01;
        val != 0
    }
    #[doc = "Trigger Generation"]
    #[inline(always)]
    pub const fn set_TG(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 6usize)) | (((val as u32) & 0x01) << 6usize);
    }
    #[doc = "Break Generation"]
    #[must_use]
    #[inline(always)]
    pub const fn BG(&self) -> bool {
        let val = (self.0 >> 7usize) & 0x01;
        val != 0
    }
    #[doc = "Break Generation"]
    #[inline(always)]
    pub const fn set_BG(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 7usize)) | (((val as u32) & 0x01) << 7usize);
    }
    #[doc = "Break 2 Generation"]
    #[must_use]
    #[inline(always)]
    pub const fn B2G(&self) -> bool {
        let val = (self.0 >> 8usize) & 0x01;
        val != 0
    }
    #[doc = "Break 2 Generation"]
    #[inline(always)]
    pub const fn set_B2G(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 8usize)) | (((val as u32) & 0x01) << 8usize);
    }
}
impl Default for TIM_EGR {
    #[inline(always)]
    fn default() -> TIM_EGR {
        TIM_EGR(0)
    }
}
impl core::fmt::Debug for TIM_EGR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("TIM_EGR")
            .field("UG", &self.UG())
            .field("CC1G", &self.CC1G())
            .field("CC2G", &self.CC2G())
            .field("CC3G", &self.CC3G())
            .field("CC4G", &self.CC4G())
            .field("COMG", &self.COMG())
            .field("TG", &self.TG())
            .field("BG", &self.BG())
            .field("B2G", &self.B2G())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for TIM_EGR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "TIM_EGR {{ UG: {=bool:?}, CC1G: {=bool:?}, CC2G: {=bool:?}, CC3G: {=bool:?}, CC4G: {=bool:?}, COMG: {=bool:?}, TG: {=bool:?}, BG: {=bool:?}, B2G: {=bool:?} }}",
            self.UG(),
            self.CC1G(),
            self.CC2G(),
            self.CC3G(),
            self.CC4G(),
            self.COMG(),
            self.TG(),
            self.BG(),
            self.B2G()
        )
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct TIM_HWCFGR1(pub u32);
impl TIM_HWCFGR1 {
    #[doc = "Number of capture / compare channel"]
    #[must_use]
    #[inline(always)]
    pub const fn NB_OF_CC(&self) -> u8 {
        let val = (self.0 >> 0usize) & 0x0f;
        val as u8
    }
    #[doc = "Number of capture / compare channel"]
    #[inline(always)]
    pub const fn set_NB_OF_CC(&mut self, val: u8) {
        self.0 = (self.0 & !(0x0f << 0usize)) | (((val as u32) & 0x0f) << 0usize);
    }
    #[doc = "Number of complementary outputs and dead-time generators"]
    #[must_use]
    #[inline(always)]
    pub const fn NB_OF_DT(&self) -> u8 {
        let val = (self.0 >> 4usize) & 0x0f;
        val as u8
    }
    #[doc = "Number of complementary outputs and dead-time generators"]
    #[inline(always)]
    pub const fn set_NB_OF_DT(&mut self, val: u8) {
        self.0 = (self.0 & !(0x0f << 4usize)) | (((val as u32) & 0x0f) << 4usize);
    }
    #[doc = "Number of synchronization module"]
    #[must_use]
    #[inline(always)]
    pub const fn NB_OF_SM(&self) -> u8 {
        let val = (self.0 >> 8usize) & 0x0f;
        val as u8
    }
    #[doc = "Number of synchronization module"]
    #[inline(always)]
    pub const fn set_NB_OF_SM(&mut self, val: u8) {
        self.0 = (self.0 & !(0x0f << 8usize)) | (((val as u32) & 0x0f) << 8usize);
    }
    #[doc = "Repetition counter implementation"]
    #[must_use]
    #[inline(always)]
    pub const fn RCR_IMPL(&self) -> u8 {
        let val = (self.0 >> 12usize) & 0x0f;
        val as u8
    }
    #[doc = "Repetition counter implementation"]
    #[inline(always)]
    pub const fn set_RCR_IMPL(&mut self, val: u8) {
        self.0 = (self.0 & !(0x0f << 12usize)) | (((val as u32) & 0x0f) << 12usize);
    }
    #[doc = "External trigger implementation"]
    #[must_use]
    #[inline(always)]
    pub const fn ETR_IMPL(&self) -> u8 {
        let val = (self.0 >> 16usize) & 0x0f;
        val as u8
    }
    #[doc = "External trigger implementation"]
    #[inline(always)]
    pub const fn set_ETR_IMPL(&mut self, val: u8) {
        self.0 = (self.0 & !(0x0f << 16usize)) | (((val as u32) & 0x0f) << 16usize);
    }
    #[doc = "Break circuit implementation"]
    #[must_use]
    #[inline(always)]
    pub const fn BK_IMPL(&self) -> u8 {
        let val = (self.0 >> 20usize) & 0x0f;
        val as u8
    }
    #[doc = "Break circuit implementation"]
    #[inline(always)]
    pub const fn set_BK_IMPL(&mut self, val: u8) {
        self.0 = (self.0 & !(0x0f << 20usize)) | (((val as u32) & 0x0f) << 20usize);
    }
    #[doc = "DMA features implementation"]
    #[must_use]
    #[inline(always)]
    pub const fn DMA_IMPL(&self) -> u8 {
        let val = (self.0 >> 24usize) & 0x0f;
        val as u8
    }
    #[doc = "DMA features implementation"]
    #[inline(always)]
    pub const fn set_DMA_IMPL(&mut self, val: u8) {
        self.0 = (self.0 & !(0x0f << 24usize)) | (((val as u32) & 0x0f) << 24usize);
    }
    #[doc = "Counter direction"]
    #[must_use]
    #[inline(always)]
    pub const fn CNT_DIR(&self) -> u8 {
        let val = (self.0 >> 28usize) & 0x0f;
        val as u8
    }
    #[doc = "Counter direction"]
    #[inline(always)]
    pub const fn set_CNT_DIR(&mut self, val: u8) {
        self.0 = (self.0 & !(0x0f << 28usize)) | (((val as u32) & 0x0f) << 28usize);
    }
}
impl Default for TIM_HWCFGR1 {
    #[inline(always)]
    fn default() -> TIM_HWCFGR1 {
        TIM_HWCFGR1(0)
    }
}
impl core::fmt::Debug for TIM_HWCFGR1 {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("TIM_HWCFGR1")
            .field("NB_OF_CC", &self.NB_OF_CC())
            .field("NB_OF_DT", &self.NB_OF_DT())
            .field("NB_OF_SM", &self.NB_OF_SM())
            .field("RCR_IMPL", &self.RCR_IMPL())
            .field("ETR_IMPL", &self.ETR_IMPL())
            .field("BK_IMPL", &self.BK_IMPL())
            .field("DMA_IMPL", &self.DMA_IMPL())
            .field("CNT_DIR", &self.CNT_DIR())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for TIM_HWCFGR1 {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "TIM_HWCFGR1 {{ NB_OF_CC: {=u8:?}, NB_OF_DT: {=u8:?}, NB_OF_SM: {=u8:?}, RCR_IMPL: {=u8:?}, ETR_IMPL: {=u8:?}, BK_IMPL: {=u8:?}, DMA_IMPL: {=u8:?}, CNT_DIR: {=u8:?} }}",
            self.NB_OF_CC(),
            self.NB_OF_DT(),
            self.NB_OF_SM(),
            self.RCR_IMPL(),
            self.ETR_IMPL(),
            self.BK_IMPL(),
            self.DMA_IMPL(),
            self.CNT_DIR()
        )
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct TIM_HWCFGR2(pub u32);
impl TIM_HWCFGR2 {
    #[doc = "Option register number"]
    #[must_use]
    #[inline(always)]
    pub const fn PSC_LINEAR(&self) -> u8 {
        let val = (self.0 >> 0usize) & 0x0f;
        val as u8
    }
    #[doc = "Option register number"]
    #[inline(always)]
    pub const fn set_PSC_LINEAR(&mut self, val: u8) {
        self.0 = (self.0 & !(0x0f << 0usize)) | (((val as u32) & 0x0f) << 0usize);
    }
    #[doc = "Prescaler width"]
    #[must_use]
    #[inline(always)]
    pub const fn PSC_WIDTH16(&self) -> u8 {
        let val = (self.0 >> 4usize) & 0x0f;
        val as u8
    }
    #[doc = "Prescaler width"]
    #[inline(always)]
    pub const fn set_PSC_WIDTH16(&mut self, val: u8) {
        self.0 = (self.0 & !(0x0f << 4usize)) | (((val as u32) & 0x0f) << 4usize);
    }
    #[doc = "Counter width"]
    #[must_use]
    #[inline(always)]
    pub const fn CNT_WIDTH(&self) -> u8 {
        let val = (self.0 >> 8usize) & 0xff;
        val as u8
    }
    #[doc = "Counter width"]
    #[inline(always)]
    pub const fn set_CNT_WIDTH(&mut self, val: u8) {
        self.0 = (self.0 & !(0xff << 8usize)) | (((val as u32) & 0xff) << 8usize);
    }
    #[doc = "Option register number"]
    #[must_use]
    #[inline(always)]
    pub const fn OPTIONREG_OUT(&self) -> u8 {
        let val = (self.0 >> 16usize) & 0xff;
        val as u8
    }
    #[doc = "Option register number"]
    #[inline(always)]
    pub const fn set_OPTIONREG_OUT(&mut self, val: u8) {
        self.0 = (self.0 & !(0xff << 16usize)) | (((val as u32) & 0xff) << 16usize);
    }
}
impl Default for TIM_HWCFGR2 {
    #[inline(always)]
    fn default() -> TIM_HWCFGR2 {
        TIM_HWCFGR2(0)
    }
}
impl core::fmt::Debug for TIM_HWCFGR2 {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("TIM_HWCFGR2")
            .field("PSC_LINEAR", &self.PSC_LINEAR())
            .field("PSC_WIDTH16", &self.PSC_WIDTH16())
            .field("CNT_WIDTH", &self.CNT_WIDTH())
            .field("OPTIONREG_OUT", &self.OPTIONREG_OUT())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for TIM_HWCFGR2 {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "TIM_HWCFGR2 {{ PSC_LINEAR: {=u8:?}, PSC_WIDTH16: {=u8:?}, CNT_WIDTH: {=u8:?}, OPTIONREG_OUT: {=u8:?} }}",
            self.PSC_LINEAR(),
            self.PSC_WIDTH16(),
            self.CNT_WIDTH(),
            self.OPTIONREG_OUT()
        )
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct TIM_IPIDR(pub u32);
impl TIM_IPIDR {
    #[doc = "TIM ID"]
    #[must_use]
    #[inline(always)]
    pub const fn ID(&self) -> u32 {
        let val = (self.0 >> 0usize) & 0xffff_ffff;
        val as u32
    }
    #[doc = "TIM ID"]
    #[inline(always)]
    pub const fn set_ID(&mut self, val: u32) {
        self.0 = (self.0 & !(0xffff_ffff << 0usize)) | (((val as u32) & 0xffff_ffff) << 0usize);
    }
}
impl Default for TIM_IPIDR {
    #[inline(always)]
    fn default() -> TIM_IPIDR {
        TIM_IPIDR(0)
    }
}
impl core::fmt::Debug for TIM_IPIDR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("TIM_IPIDR").field("ID", &self.ID()).finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for TIM_IPIDR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(f, "TIM_IPIDR {{ ID: {=u32:?} }}", self.ID())
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct TIM_PSC(pub u32);
impl TIM_PSC {
    #[doc = "Prescaler Value"]
    #[must_use]
    #[inline(always)]
    pub const fn PSC(&self) -> u16 {
        let val = (self.0 >> 0usize) & 0xffff;
        val as u16
    }
    #[doc = "Prescaler Value"]
    #[inline(always)]
    pub const fn set_PSC(&mut self, val: u16) {
        self.0 = (self.0 & !(0xffff << 0usize)) | (((val as u32) & 0xffff) << 0usize);
    }
}
impl Default for TIM_PSC {
    #[inline(always)]
    fn default() -> TIM_PSC {
        TIM_PSC(0)
    }
}
impl core::fmt::Debug for TIM_PSC {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("TIM_PSC").field("PSC", &self.PSC()).finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for TIM_PSC {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(f, "TIM_PSC {{ PSC: {=u16:?} }}", self.PSC())
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct TIM_RCR(pub u32);
impl TIM_RCR {
    #[doc = "Repetition Counter Value"]
    #[must_use]
    #[inline(always)]
    pub const fn REP(&self) -> u16 {
        let val = (self.0 >> 0usize) & 0xffff;
        val as u16
    }
    #[doc = "Repetition Counter Value"]
    #[inline(always)]
    pub const fn set_REP(&mut self, val: u16) {
        self.0 = (self.0 & !(0xffff << 0usize)) | (((val as u32) & 0xffff) << 0usize);
    }
}
impl Default for TIM_RCR {
    #[inline(always)]
    fn default() -> TIM_RCR {
        TIM_RCR(0)
    }
}
impl core::fmt::Debug for TIM_RCR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("TIM_RCR").field("REP", &self.REP()).finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for TIM_RCR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(f, "TIM_RCR {{ REP: {=u16:?} }}", self.REP())
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct TIM_SIDR(pub u32);
impl TIM_SIDR {
    #[doc = "TIM Size ID"]
    #[must_use]
    #[inline(always)]
    pub const fn SID(&self) -> u32 {
        let val = (self.0 >> 0usize) & 0xffff_ffff;
        val as u32
    }
    #[doc = "TIM Size ID"]
    #[inline(always)]
    pub const fn set_SID(&mut self, val: u32) {
        self.0 = (self.0 & !(0xffff_ffff << 0usize)) | (((val as u32) & 0xffff_ffff) << 0usize);
    }
}
impl Default for TIM_SIDR {
    #[inline(always)]
    fn default() -> TIM_SIDR {
        TIM_SIDR(0)
    }
}
impl core::fmt::Debug for TIM_SIDR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("TIM_SIDR")
            .field("SID", &self.SID())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for TIM_SIDR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(f, "TIM_SIDR {{ SID: {=u32:?} }}", self.SID())
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct TIM_SMCR(pub u32);
impl TIM_SMCR {
    #[doc = "SMS\\[2:0\\] bits (Slave mode selection)"]
    #[must_use]
    #[inline(always)]
    pub const fn SMS(&self) -> u8 {
        let mut val = 0;
        val += (((self.0 >> 0usize) & 0x07) << 0usize);
        val += (((self.0 >> 16usize) & 0x01) << 3usize);
        val as u8
    }
    #[doc = "SMS\\[2:0\\] bits (Slave mode selection)"]
    #[inline(always)]
    pub const fn set_SMS(&mut self, val: u8) {
        self.0 = (self.0 & !(0x07 << 0usize)) | (((val as u32 >> 0usize) & 0x07) << 0usize);
        self.0 = (self.0 & !(0x01 << 16usize)) | (((val as u32 >> 3usize) & 0x01) << 16usize);
    }
    #[doc = "TS\\[2:0\\] bits (Trigger selection)"]
    #[must_use]
    #[inline(always)]
    pub const fn TS(&self) -> u8 {
        let mut val = 0;
        val += (((self.0 >> 4usize) & 0x07) << 0usize);
        val += (((self.0 >> 20usize) & 0x03) << 3usize);
        val as u8
    }
    #[doc = "TS\\[2:0\\] bits (Trigger selection)"]
    #[inline(always)]
    pub const fn set_TS(&mut self, val: u8) {
        self.0 = (self.0 & !(0x07 << 4usize)) | (((val as u32 >> 0usize) & 0x07) << 4usize);
        self.0 = (self.0 & !(0x03 << 20usize)) | (((val as u32 >> 3usize) & 0x03) << 20usize);
    }
    #[doc = "Master/slave mode"]
    #[must_use]
    #[inline(always)]
    pub const fn MSM(&self) -> bool {
        let val = (self.0 >> 7usize) & 0x01;
        val != 0
    }
    #[doc = "Master/slave mode"]
    #[inline(always)]
    pub const fn set_MSM(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 7usize)) | (((val as u32) & 0x01) << 7usize);
    }
    #[doc = "ETF\\[3:0\\] bits (External trigger filter)"]
    #[must_use]
    #[inline(always)]
    pub const fn ETF(&self) -> u8 {
        let val = (self.0 >> 8usize) & 0x0f;
        val as u8
    }
    #[doc = "ETF\\[3:0\\] bits (External trigger filter)"]
    #[inline(always)]
    pub const fn set_ETF(&mut self, val: u8) {
        self.0 = (self.0 & !(0x0f << 8usize)) | (((val as u32) & 0x0f) << 8usize);
    }
    #[doc = "ETPS\\[1:0\\] bits (External trigger prescaler)"]
    #[must_use]
    #[inline(always)]
    pub const fn ETPS(&self) -> u8 {
        let val = (self.0 >> 12usize) & 0x03;
        val as u8
    }
    #[doc = "ETPS\\[1:0\\] bits (External trigger prescaler)"]
    #[inline(always)]
    pub const fn set_ETPS(&mut self, val: u8) {
        self.0 = (self.0 & !(0x03 << 12usize)) | (((val as u32) & 0x03) << 12usize);
    }
    #[doc = "External clock enable"]
    #[must_use]
    #[inline(always)]
    pub const fn ECE(&self) -> bool {
        let val = (self.0 >> 14usize) & 0x01;
        val != 0
    }
    #[doc = "External clock enable"]
    #[inline(always)]
    pub const fn set_ECE(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 14usize)) | (((val as u32) & 0x01) << 14usize);
    }
    #[doc = "External trigger polarity"]
    #[must_use]
    #[inline(always)]
    pub const fn ETP(&self) -> bool {
        let val = (self.0 >> 15usize) & 0x01;
        val != 0
    }
    #[doc = "External trigger polarity"]
    #[inline(always)]
    pub const fn set_ETP(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 15usize)) | (((val as u32) & 0x01) << 15usize);
    }
    #[doc = "SMS preload enable"]
    #[must_use]
    #[inline(always)]
    pub const fn SMSPE(&self) -> bool {
        let val = (self.0 >> 24usize) & 0x01;
        val != 0
    }
    #[doc = "SMS preload enable"]
    #[inline(always)]
    pub const fn set_SMSPE(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 24usize)) | (((val as u32) & 0x01) << 24usize);
    }
    #[doc = "SMS preload source"]
    #[must_use]
    #[inline(always)]
    pub const fn SMSPS(&self) -> bool {
        let val = (self.0 >> 25usize) & 0x01;
        val != 0
    }
    #[doc = "SMS preload source"]
    #[inline(always)]
    pub const fn set_SMSPS(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 25usize)) | (((val as u32) & 0x01) << 25usize);
    }
}
impl Default for TIM_SMCR {
    #[inline(always)]
    fn default() -> TIM_SMCR {
        TIM_SMCR(0)
    }
}
impl core::fmt::Debug for TIM_SMCR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("TIM_SMCR")
            .field("SMS", &self.SMS())
            .field("TS", &self.TS())
            .field("MSM", &self.MSM())
            .field("ETF", &self.ETF())
            .field("ETPS", &self.ETPS())
            .field("ECE", &self.ECE())
            .field("ETP", &self.ETP())
            .field("SMSPE", &self.SMSPE())
            .field("SMSPS", &self.SMSPS())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for TIM_SMCR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "TIM_SMCR {{ SMS: {=u8:?}, TS: {=u8:?}, MSM: {=bool:?}, ETF: {=u8:?}, ETPS: {=u8:?}, ECE: {=bool:?}, ETP: {=bool:?}, SMSPE: {=bool:?}, SMSPS: {=bool:?} }}",
            self.SMS(),
            self.TS(),
            self.MSM(),
            self.ETF(),
            self.ETPS(),
            self.ECE(),
            self.ETP(),
            self.SMSPE(),
            self.SMSPS()
        )
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct TIM_SR(pub u32);
impl TIM_SR {
    #[doc = "Update interrupt Flag"]
    #[must_use]
    #[inline(always)]
    pub const fn UIF(&self) -> bool {
        let val = (self.0 >> 0usize) & 0x01;
        val != 0
    }
    #[doc = "Update interrupt Flag"]
    #[inline(always)]
    pub const fn set_UIF(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 0usize)) | (((val as u32) & 0x01) << 0usize);
    }
    #[doc = "Capture/Compare interrupt Flag"]
    #[must_use]
    #[inline(always)]
    pub const fn CCIF(&self, n: usize) -> bool {
        assert!(n < 4usize);
        let offs = 1usize + n * 1usize;
        let val = (self.0 >> offs) & 0x01;
        val != 0
    }
    #[doc = "Capture/Compare interrupt Flag"]
    #[inline(always)]
    pub const fn set_CCIF(&mut self, n: usize, val: bool) {
        assert!(n < 4usize);
        let offs = 1usize + n * 1usize;
        self.0 = (self.0 & !(0x01 << offs)) | (((val as u32) & 0x01) << offs);
    }
    #[doc = "COM interrupt Flag"]
    #[must_use]
    #[inline(always)]
    pub const fn COMIF(&self) -> bool {
        let val = (self.0 >> 5usize) & 0x01;
        val != 0
    }
    #[doc = "COM interrupt Flag"]
    #[inline(always)]
    pub const fn set_COMIF(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 5usize)) | (((val as u32) & 0x01) << 5usize);
    }
    #[doc = "Trigger interrupt Flag"]
    #[must_use]
    #[inline(always)]
    pub const fn TIF(&self) -> bool {
        let val = (self.0 >> 6usize) & 0x01;
        val != 0
    }
    #[doc = "Trigger interrupt Flag"]
    #[inline(always)]
    pub const fn set_TIF(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 6usize)) | (((val as u32) & 0x01) << 6usize);
    }
    #[doc = "Break interrupt Flag"]
    #[must_use]
    #[inline(always)]
    pub const fn BIF(&self) -> bool {
        let val = (self.0 >> 7usize) & 0x01;
        val != 0
    }
    #[doc = "Break interrupt Flag"]
    #[inline(always)]
    pub const fn set_BIF(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 7usize)) | (((val as u32) & 0x01) << 7usize);
    }
    #[doc = "Break 2 interrupt Flag"]
    #[must_use]
    #[inline(always)]
    pub const fn B2IF(&self) -> bool {
        let val = (self.0 >> 8usize) & 0x01;
        val != 0
    }
    #[doc = "Break 2 interrupt Flag"]
    #[inline(always)]
    pub const fn set_B2IF(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 8usize)) | (((val as u32) & 0x01) << 8usize);
    }
    #[doc = "Capture/Compare Overcapture Flag"]
    #[must_use]
    #[inline(always)]
    pub const fn CCOF(&self, n: usize) -> bool {
        assert!(n < 4usize);
        let offs = 9usize + n * 1usize;
        let val = (self.0 >> offs) & 0x01;
        val != 0
    }
    #[doc = "Capture/Compare Overcapture Flag"]
    #[inline(always)]
    pub const fn set_CCOF(&mut self, n: usize, val: bool) {
        assert!(n < 4usize);
        let offs = 9usize + n * 1usize;
        self.0 = (self.0 & !(0x01 << offs)) | (((val as u32) & 0x01) << offs);
    }
    #[doc = "System Break interrupt Flag"]
    #[must_use]
    #[inline(always)]
    pub const fn SBIF(&self) -> bool {
        let val = (self.0 >> 13usize) & 0x01;
        val != 0
    }
    #[doc = "System Break interrupt Flag"]
    #[inline(always)]
    pub const fn set_SBIF(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 13usize)) | (((val as u32) & 0x01) << 13usize);
    }
    #[doc = "Capture/Compare 5 interrupt Flag"]
    #[must_use]
    #[inline(always)]
    pub const fn CC5IF(&self) -> bool {
        let val = (self.0 >> 16usize) & 0x01;
        val != 0
    }
    #[doc = "Capture/Compare 5 interrupt Flag"]
    #[inline(always)]
    pub const fn set_CC5IF(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 16usize)) | (((val as u32) & 0x01) << 16usize);
    }
    #[doc = "Capture/Compare 6 interrupt Flag"]
    #[must_use]
    #[inline(always)]
    pub const fn CC6IF(&self) -> bool {
        let val = (self.0 >> 17usize) & 0x01;
        val != 0
    }
    #[doc = "Capture/Compare 6 interrupt Flag"]
    #[inline(always)]
    pub const fn set_CC6IF(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 17usize)) | (((val as u32) & 0x01) << 17usize);
    }
    #[doc = "Encoder index interrupt flag"]
    #[must_use]
    #[inline(always)]
    pub const fn IDXF(&self) -> bool {
        let val = (self.0 >> 20usize) & 0x01;
        val != 0
    }
    #[doc = "Encoder index interrupt flag"]
    #[inline(always)]
    pub const fn set_IDXF(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 20usize)) | (((val as u32) & 0x01) << 20usize);
    }
    #[doc = "Encoder direction change interrupt flag"]
    #[must_use]
    #[inline(always)]
    pub const fn DIRF(&self) -> bool {
        let val = (self.0 >> 21usize) & 0x01;
        val != 0
    }
    #[doc = "Encoder direction change interrupt flag"]
    #[inline(always)]
    pub const fn set_DIRF(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 21usize)) | (((val as u32) & 0x01) << 21usize);
    }
    #[doc = "Encoder index error flag"]
    #[must_use]
    #[inline(always)]
    pub const fn IERRF(&self) -> bool {
        let val = (self.0 >> 22usize) & 0x01;
        val != 0
    }
    #[doc = "Encoder index error flag"]
    #[inline(always)]
    pub const fn set_IERRF(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 22usize)) | (((val as u32) & 0x01) << 22usize);
    }
    #[doc = "Encoder transition error flag"]
    #[must_use]
    #[inline(always)]
    pub const fn TERRF(&self) -> bool {
        let val = (self.0 >> 23usize) & 0x01;
        val != 0
    }
    #[doc = "Encoder transition error flag"]
    #[inline(always)]
    pub const fn set_TERRF(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 23usize)) | (((val as u32) & 0x01) << 23usize);
    }
}
impl Default for TIM_SR {
    #[inline(always)]
    fn default() -> TIM_SR {
        TIM_SR(0)
    }
}
impl core::fmt::Debug for TIM_SR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("TIM_SR")
            .field("UIF", &self.UIF())
            .field("CCIF[0]", &self.CCIF(0usize))
            .field("CCIF[1]", &self.CCIF(1usize))
            .field("CCIF[2]", &self.CCIF(2usize))
            .field("CCIF[3]", &self.CCIF(3usize))
            .field("COMIF", &self.COMIF())
            .field("TIF", &self.TIF())
            .field("BIF", &self.BIF())
            .field("B2IF", &self.B2IF())
            .field("CCOF[0]", &self.CCOF(0usize))
            .field("CCOF[1]", &self.CCOF(1usize))
            .field("CCOF[2]", &self.CCOF(2usize))
            .field("CCOF[3]", &self.CCOF(3usize))
            .field("SBIF", &self.SBIF())
            .field("CC5IF", &self.CC5IF())
            .field("CC6IF", &self.CC6IF())
            .field("IDXF", &self.IDXF())
            .field("DIRF", &self.DIRF())
            .field("IERRF", &self.IERRF())
            .field("TERRF", &self.TERRF())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for TIM_SR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "TIM_SR {{ UIF: {=bool:?}, CCIF[0]: {=bool:?}, CCIF[1]: {=bool:?}, CCIF[2]: {=bool:?}, CCIF[3]: {=bool:?}, COMIF: {=bool:?}, TIF: {=bool:?}, BIF: {=bool:?}, B2IF: {=bool:?}, CCOF[0]: {=bool:?}, CCOF[1]: {=bool:?}, CCOF[2]: {=bool:?}, CCOF[3]: {=bool:?}, SBIF: {=bool:?}, CC5IF: {=bool:?}, CC6IF: {=bool:?}, IDXF: {=bool:?}, DIRF: {=bool:?}, IERRF: {=bool:?}, TERRF: {=bool:?} }}",
            self.UIF(),
            self.CCIF(0usize),
            self.CCIF(1usize),
            self.CCIF(2usize),
            self.CCIF(3usize),
            self.COMIF(),
            self.TIF(),
            self.BIF(),
            self.B2IF(),
            self.CCOF(0usize),
            self.CCOF(1usize),
            self.CCOF(2usize),
            self.CCOF(3usize),
            self.SBIF(),
            self.CC5IF(),
            self.CC6IF(),
            self.IDXF(),
            self.DIRF(),
            self.IERRF(),
            self.TERRF()
        )
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct TIM_TISEL(pub u32);
impl TIM_TISEL {
    #[doc = "TI1SEL\\[3:0\\] bits (TIM1 TI1 SEL)"]
    #[must_use]
    #[inline(always)]
    pub const fn TI1SEL(&self) -> u8 {
        let val = (self.0 >> 0usize) & 0x0f;
        val as u8
    }
    #[doc = "TI1SEL\\[3:0\\] bits (TIM1 TI1 SEL)"]
    #[inline(always)]
    pub const fn set_TI1SEL(&mut self, val: u8) {
        self.0 = (self.0 & !(0x0f << 0usize)) | (((val as u32) & 0x0f) << 0usize);
    }
    #[doc = "TI2SEL\\[3:0\\] bits (TIM1 TI2 SEL)"]
    #[must_use]
    #[inline(always)]
    pub const fn TI2SEL(&self) -> u8 {
        let val = (self.0 >> 8usize) & 0x0f;
        val as u8
    }
    #[doc = "TI2SEL\\[3:0\\] bits (TIM1 TI2 SEL)"]
    #[inline(always)]
    pub const fn set_TI2SEL(&mut self, val: u8) {
        self.0 = (self.0 & !(0x0f << 8usize)) | (((val as u32) & 0x0f) << 8usize);
    }
    #[doc = "TI3SEL\\[3:0\\] bits (TIM1 TI3 SEL)"]
    #[must_use]
    #[inline(always)]
    pub const fn TI3SEL(&self) -> u8 {
        let val = (self.0 >> 16usize) & 0x0f;
        val as u8
    }
    #[doc = "TI3SEL\\[3:0\\] bits (TIM1 TI3 SEL)"]
    #[inline(always)]
    pub const fn set_TI3SEL(&mut self, val: u8) {
        self.0 = (self.0 & !(0x0f << 16usize)) | (((val as u32) & 0x0f) << 16usize);
    }
    #[doc = "TI4SEL\\[3:0\\] bits (TIM1 TI4 SEL)"]
    #[must_use]
    #[inline(always)]
    pub const fn TI4SEL(&self) -> u8 {
        let val = (self.0 >> 24usize) & 0x0f;
        val as u8
    }
    #[doc = "TI4SEL\\[3:0\\] bits (TIM1 TI4 SEL)"]
    #[inline(always)]
    pub const fn set_TI4SEL(&mut self, val: u8) {
        self.0 = (self.0 & !(0x0f << 24usize)) | (((val as u32) & 0x0f) << 24usize);
    }
}
impl Default for TIM_TISEL {
    #[inline(always)]
    fn default() -> TIM_TISEL {
        TIM_TISEL(0)
    }
}
impl core::fmt::Debug for TIM_TISEL {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("TIM_TISEL")
            .field("TI1SEL", &self.TI1SEL())
            .field("TI2SEL", &self.TI2SEL())
            .field("TI3SEL", &self.TI3SEL())
            .field("TI4SEL", &self.TI4SEL())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for TIM_TISEL {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "TIM_TISEL {{ TI1SEL: {=u8:?}, TI2SEL: {=u8:?}, TI3SEL: {=u8:?}, TI4SEL: {=u8:?} }}",
            self.TI1SEL(),
            self.TI2SEL(),
            self.TI3SEL(),
            self.TI4SEL()
        )
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct TIM_VERR(pub u32);
impl TIM_VERR {
    #[doc = "TIM Minor version"]
    #[must_use]
    #[inline(always)]
    pub const fn MINREV(&self) -> bool {
        let val = (self.0 >> 0usize) & 0x01;
        val != 0
    }
    #[doc = "TIM Minor version"]
    #[inline(always)]
    pub const fn set_MINREV(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 0usize)) | (((val as u32) & 0x01) << 0usize);
    }
    #[doc = "TIM Major version"]
    #[must_use]
    #[inline(always)]
    pub const fn MAJREV(&self) -> bool {
        let val = (self.0 >> 4usize) & 0x01;
        val != 0
    }
    #[doc = "TIM Major version"]
    #[inline(always)]
    pub const fn set_MAJREV(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 4usize)) | (((val as u32) & 0x01) << 4usize);
    }
}
impl Default for TIM_VERR {
    #[inline(always)]
    fn default() -> TIM_VERR {
        TIM_VERR(0)
    }
}
impl core::fmt::Debug for TIM_VERR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("TIM_VERR")
            .field("MINREV", &self.MINREV())
            .field("MAJREV", &self.MAJREV())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for TIM_VERR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "TIM_VERR {{ MINREV: {=bool:?}, MAJREV: {=bool:?} }}",
            self.MINREV(),
            self.MAJREV()
        )
    }
}

/// Compatibility name for the timer register view previously used by the HAL.
pub use TIM as TIM_GP;
