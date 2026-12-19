#![allow(non_camel_case_types)]
#![allow(non_snake_case)]
#![allow(non_upper_case_globals)]
#![doc = "Peripheral access API (generated using chiptool v0.1.0 (bcf538a 2026-05-18))"]
#[doc = ""]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct EXTI {
    ptr: *mut u8,
}
unsafe impl Send for EXTI {}
unsafe impl Sync for EXTI {}
impl EXTI {
    #[inline(always)]
    pub const unsafe fn from_ptr(ptr: *mut ()) -> Self {
        Self { ptr: ptr as _ }
    }
    #[inline(always)]
    pub const fn as_ptr(&self) -> *mut () {
        self.ptr as _
    }
    #[doc = "EXTI rising trigger selection register"]
    #[inline(always)]
    pub const fn RTSR1(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0usize) as _) }
    }
    #[doc = "EXTI falling trigger selection register"]
    #[inline(always)]
    pub const fn FTSR1(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x04usize) as _) }
    }
    #[doc = "EXTI software interrupt event register"]
    #[inline(always)]
    pub const fn SWIER1(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x08usize) as _) }
    }
    #[doc = "EXTI rising edge pending register"]
    #[inline(always)]
    pub const fn RPR1(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0cusize) as _) }
    }
    #[doc = "EXTI falling edge pending register"]
    #[inline(always)]
    pub const fn FPR1(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x10usize) as _) }
    }
    #[doc = "EXTI security configuration register"]
    #[inline(always)]
    pub const fn SECCFGR1(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x14usize) as _) }
    }
    #[doc = "EXTI Privilege configuration register"]
    #[inline(always)]
    pub const fn PRIVCFGR1(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x18usize) as _) }
    }
    #[doc = "EXTI rising trigger selection register"]
    #[inline(always)]
    pub const fn RTSR2(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x20usize) as _) }
    }
    #[doc = "EXTI falling trigger selection register"]
    #[inline(always)]
    pub const fn FTSR2(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x24usize) as _) }
    }
    #[doc = "EXTI software interrupt event register"]
    #[inline(always)]
    pub const fn SWIER2(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x28usize) as _) }
    }
    #[doc = "EXTI rising edge pending register"]
    #[inline(always)]
    pub const fn RPR2(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x2cusize) as _) }
    }
    #[doc = "EXTI falling edge pending register"]
    #[inline(always)]
    pub const fn FPR2(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x30usize) as _) }
    }
    #[doc = "EXTI security enable register"]
    #[inline(always)]
    pub const fn SECCFGR2(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x34usize) as _) }
    }
    #[doc = "EXTI Privilege enable register"]
    #[inline(always)]
    pub const fn PRIVCFGR2(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x38usize) as _) }
    }
    #[doc = "EXTI rising trigger selection register"]
    #[inline(always)]
    pub const fn RTSR3(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x40usize) as _) }
    }
    #[doc = "EXTI falling trigger selection register"]
    #[inline(always)]
    pub const fn FTSR3(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x44usize) as _) }
    }
    #[doc = "EXTI software interrupt event register"]
    #[inline(always)]
    pub const fn SWIER3(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x48usize) as _) }
    }
    #[doc = "EXTI rising edge pending register"]
    #[inline(always)]
    pub const fn RPR3(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x4cusize) as _) }
    }
    #[doc = "EXTI falling edge pending register"]
    #[inline(always)]
    pub const fn FPR3(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x50usize) as _) }
    }
    #[doc = "EXTI security enable register"]
    #[inline(always)]
    pub const fn SECCFGR3(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x54usize) as _) }
    }
    #[doc = "EXTI Privilege enable register"]
    #[inline(always)]
    pub const fn PRIVCFGR3(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x58usize) as _) }
    }
    #[doc = "EXTI external interrupt selection register 1"]
    #[inline(always)]
    pub const fn EXTICR(self, n: usize) -> crate::common::Reg<u32, crate::common::RW> {
        assert!(n < 4usize);
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x60usize + n * 4usize) as _) }
    }
    #[doc = "EXTI lock register"]
    #[inline(always)]
    pub const fn LOCKR(self) -> crate::common::Reg<EXTI_LOCKR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x70usize) as _) }
    }
    #[doc = "EXTI CPU1 wakeup with interrupt mask register"]
    #[inline(always)]
    pub const fn C1IMR1(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x80usize) as _) }
    }
    #[doc = "EXTI CPU1 wakeup with interrupt mask register"]
    #[inline(always)]
    pub const fn C1IMR2(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x90usize) as _) }
    }
    #[doc = "EXTI CPU1 wakeup with interrupt mask register"]
    #[inline(always)]
    pub const fn C1IMR3(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0xa0usize) as _) }
    }
    #[doc = "EXTI CPU2 wakeup with interrupt mask register"]
    #[inline(always)]
    pub const fn C2IMR1(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0xc0usize) as _) }
    }
    #[doc = "EXTI CPU2 wakeup with event mask register"]
    #[inline(always)]
    pub const fn C2EMR1(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0xc4usize) as _) }
    }
    #[doc = "EXTI CPU2 wakeup with interrupt mask register"]
    #[inline(always)]
    pub const fn C2IMR2(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0xd0usize) as _) }
    }
    #[doc = "EXTI CPU2 wakeup with event mask register"]
    #[inline(always)]
    pub const fn C2EMR2(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0xd4usize) as _) }
    }
    #[doc = "EXTI CPU2 wakeup with interrupt mask register"]
    #[inline(always)]
    pub const fn C2IMR3(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0xe0usize) as _) }
    }
    #[doc = "EXTI CPU2 wakeup with event mask register"]
    #[inline(always)]
    pub const fn C2EMR3(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0xe4usize) as _) }
    }
    #[doc = "EXTI CPU3 wakeup with interrupt mask register"]
    #[inline(always)]
    pub const fn C3IMR1(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0100usize) as _) }
    }
    #[doc = "EXTI CPU3 wakeup with event mask register"]
    #[inline(always)]
    pub const fn C3EMR1(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0104usize) as _) }
    }
    #[doc = "EXTI CPU3 wakeup with interrupt mask register"]
    #[inline(always)]
    pub const fn C3IMR2(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0110usize) as _) }
    }
    #[doc = "EXTI CPU3 wakeup with event mask register"]
    #[inline(always)]
    pub const fn C3EMR2(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0114usize) as _) }
    }
    #[doc = "EXTI CPU3 wakeup with interrupt mask register"]
    #[inline(always)]
    pub const fn C3IMR3(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0120usize) as _) }
    }
    #[doc = "EXTI configurable event CID Config register"]
    #[inline(always)]
    pub const fn ECIDCFGR(self, n: usize) -> crate::common::Reg<u32, crate::common::RW> {
        assert!(n < 96usize);
        unsafe {
            crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0180usize + n * 4usize) as _)
        }
    }
    #[doc = "EXTI processor 1 CID configuration register"]
    #[inline(always)]
    pub const fn C1CIDCFGR(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0300usize) as _) }
    }
    #[doc = "EXTI processor 2 CID configuration register"]
    #[inline(always)]
    pub const fn C2CIDCFGR(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0304usize) as _) }
    }
    #[doc = "EXTI processor 3 CID configuration register"]
    #[inline(always)]
    pub const fn C3CIDCFGR(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0308usize) as _) }
    }
    #[doc = "EXTI Hardware configuration register 13"]
    #[inline(always)]
    pub const fn HWCFGR13(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x03c0usize) as _) }
    }
    #[doc = "EXTI Hardware configuration register 12"]
    #[inline(always)]
    pub const fn HWCFGR12(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x03c4usize) as _) }
    }
    #[doc = "EXTI Hardware configuration register 11"]
    #[inline(always)]
    pub const fn HWCFGR11(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x03c8usize) as _) }
    }
    #[doc = "EXTI Hardware configuration register 7"]
    #[inline(always)]
    pub const fn HWCFGR7(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x03d8usize) as _) }
    }
    #[doc = "EXTI Hardware configuration register 6"]
    #[inline(always)]
    pub const fn HWCFGR6(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x03dcusize) as _) }
    }
    #[doc = "EXTI Hardware configuration register 5"]
    #[inline(always)]
    pub const fn HWCFGR5(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x03e0usize) as _) }
    }
    #[doc = "EXTI Hardware configuration register 4"]
    #[inline(always)]
    pub const fn HWCFGR4(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x03e4usize) as _) }
    }
    #[doc = "EXTI Hardware configuration register 3"]
    #[inline(always)]
    pub const fn HWCFGR3(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x03e8usize) as _) }
    }
    #[doc = "EXTI Hardware configuration register 2"]
    #[inline(always)]
    pub const fn HWCFGR2(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x03ecusize) as _) }
    }
    #[doc = "EXTI Hardware configuration register 1"]
    #[inline(always)]
    pub const fn HWCFGR1(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x03f0usize) as _) }
    }
    #[doc = "EXTI IP Version register"]
    #[inline(always)]
    pub const fn VERR(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x03f4usize) as _) }
    }
    #[doc = "EXTI Identification register"]
    #[inline(always)]
    pub const fn IPIDR(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x03f8usize) as _) }
    }
    #[doc = "EXTI Size ID register"]
    #[inline(always)]
    pub const fn SIDR(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x03fcusize) as _) }
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct EXTI_LOCKR(pub u32);
impl EXTI_LOCKR {
    #[doc = "global security locked"]
    #[must_use]
    #[inline(always)]
    pub const fn GLOCK(&self) -> bool {
        let val = (self.0 >> 0usize) & 0x01;
        val != 0
    }
    #[doc = "global security locked"]
    #[inline(always)]
    pub const fn set_GLOCK(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 0usize)) | (((val as u32) & 0x01) << 0usize);
    }
}
impl Default for EXTI_LOCKR {
    #[inline(always)]
    fn default() -> EXTI_LOCKR {
        EXTI_LOCKR(0)
    }
}
impl core::fmt::Debug for EXTI_LOCKR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("EXTI_LOCKR")
            .field("GLOCK", &self.GLOCK())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for EXTI_LOCKR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(f, "EXTI_LOCKR {{ GLOCK: {=bool:?} }}", self.GLOCK())
    }
}
