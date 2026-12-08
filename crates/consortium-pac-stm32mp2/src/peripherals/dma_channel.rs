#![allow(non_camel_case_types)]
#![allow(non_snake_case)]
#![allow(non_upper_case_globals)]
#![doc = "Peripheral access API (generated using chiptool v0.1.0 (bcf538a 2026-05-18))"]
#[doc = ""]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct DMA_Channel {
    ptr: *mut u8,
}
unsafe impl Send for DMA_Channel {}
unsafe impl Sync for DMA_Channel {}
impl DMA_Channel {
    #[inline(always)]
    pub const unsafe fn from_ptr(ptr: *mut ()) -> Self {
        Self { ptr: ptr as _ }
    }
    #[inline(always)]
    pub const fn as_ptr(&self) -> *mut () {
        self.ptr as _
    }
    #[inline(always)]
    pub const fn CLBAR(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0usize) as _) }
    }
    #[inline(always)]
    pub const fn CCIDCFGR(self) -> crate::common::Reg<DMA_CCIDCFGR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x04usize) as _) }
    }
    #[inline(always)]
    pub const fn CSEMCR(self) -> crate::common::Reg<DMA_CSEMCR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x08usize) as _) }
    }
    #[inline(always)]
    pub const fn CFCR(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0cusize) as _) }
    }
    #[inline(always)]
    pub const fn CSR(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x10usize) as _) }
    }
    #[inline(always)]
    pub const fn CCR(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x14usize) as _) }
    }
    #[inline(always)]
    pub const fn CTR1(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x40usize) as _) }
    }
    #[inline(always)]
    pub const fn CTR2(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x44usize) as _) }
    }
    #[inline(always)]
    pub const fn CBR1(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x48usize) as _) }
    }
    #[inline(always)]
    pub const fn CSAR(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x4cusize) as _) }
    }
    #[inline(always)]
    pub const fn CDAR(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x50usize) as _) }
    }
    #[inline(always)]
    pub const fn CTR3(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x54usize) as _) }
    }
    #[inline(always)]
    pub const fn CBR2(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x58usize) as _) }
    }
    #[inline(always)]
    pub const fn CLLR(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x7cusize) as _) }
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct DMA_CCIDCFGR(pub u32);
impl DMA_CCIDCFGR {
    #[doc = "CID filtering enable of the channel x"]
    #[must_use]
    #[inline(always)]
    pub const fn CFEN(&self) -> bool {
        let val = (self.0 >> 0usize) & 0x01;
        val != 0
    }
    #[doc = "CID filtering enable of the channel x"]
    #[inline(always)]
    pub const fn set_CFEN(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 0usize)) | (((val as u32) & 0x01) << 0usize);
    }
    #[doc = "semaphore enable mode"]
    #[must_use]
    #[inline(always)]
    pub const fn SEMEN(&self) -> bool {
        let val = (self.0 >> 1usize) & 0x01;
        val != 0
    }
    #[doc = "semaphore enable mode"]
    #[inline(always)]
    pub const fn set_SEMEN(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 1usize)) | (((val as u32) & 0x01) << 1usize);
    }
    #[doc = "select a static CID to the channel x"]
    #[must_use]
    #[inline(always)]
    pub const fn SCID(&self) -> u8 {
        let val = (self.0 >> 4usize) & 0x03;
        val as u8
    }
    #[doc = "select a static CID to the channel x"]
    #[inline(always)]
    pub const fn set_SCID(&mut self, val: u8) {
        self.0 = (self.0 & !(0x03 << 4usize)) | (((val as u32) & 0x03) << 4usize);
    }
    #[doc = "white-listed CID0 in the CID allocation pool (of the channel x in semaphore mode)"]
    #[must_use]
    #[inline(always)]
    pub const fn WLISTCID0(&self) -> bool {
        let val = (self.0 >> 16usize) & 0x01;
        val != 0
    }
    #[doc = "white-listed CID0 in the CID allocation pool (of the channel x in semaphore mode)"]
    #[inline(always)]
    pub const fn set_WLISTCID0(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 16usize)) | (((val as u32) & 0x01) << 16usize);
    }
    #[doc = "white-listed CID1 in the CID allocation pool (of the channel x in semaphore mode)"]
    #[must_use]
    #[inline(always)]
    pub const fn WLISTCID1(&self) -> bool {
        let val = (self.0 >> 17usize) & 0x01;
        val != 0
    }
    #[doc = "white-listed CID1 in the CID allocation pool (of the channel x in semaphore mode)"]
    #[inline(always)]
    pub const fn set_WLISTCID1(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 17usize)) | (((val as u32) & 0x01) << 17usize);
    }
    #[doc = "white-listed CID2 in the CID allocation pool (of the channel x in semaphore mode)"]
    #[must_use]
    #[inline(always)]
    pub const fn WLISTCID2(&self) -> bool {
        let val = (self.0 >> 18usize) & 0x01;
        val != 0
    }
    #[doc = "white-listed CID2 in the CID allocation pool (of the channel x in semaphore mode)"]
    #[inline(always)]
    pub const fn set_WLISTCID2(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 18usize)) | (((val as u32) & 0x01) << 18usize);
    }
}
impl Default for DMA_CCIDCFGR {
    #[inline(always)]
    fn default() -> DMA_CCIDCFGR {
        DMA_CCIDCFGR(0)
    }
}
impl core::fmt::Debug for DMA_CCIDCFGR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("DMA_CCIDCFGR")
            .field("CFEN", &self.CFEN())
            .field("SEMEN", &self.SEMEN())
            .field("SCID", &self.SCID())
            .field("WLISTCID0", &self.WLISTCID0())
            .field("WLISTCID1", &self.WLISTCID1())
            .field("WLISTCID2", &self.WLISTCID2())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for DMA_CCIDCFGR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "DMA_CCIDCFGR {{ CFEN: {=bool:?}, SEMEN: {=bool:?}, SCID: {=u8:?}, WLISTCID0: {=bool:?}, WLISTCID1: {=bool:?}, WLISTCID2: {=bool:?} }}",
            self.CFEN(),
            self.SEMEN(),
            self.SCID(),
            self.WLISTCID0(),
            self.WLISTCID1(),
            self.WLISTCID2()
        )
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct DMA_CSEMCR(pub u32);
impl DMA_CSEMCR {
    #[doc = "mutex for the CID allocation of the channel x"]
    #[must_use]
    #[inline(always)]
    pub const fn SEMMUTEX(&self) -> bool {
        let val = (self.0 >> 0usize) & 0x01;
        val != 0
    }
    #[doc = "mutex for the CID allocation of the channel x"]
    #[inline(always)]
    pub const fn set_SEMMUTEX(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 0usize)) | (((val as u32) & 0x01) << 0usize);
    }
    #[doc = "current CID allocated to the channel x"]
    #[must_use]
    #[inline(always)]
    pub const fn SEMCCID(&self) -> u8 {
        let val = (self.0 >> 4usize) & 0x03;
        val as u8
    }
    #[doc = "current CID allocated to the channel x"]
    #[inline(always)]
    pub const fn set_SEMCCID(&mut self, val: u8) {
        self.0 = (self.0 & !(0x03 << 4usize)) | (((val as u32) & 0x03) << 4usize);
    }
}
impl Default for DMA_CSEMCR {
    #[inline(always)]
    fn default() -> DMA_CSEMCR {
        DMA_CSEMCR(0)
    }
}
impl core::fmt::Debug for DMA_CSEMCR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("DMA_CSEMCR")
            .field("SEMMUTEX", &self.SEMMUTEX())
            .field("SEMCCID", &self.SEMCCID())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for DMA_CSEMCR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "DMA_CSEMCR {{ SEMMUTEX: {=bool:?}, SEMCCID: {=u8:?} }}",
            self.SEMMUTEX(),
            self.SEMCCID()
        )
    }
}
