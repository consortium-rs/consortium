#![allow(non_camel_case_types)]
#![allow(non_snake_case)]
#![allow(non_upper_case_globals)]
#![doc = "Peripheral access API (generated using chiptool v0.1.0 (bcf538a 2026-05-18))"]
#[doc = ""]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RISAF {
    ptr: *mut u8,
}
unsafe impl Send for RISAF {}
unsafe impl Sync for RISAF {}
impl RISAF {
    #[inline(always)]
    pub const unsafe fn from_ptr(ptr: *mut ()) -> Self {
        Self { ptr: ptr as _ }
    }
    #[inline(always)]
    pub const fn as_ptr(&self) -> *mut () {
        self.ptr as _
    }
    #[doc = "RISAF Configuration register"]
    #[inline(always)]
    pub const fn CR(self) -> crate::common::Reg<RISAF_CR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0usize) as _) }
    }
    #[doc = "RISAF Status register"]
    #[inline(always)]
    pub const fn SR(self) -> crate::common::Reg<RISAF_SR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x04usize) as _) }
    }
    #[doc = "RISAF Illegal access status register"]
    #[inline(always)]
    pub const fn IASR(self) -> crate::common::Reg<RISAF_IASR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x08usize) as _) }
    }
    #[doc = "RISAF Illegal access clear register"]
    #[inline(always)]
    pub const fn IACR(self) -> crate::common::Reg<RISAF_IACR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0cusize) as _) }
    }
    #[inline(always)]
    pub const fn IAR(self, n: usize) -> RISAF_Illegal {
        assert!(n < 2usize);
        unsafe { RISAF_Illegal::from_ptr(self.ptr.wrapping_add(0x20usize + n * 8usize) as _) }
    }
    #[doc = "RISAF Encryption key register x, 0x030-0x03C"]
    #[inline(always)]
    pub const fn KEYR(self, n: usize) -> crate::common::Reg<u32, crate::common::RW> {
        assert!(n < 4usize);
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x30usize + n * 4usize) as _) }
    }
    #[inline(always)]
    pub const fn REG(self, n: usize) -> RISAF_Region {
        assert!(n < 15usize);
        unsafe { RISAF_Region::from_ptr(self.ptr.wrapping_add(0x40usize + n * 64usize) as _) }
    }
    #[doc = "RISAF HW configuration register"]
    #[inline(always)]
    pub const fn HWCFGR(self) -> crate::common::Reg<RISAF_HWCFGR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0ff0usize) as _) }
    }
    #[doc = "RISAF Version register"]
    #[inline(always)]
    pub const fn VERR(self) -> crate::common::Reg<RISAF_VERR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0ff4usize) as _) }
    }
    #[doc = "RISAF Identification register"]
    #[inline(always)]
    pub const fn IPIDR(self) -> crate::common::Reg<RISAF_IPIDR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0ff8usize) as _) }
    }
    #[doc = "RISAF Size ID register"]
    #[inline(always)]
    pub const fn SIDR(self) -> crate::common::Reg<RISAF_SIDR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0ffcusize) as _) }
    }
    #[doc = "RISAF Extended configuration register"]
    #[inline(always)]
    pub const fn XCR(self) -> crate::common::Reg<RISAF_XCR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x1c00usize) as _) }
    }
    #[doc = "RISAF Extended status register"]
    #[inline(always)]
    pub const fn XSR(self) -> crate::common::Reg<RISAF_XSR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x1c04usize) as _) }
    }
    #[doc = "RISAF Master key register y, 0x1E00-0x1E1C"]
    #[inline(always)]
    pub const fn MKEYR(self, n: usize) -> crate::common::Reg<u32, crate::common::RW> {
        assert!(n < 8usize);
        unsafe {
            crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x1e00usize + n * 4usize) as _)
        }
    }
    #[doc = "RISAF Identification register 2"]
    #[inline(always)]
    pub const fn IPIDR2(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x1ff8usize) as _) }
    }
    #[doc = "RISAF Size ID register 2"]
    #[inline(always)]
    pub const fn SIDR2(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x1ffcusize) as _) }
    }
}
#[doc = ""]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RISAF_Illegal {
    ptr: *mut u8,
}
unsafe impl Send for RISAF_Illegal {}
unsafe impl Sync for RISAF_Illegal {}
impl RISAF_Illegal {
    #[inline(always)]
    pub const unsafe fn from_ptr(ptr: *mut ()) -> Self {
        Self { ptr: ptr as _ }
    }
    #[inline(always)]
    pub const fn as_ptr(&self) -> *mut () {
        self.ptr as _
    }
    #[doc = "RISAF Illegal access error status register"]
    #[inline(always)]
    pub const fn IAESR(self) -> crate::common::Reg<RISAF_IAESR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0usize) as _) }
    }
    #[doc = "RISAF Illegal address register,"]
    #[inline(always)]
    pub const fn IADDR(self) -> crate::common::Reg<RISAF_IADDR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x04usize) as _) }
    }
}
#[doc = ""]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RISAF_Region {
    ptr: *mut u8,
}
unsafe impl Send for RISAF_Region {}
unsafe impl Sync for RISAF_Region {}
impl RISAF_Region {
    #[inline(always)]
    pub const unsafe fn from_ptr(ptr: *mut ()) -> Self {
        Self { ptr: ptr as _ }
    }
    #[inline(always)]
    pub const fn as_ptr(&self) -> *mut () {
        self.ptr as _
    }
    #[doc = "RISAF Region x configuration register"]
    #[inline(always)]
    pub const fn CFGR(self) -> crate::common::Reg<RISAF_REGCFGR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0usize) as _) }
    }
    #[doc = "RISAF Region x start address register"]
    #[inline(always)]
    pub const fn STARTR(self) -> crate::common::Reg<RISAF_REGSTARTR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x04usize) as _) }
    }
    #[doc = "RISAF Region x end address register"]
    #[inline(always)]
    pub const fn ENDR(self) -> crate::common::Reg<RISAF_REGENDR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x08usize) as _) }
    }
    #[doc = "RISAF Region x CID configuration register"]
    #[inline(always)]
    pub const fn CIDCFGR(self) -> crate::common::Reg<RISAF_REGCIDCFGR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0cusize) as _) }
    }
    #[doc = "RISAF Region x subregion A configuration register"]
    #[inline(always)]
    pub const fn ACFGR(self) -> crate::common::Reg<RISAF_REGZCFGR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x10usize) as _) }
    }
    #[doc = "RISAF Region x subregion A start address register"]
    #[inline(always)]
    pub const fn ASTARTR(self) -> crate::common::Reg<RISAF_REGZSTARTR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x14usize) as _) }
    }
    #[doc = "RISAF Region x subregion A end address register"]
    #[inline(always)]
    pub const fn AENDR(self) -> crate::common::Reg<RISAF_REGZENDR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x18usize) as _) }
    }
    #[doc = "RISAF Region x subregion A nested mode register"]
    #[inline(always)]
    pub const fn ANESTR(self) -> crate::common::Reg<RISAF_REGZNESTR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x1cusize) as _) }
    }
    #[doc = "RISAF Region x subregion B configuration register"]
    #[inline(always)]
    pub const fn BCFGR(self) -> crate::common::Reg<RISAF_REGZCFGR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x20usize) as _) }
    }
    #[doc = "RISAF Region x subregion B start address register"]
    #[inline(always)]
    pub const fn BSTARTR(self) -> crate::common::Reg<RISAF_REGZSTARTR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x24usize) as _) }
    }
    #[doc = "RISAF Region x subregion B end address register"]
    #[inline(always)]
    pub const fn BENDR(self) -> crate::common::Reg<RISAF_REGZENDR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x28usize) as _) }
    }
    #[doc = "RISAF Region x subregion B nested mode register"]
    #[inline(always)]
    pub const fn BNESTR(self) -> crate::common::Reg<RISAF_REGZNESTR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x2cusize) as _) }
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RISAF_CR(pub u32);
impl RISAF_CR {
    #[must_use]
    #[inline(always)]
    pub const fn GLOCK(&self) -> bool {
        let val = (self.0 >> 0usize) & 0x01;
        val != 0
    }
    #[inline(always)]
    pub const fn set_GLOCK(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 0usize)) | (((val as u32) & 0x01) << 0usize);
    }
}
impl Default for RISAF_CR {
    #[inline(always)]
    fn default() -> RISAF_CR {
        RISAF_CR(0)
    }
}
impl core::fmt::Debug for RISAF_CR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("RISAF_CR")
            .field("GLOCK", &self.GLOCK())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for RISAF_CR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(f, "RISAF_CR {{ GLOCK: {=bool:?} }}", self.GLOCK())
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RISAF_HWCFGR(pub u32);
impl RISAF_HWCFGR {
    #[doc = "0x000000FF"]
    #[must_use]
    #[inline(always)]
    pub const fn CFG1(&self) -> u8 {
        let val = (self.0 >> 0usize) & 0xff;
        val as u8
    }
    #[doc = "0x000000FF"]
    #[inline(always)]
    pub const fn set_CFG1(&mut self, val: u8) {
        self.0 = (self.0 & !(0xff << 0usize)) | (((val as u32) & 0xff) << 0usize);
    }
    #[doc = "0x0000FF00"]
    #[must_use]
    #[inline(always)]
    pub const fn CFG2(&self) -> u8 {
        let val = (self.0 >> 8usize) & 0xff;
        val as u8
    }
    #[doc = "0x0000FF00"]
    #[inline(always)]
    pub const fn set_CFG2(&mut self, val: u8) {
        self.0 = (self.0 & !(0xff << 8usize)) | (((val as u32) & 0xff) << 8usize);
    }
    #[doc = "0x00FF0000"]
    #[must_use]
    #[inline(always)]
    pub const fn CFG3(&self) -> u8 {
        let val = (self.0 >> 16usize) & 0xff;
        val as u8
    }
    #[doc = "0x00FF0000"]
    #[inline(always)]
    pub const fn set_CFG3(&mut self, val: u8) {
        self.0 = (self.0 & !(0xff << 16usize)) | (((val as u32) & 0xff) << 16usize);
    }
    #[must_use]
    #[inline(always)]
    pub const fn CFG4(&self) -> u8 {
        let val = (self.0 >> 24usize) & 0xff;
        val as u8
    }
    #[inline(always)]
    pub const fn set_CFG4(&mut self, val: u8) {
        self.0 = (self.0 & !(0xff << 24usize)) | (((val as u32) & 0xff) << 24usize);
    }
}
impl Default for RISAF_HWCFGR {
    #[inline(always)]
    fn default() -> RISAF_HWCFGR {
        RISAF_HWCFGR(0)
    }
}
impl core::fmt::Debug for RISAF_HWCFGR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("RISAF_HWCFGR")
            .field("CFG1", &self.CFG1())
            .field("CFG2", &self.CFG2())
            .field("CFG3", &self.CFG3())
            .field("CFG4", &self.CFG4())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for RISAF_HWCFGR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "RISAF_HWCFGR {{ CFG1: {=u8:?}, CFG2: {=u8:?}, CFG3: {=u8:?}, CFG4: {=u8:?} }}",
            self.CFG1(),
            self.CFG2(),
            self.CFG3(),
            self.CFG4()
        )
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RISAF_IACR(pub u32);
impl RISAF_IACR {
    #[doc = "0x00000001"]
    #[must_use]
    #[inline(always)]
    pub const fn CAEF(&self) -> bool {
        let val = (self.0 >> 0usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000001"]
    #[inline(always)]
    pub const fn set_CAEF(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 0usize)) | (((val as u32) & 0x01) << 0usize);
    }
    #[doc = "0x00000002"]
    #[must_use]
    #[inline(always)]
    pub const fn IAEF0(&self) -> bool {
        let val = (self.0 >> 1usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000002"]
    #[inline(always)]
    pub const fn set_IAEF0(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 1usize)) | (((val as u32) & 0x01) << 1usize);
    }
    #[must_use]
    #[inline(always)]
    pub const fn IAEF1(&self) -> bool {
        let val = (self.0 >> 2usize) & 0x01;
        val != 0
    }
    #[inline(always)]
    pub const fn set_IAEF1(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 2usize)) | (((val as u32) & 0x01) << 2usize);
    }
}
impl Default for RISAF_IACR {
    #[inline(always)]
    fn default() -> RISAF_IACR {
        RISAF_IACR(0)
    }
}
impl core::fmt::Debug for RISAF_IACR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("RISAF_IACR")
            .field("CAEF", &self.CAEF())
            .field("IAEF0", &self.IAEF0())
            .field("IAEF1", &self.IAEF1())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for RISAF_IACR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "RISAF_IACR {{ CAEF: {=bool:?}, IAEF0: {=bool:?}, IAEF1: {=bool:?} }}",
            self.CAEF(),
            self.IAEF0(),
            self.IAEF1()
        )
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RISAF_IADDR(pub u32);
impl RISAF_IADDR {
    #[must_use]
    #[inline(always)]
    pub const fn IADD(&self) -> u32 {
        let val = (self.0 >> 0usize) & 0xffff_ffff;
        val as u32
    }
    #[inline(always)]
    pub const fn set_IADD(&mut self, val: u32) {
        self.0 = (self.0 & !(0xffff_ffff << 0usize)) | (((val as u32) & 0xffff_ffff) << 0usize);
    }
}
impl Default for RISAF_IADDR {
    #[inline(always)]
    fn default() -> RISAF_IADDR {
        RISAF_IADDR(0)
    }
}
impl core::fmt::Debug for RISAF_IADDR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("RISAF_IADDR")
            .field("IADD", &self.IADD())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for RISAF_IADDR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(f, "RISAF_IADDR {{ IADD: {=u32:?} }}", self.IADD())
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RISAF_IAESR(pub u32);
impl RISAF_IAESR {
    #[doc = "0x00000000"]
    #[must_use]
    #[inline(always)]
    pub const fn IACID(&self) -> u8 {
        let val = (self.0 >> 0usize) & 0x07;
        val as u8
    }
    #[doc = "0x00000000"]
    #[inline(always)]
    pub const fn set_IACID(&mut self, val: u8) {
        self.0 = (self.0 & !(0x07 << 0usize)) | (((val as u32) & 0x07) << 0usize);
    }
    #[doc = "0x00000010"]
    #[must_use]
    #[inline(always)]
    pub const fn IAPRIV(&self) -> bool {
        let val = (self.0 >> 4usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000010"]
    #[inline(always)]
    pub const fn set_IAPRIV(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 4usize)) | (((val as u32) & 0x01) << 4usize);
    }
    #[doc = "0x00000020"]
    #[must_use]
    #[inline(always)]
    pub const fn IASEC(&self) -> bool {
        let val = (self.0 >> 5usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000020"]
    #[inline(always)]
    pub const fn set_IASEC(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 5usize)) | (((val as u32) & 0x01) << 5usize);
    }
    #[must_use]
    #[inline(always)]
    pub const fn IANRW(&self) -> bool {
        let val = (self.0 >> 7usize) & 0x01;
        val != 0
    }
    #[inline(always)]
    pub const fn set_IANRW(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 7usize)) | (((val as u32) & 0x01) << 7usize);
    }
}
impl Default for RISAF_IAESR {
    #[inline(always)]
    fn default() -> RISAF_IAESR {
        RISAF_IAESR(0)
    }
}
impl core::fmt::Debug for RISAF_IAESR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("RISAF_IAESR")
            .field("IACID", &self.IACID())
            .field("IAPRIV", &self.IAPRIV())
            .field("IASEC", &self.IASEC())
            .field("IANRW", &self.IANRW())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for RISAF_IAESR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "RISAF_IAESR {{ IACID: {=u8:?}, IAPRIV: {=bool:?}, IASEC: {=bool:?}, IANRW: {=bool:?} }}",
            self.IACID(),
            self.IAPRIV(),
            self.IASEC(),
            self.IANRW()
        )
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RISAF_IASR(pub u32);
impl RISAF_IASR {
    #[doc = "0x00000001"]
    #[must_use]
    #[inline(always)]
    pub const fn CAEF(&self) -> bool {
        let val = (self.0 >> 0usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000001"]
    #[inline(always)]
    pub const fn set_CAEF(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 0usize)) | (((val as u32) & 0x01) << 0usize);
    }
    #[doc = "0x00000002"]
    #[must_use]
    #[inline(always)]
    pub const fn IAEF0(&self) -> bool {
        let val = (self.0 >> 1usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000002"]
    #[inline(always)]
    pub const fn set_IAEF0(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 1usize)) | (((val as u32) & 0x01) << 1usize);
    }
    #[must_use]
    #[inline(always)]
    pub const fn IAEF1(&self) -> bool {
        let val = (self.0 >> 2usize) & 0x01;
        val != 0
    }
    #[inline(always)]
    pub const fn set_IAEF1(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 2usize)) | (((val as u32) & 0x01) << 2usize);
    }
}
impl Default for RISAF_IASR {
    #[inline(always)]
    fn default() -> RISAF_IASR {
        RISAF_IASR(0)
    }
}
impl core::fmt::Debug for RISAF_IASR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("RISAF_IASR")
            .field("CAEF", &self.CAEF())
            .field("IAEF0", &self.IAEF0())
            .field("IAEF1", &self.IAEF1())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for RISAF_IASR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "RISAF_IASR {{ CAEF: {=bool:?}, IAEF0: {=bool:?}, IAEF1: {=bool:?} }}",
            self.CAEF(),
            self.IAEF0(),
            self.IAEF1()
        )
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RISAF_IPIDR(pub u32);
impl RISAF_IPIDR {
    #[must_use]
    #[inline(always)]
    pub const fn ID(&self) -> u32 {
        let val = (self.0 >> 0usize) & 0xffff_ffff;
        val as u32
    }
    #[inline(always)]
    pub const fn set_ID(&mut self, val: u32) {
        self.0 = (self.0 & !(0xffff_ffff << 0usize)) | (((val as u32) & 0xffff_ffff) << 0usize);
    }
}
impl Default for RISAF_IPIDR {
    #[inline(always)]
    fn default() -> RISAF_IPIDR {
        RISAF_IPIDR(0)
    }
}
impl core::fmt::Debug for RISAF_IPIDR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("RISAF_IPIDR")
            .field("ID", &self.ID())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for RISAF_IPIDR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(f, "RISAF_IPIDR {{ ID: {=u32:?} }}", self.ID())
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RISAF_REGCFGR(pub u32);
impl RISAF_REGCFGR {
    #[doc = "0x00000001"]
    #[must_use]
    #[inline(always)]
    pub const fn BREN(&self) -> bool {
        let val = (self.0 >> 0usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000001"]
    #[inline(always)]
    pub const fn set_BREN(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 0usize)) | (((val as u32) & 0x01) << 0usize);
    }
    #[doc = "0x00000100"]
    #[must_use]
    #[inline(always)]
    pub const fn SEC(&self) -> bool {
        let val = (self.0 >> 8usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000100"]
    #[inline(always)]
    pub const fn set_SEC(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 8usize)) | (((val as u32) & 0x01) << 8usize);
    }
    #[doc = "0x0000C000"]
    #[must_use]
    #[inline(always)]
    pub const fn ENC(&self) -> u8 {
        let val = (self.0 >> 14usize) & 0x03;
        val as u8
    }
    #[doc = "0x0000C000"]
    #[inline(always)]
    pub const fn set_ENC(&mut self, val: u8) {
        self.0 = (self.0 & !(0x03 << 14usize)) | (((val as u32) & 0x03) << 14usize);
    }
    #[doc = "0x00010000"]
    #[must_use]
    #[inline(always)]
    pub const fn PRIV(&self) -> u8 {
        let val = (self.0 >> 16usize) & 0xff;
        val as u8
    }
    #[doc = "0x00010000"]
    #[inline(always)]
    pub const fn set_PRIV(&mut self, val: u8) {
        self.0 = (self.0 & !(0xff << 16usize)) | (((val as u32) & 0xff) << 16usize);
    }
}
impl Default for RISAF_REGCFGR {
    #[inline(always)]
    fn default() -> RISAF_REGCFGR {
        RISAF_REGCFGR(0)
    }
}
impl core::fmt::Debug for RISAF_REGCFGR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("RISAF_REGCFGR")
            .field("BREN", &self.BREN())
            .field("SEC", &self.SEC())
            .field("ENC", &self.ENC())
            .field("PRIV", &self.PRIV())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for RISAF_REGCFGR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "RISAF_REGCFGR {{ BREN: {=bool:?}, SEC: {=bool:?}, ENC: {=u8:?}, PRIV: {=u8:?} }}",
            self.BREN(),
            self.SEC(),
            self.ENC(),
            self.PRIV()
        )
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RISAF_REGCIDCFGR(pub u32);
impl RISAF_REGCIDCFGR {
    #[doc = "0x00000001"]
    #[must_use]
    #[inline(always)]
    pub const fn RDEN(&self) -> u8 {
        let val = (self.0 >> 0usize) & 0xff;
        val as u8
    }
    #[doc = "0x00000001"]
    #[inline(always)]
    pub const fn set_RDEN(&mut self, val: u8) {
        self.0 = (self.0 & !(0xff << 0usize)) | (((val as u32) & 0xff) << 0usize);
    }
    #[doc = "0x00010000"]
    #[must_use]
    #[inline(always)]
    pub const fn WREN(&self) -> u8 {
        let val = (self.0 >> 16usize) & 0xff;
        val as u8
    }
    #[doc = "0x00010000"]
    #[inline(always)]
    pub const fn set_WREN(&mut self, val: u8) {
        self.0 = (self.0 & !(0xff << 16usize)) | (((val as u32) & 0xff) << 16usize);
    }
}
impl Default for RISAF_REGCIDCFGR {
    #[inline(always)]
    fn default() -> RISAF_REGCIDCFGR {
        RISAF_REGCIDCFGR(0)
    }
}
impl core::fmt::Debug for RISAF_REGCIDCFGR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("RISAF_REGCIDCFGR")
            .field("RDEN", &self.RDEN())
            .field("WREN", &self.WREN())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for RISAF_REGCIDCFGR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "RISAF_REGCIDCFGR {{ RDEN: {=u8:?}, WREN: {=u8:?} }}",
            self.RDEN(),
            self.WREN()
        )
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RISAF_REGENDR(pub u32);
impl RISAF_REGENDR {
    #[must_use]
    #[inline(always)]
    pub const fn BADDEND(&self) -> u32 {
        let val = (self.0 >> 0usize) & 0xffff_ffff;
        val as u32
    }
    #[inline(always)]
    pub const fn set_BADDEND(&mut self, val: u32) {
        self.0 = (self.0 & !(0xffff_ffff << 0usize)) | (((val as u32) & 0xffff_ffff) << 0usize);
    }
}
impl Default for RISAF_REGENDR {
    #[inline(always)]
    fn default() -> RISAF_REGENDR {
        RISAF_REGENDR(0)
    }
}
impl core::fmt::Debug for RISAF_REGENDR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("RISAF_REGENDR")
            .field("BADDEND", &self.BADDEND())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for RISAF_REGENDR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(f, "RISAF_REGENDR {{ BADDEND: {=u32:?} }}", self.BADDEND())
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RISAF_REGSTARTR(pub u32);
impl RISAF_REGSTARTR {
    #[must_use]
    #[inline(always)]
    pub const fn BADDSTART(&self) -> u32 {
        let val = (self.0 >> 0usize) & 0xffff_ffff;
        val as u32
    }
    #[inline(always)]
    pub const fn set_BADDSTART(&mut self, val: u32) {
        self.0 = (self.0 & !(0xffff_ffff << 0usize)) | (((val as u32) & 0xffff_ffff) << 0usize);
    }
}
impl Default for RISAF_REGSTARTR {
    #[inline(always)]
    fn default() -> RISAF_REGSTARTR {
        RISAF_REGSTARTR(0)
    }
}
impl core::fmt::Debug for RISAF_REGSTARTR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("RISAF_REGSTARTR")
            .field("BADDSTART", &self.BADDSTART())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for RISAF_REGSTARTR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "RISAF_REGSTARTR {{ BADDSTART: {=u32:?} }}",
            self.BADDSTART()
        )
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RISAF_REGZCFGR(pub u32);
impl RISAF_REGZCFGR {
    #[doc = "0x00000001"]
    #[must_use]
    #[inline(always)]
    pub const fn SREN(&self) -> bool {
        let val = (self.0 >> 0usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000001"]
    #[inline(always)]
    pub const fn set_SREN(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 0usize)) | (((val as u32) & 0x01) << 0usize);
    }
    #[doc = "0x00000002"]
    #[must_use]
    #[inline(always)]
    pub const fn RLOCK(&self) -> bool {
        let val = (self.0 >> 1usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000002"]
    #[inline(always)]
    pub const fn set_RLOCK(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 1usize)) | (((val as u32) & 0x01) << 1usize);
    }
    #[doc = "0x00000000"]
    #[must_use]
    #[inline(always)]
    pub const fn SRCID(&self) -> u8 {
        let val = (self.0 >> 4usize) & 0x07;
        val as u8
    }
    #[doc = "0x00000000"]
    #[inline(always)]
    pub const fn set_SRCID(&mut self, val: u8) {
        self.0 = (self.0 & !(0x07 << 4usize)) | (((val as u32) & 0x07) << 4usize);
    }
    #[doc = "0x00000100"]
    #[must_use]
    #[inline(always)]
    pub const fn SEC(&self) -> bool {
        let val = (self.0 >> 8usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000100"]
    #[inline(always)]
    pub const fn set_SEC(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 8usize)) | (((val as u32) & 0x01) << 8usize);
    }
    #[doc = "0x00000200"]
    #[must_use]
    #[inline(always)]
    pub const fn PRIV(&self) -> bool {
        let val = (self.0 >> 9usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000200"]
    #[inline(always)]
    pub const fn set_PRIV(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 9usize)) | (((val as u32) & 0x01) << 9usize);
    }
    #[doc = "0x00001000"]
    #[must_use]
    #[inline(always)]
    pub const fn RDEN(&self) -> bool {
        let val = (self.0 >> 12usize) & 0x01;
        val != 0
    }
    #[doc = "0x00001000"]
    #[inline(always)]
    pub const fn set_RDEN(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 12usize)) | (((val as u32) & 0x01) << 12usize);
    }
    #[doc = "0x00002000"]
    #[must_use]
    #[inline(always)]
    pub const fn WREN(&self) -> bool {
        let val = (self.0 >> 13usize) & 0x01;
        val != 0
    }
    #[doc = "0x00002000"]
    #[inline(always)]
    pub const fn set_WREN(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 13usize)) | (((val as u32) & 0x01) << 13usize);
    }
    #[must_use]
    #[inline(always)]
    pub const fn ENC(&self) -> u8 {
        let val = (self.0 >> 14usize) & 0x03;
        val as u8
    }
    #[inline(always)]
    pub const fn set_ENC(&mut self, val: u8) {
        self.0 = (self.0 & !(0x03 << 14usize)) | (((val as u32) & 0x03) << 14usize);
    }
}
impl Default for RISAF_REGZCFGR {
    #[inline(always)]
    fn default() -> RISAF_REGZCFGR {
        RISAF_REGZCFGR(0)
    }
}
impl core::fmt::Debug for RISAF_REGZCFGR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("RISAF_REGZCFGR")
            .field("SREN", &self.SREN())
            .field("RLOCK", &self.RLOCK())
            .field("SRCID", &self.SRCID())
            .field("SEC", &self.SEC())
            .field("PRIV", &self.PRIV())
            .field("RDEN", &self.RDEN())
            .field("WREN", &self.WREN())
            .field("ENC", &self.ENC())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for RISAF_REGZCFGR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "RISAF_REGZCFGR {{ SREN: {=bool:?}, RLOCK: {=bool:?}, SRCID: {=u8:?}, SEC: {=bool:?}, PRIV: {=bool:?}, RDEN: {=bool:?}, WREN: {=bool:?}, ENC: {=u8:?} }}",
            self.SREN(),
            self.RLOCK(),
            self.SRCID(),
            self.SEC(),
            self.PRIV(),
            self.RDEN(),
            self.WREN(),
            self.ENC()
        )
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RISAF_REGZENDR(pub u32);
impl RISAF_REGZENDR {
    #[must_use]
    #[inline(always)]
    pub const fn SADDEND(&self) -> u32 {
        let val = (self.0 >> 0usize) & 0xffff_ffff;
        val as u32
    }
    #[inline(always)]
    pub const fn set_SADDEND(&mut self, val: u32) {
        self.0 = (self.0 & !(0xffff_ffff << 0usize)) | (((val as u32) & 0xffff_ffff) << 0usize);
    }
}
impl Default for RISAF_REGZENDR {
    #[inline(always)]
    fn default() -> RISAF_REGZENDR {
        RISAF_REGZENDR(0)
    }
}
impl core::fmt::Debug for RISAF_REGZENDR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("RISAF_REGZENDR")
            .field("SADDEND", &self.SADDEND())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for RISAF_REGZENDR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(f, "RISAF_REGZENDR {{ SADDEND: {=u32:?} }}", self.SADDEND())
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RISAF_REGZNESTR(pub u32);
impl RISAF_REGZNESTR {
    #[doc = "0x00000004"]
    #[must_use]
    #[inline(always)]
    pub const fn DCEN(&self) -> bool {
        let val = (self.0 >> 2usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000004"]
    #[inline(always)]
    pub const fn set_DCEN(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 2usize)) | (((val as u32) & 0x01) << 2usize);
    }
    #[doc = "0x00000000"]
    #[must_use]
    #[inline(always)]
    pub const fn DCCID(&self) -> u8 {
        let val = (self.0 >> 4usize) & 0x07;
        val as u8
    }
    #[doc = "0x00000000"]
    #[inline(always)]
    pub const fn set_DCCID(&mut self, val: u8) {
        self.0 = (self.0 & !(0x07 << 4usize)) | (((val as u32) & 0x07) << 4usize);
    }
}
impl Default for RISAF_REGZNESTR {
    #[inline(always)]
    fn default() -> RISAF_REGZNESTR {
        RISAF_REGZNESTR(0)
    }
}
impl core::fmt::Debug for RISAF_REGZNESTR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("RISAF_REGZNESTR")
            .field("DCEN", &self.DCEN())
            .field("DCCID", &self.DCCID())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for RISAF_REGZNESTR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "RISAF_REGZNESTR {{ DCEN: {=bool:?}, DCCID: {=u8:?} }}",
            self.DCEN(),
            self.DCCID()
        )
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RISAF_REGZSTARTR(pub u32);
impl RISAF_REGZSTARTR {
    #[must_use]
    #[inline(always)]
    pub const fn SADDSTART(&self) -> u32 {
        let val = (self.0 >> 0usize) & 0xffff_ffff;
        val as u32
    }
    #[inline(always)]
    pub const fn set_SADDSTART(&mut self, val: u32) {
        self.0 = (self.0 & !(0xffff_ffff << 0usize)) | (((val as u32) & 0xffff_ffff) << 0usize);
    }
}
impl Default for RISAF_REGZSTARTR {
    #[inline(always)]
    fn default() -> RISAF_REGZSTARTR {
        RISAF_REGZSTARTR(0)
    }
}
impl core::fmt::Debug for RISAF_REGZSTARTR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("RISAF_REGZSTARTR")
            .field("SADDSTART", &self.SADDSTART())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for RISAF_REGZSTARTR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "RISAF_REGZSTARTR {{ SADDSTART: {=u32:?} }}",
            self.SADDSTART()
        )
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RISAF_SIDR(pub u32);
impl RISAF_SIDR {
    #[must_use]
    #[inline(always)]
    pub const fn SID(&self) -> u32 {
        let val = (self.0 >> 0usize) & 0xffff_ffff;
        val as u32
    }
    #[inline(always)]
    pub const fn set_SID(&mut self, val: u32) {
        self.0 = (self.0 & !(0xffff_ffff << 0usize)) | (((val as u32) & 0xffff_ffff) << 0usize);
    }
}
impl Default for RISAF_SIDR {
    #[inline(always)]
    fn default() -> RISAF_SIDR {
        RISAF_SIDR(0)
    }
}
impl core::fmt::Debug for RISAF_SIDR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("RISAF_SIDR")
            .field("SID", &self.SID())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for RISAF_SIDR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(f, "RISAF_SIDR {{ SID: {=u32:?} }}", self.SID())
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RISAF_SR(pub u32);
impl RISAF_SR {
    #[doc = "0x00000001"]
    #[must_use]
    #[inline(always)]
    pub const fn KEYVALID(&self) -> bool {
        let val = (self.0 >> 0usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000001"]
    #[inline(always)]
    pub const fn set_KEYVALID(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 0usize)) | (((val as u32) & 0x01) << 0usize);
    }
    #[doc = "0x00000002"]
    #[must_use]
    #[inline(always)]
    pub const fn KEYRDY(&self) -> bool {
        let val = (self.0 >> 1usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000002"]
    #[inline(always)]
    pub const fn set_KEYRDY(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 1usize)) | (((val as u32) & 0x01) << 1usize);
    }
    #[must_use]
    #[inline(always)]
    pub const fn ENCDIS(&self) -> bool {
        let val = (self.0 >> 2usize) & 0x01;
        val != 0
    }
    #[inline(always)]
    pub const fn set_ENCDIS(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 2usize)) | (((val as u32) & 0x01) << 2usize);
    }
}
impl Default for RISAF_SR {
    #[inline(always)]
    fn default() -> RISAF_SR {
        RISAF_SR(0)
    }
}
impl core::fmt::Debug for RISAF_SR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("RISAF_SR")
            .field("KEYVALID", &self.KEYVALID())
            .field("KEYRDY", &self.KEYRDY())
            .field("ENCDIS", &self.ENCDIS())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for RISAF_SR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "RISAF_SR {{ KEYVALID: {=bool:?}, KEYRDY: {=bool:?}, ENCDIS: {=bool:?} }}",
            self.KEYVALID(),
            self.KEYRDY(),
            self.ENCDIS()
        )
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RISAF_VERR(pub u32);
impl RISAF_VERR {
    #[doc = "0x0000000F"]
    #[must_use]
    #[inline(always)]
    pub const fn MINREV(&self) -> u8 {
        let val = (self.0 >> 0usize) & 0x0f;
        val as u8
    }
    #[doc = "0x0000000F"]
    #[inline(always)]
    pub const fn set_MINREV(&mut self, val: u8) {
        self.0 = (self.0 & !(0x0f << 0usize)) | (((val as u32) & 0x0f) << 0usize);
    }
    #[must_use]
    #[inline(always)]
    pub const fn MAJREV(&self) -> u8 {
        let val = (self.0 >> 4usize) & 0x0f;
        val as u8
    }
    #[inline(always)]
    pub const fn set_MAJREV(&mut self, val: u8) {
        self.0 = (self.0 & !(0x0f << 4usize)) | (((val as u32) & 0x0f) << 4usize);
    }
}
impl Default for RISAF_VERR {
    #[inline(always)]
    fn default() -> RISAF_VERR {
        RISAF_VERR(0)
    }
}
impl core::fmt::Debug for RISAF_VERR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("RISAF_VERR")
            .field("MINREV", &self.MINREV())
            .field("MAJREV", &self.MAJREV())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for RISAF_VERR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "RISAF_VERR {{ MINREV: {=u8:?}, MAJREV: {=u8:?} }}",
            self.MINREV(),
            self.MAJREV()
        )
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RISAF_XCR(pub u32);
impl RISAF_XCR {
    #[doc = "0x00000001"]
    #[must_use]
    #[inline(always)]
    pub const fn XLOCK(&self) -> bool {
        let val = (self.0 >> 0usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000001"]
    #[inline(always)]
    pub const fn set_XLOCK(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 0usize)) | (((val as u32) & 0x01) << 0usize);
    }
    #[doc = "0x00000002"]
    #[must_use]
    #[inline(always)]
    pub const fn MKLOCK(&self) -> bool {
        let val = (self.0 >> 1usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000002"]
    #[inline(always)]
    pub const fn set_MKLOCK(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 1usize)) | (((val as u32) & 0x01) << 1usize);
    }
    #[must_use]
    #[inline(always)]
    pub const fn CIPHERSEL(&self) -> u8 {
        let val = (self.0 >> 4usize) & 0x03;
        val as u8
    }
    #[inline(always)]
    pub const fn set_CIPHERSEL(&mut self, val: u8) {
        self.0 = (self.0 & !(0x03 << 4usize)) | (((val as u32) & 0x03) << 4usize);
    }
}
impl Default for RISAF_XCR {
    #[inline(always)]
    fn default() -> RISAF_XCR {
        RISAF_XCR(0)
    }
}
impl core::fmt::Debug for RISAF_XCR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("RISAF_XCR")
            .field("XLOCK", &self.XLOCK())
            .field("MKLOCK", &self.MKLOCK())
            .field("CIPHERSEL", &self.CIPHERSEL())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for RISAF_XCR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "RISAF_XCR {{ XLOCK: {=bool:?}, MKLOCK: {=bool:?}, CIPHERSEL: {=u8:?} }}",
            self.XLOCK(),
            self.MKLOCK(),
            self.CIPHERSEL()
        )
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RISAF_XSR(pub u32);
impl RISAF_XSR {
    #[must_use]
    #[inline(always)]
    pub const fn MKVALID(&self) -> bool {
        let val = (self.0 >> 0usize) & 0x01;
        val != 0
    }
    #[inline(always)]
    pub const fn set_MKVALID(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 0usize)) | (((val as u32) & 0x01) << 0usize);
    }
}
impl Default for RISAF_XSR {
    #[inline(always)]
    fn default() -> RISAF_XSR {
        RISAF_XSR(0)
    }
}
impl core::fmt::Debug for RISAF_XSR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("RISAF_XSR")
            .field("MKVALID", &self.MKVALID())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for RISAF_XSR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(f, "RISAF_XSR {{ MKVALID: {=bool:?} }}", self.MKVALID())
    }
}
