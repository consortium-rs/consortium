#![allow(non_camel_case_types)]
#![allow(non_snake_case)]
#![allow(non_upper_case_globals)]
#![doc = "Peripheral access API (generated using chiptool v0.1.0 (bcf538a 2026-05-18))"]
#[doc = ""]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RISAB {
    ptr: *mut u8,
}
unsafe impl Send for RISAB {}
unsafe impl Sync for RISAB {}
impl RISAB {
    #[inline(always)]
    pub const unsafe fn from_ptr(ptr: *mut ()) -> Self {
        Self { ptr: ptr as _ }
    }
    #[inline(always)]
    pub const fn as_ptr(&self) -> *mut () {
        self.ptr as _
    }
    #[doc = "RISAB Configuration register"]
    #[inline(always)]
    pub const fn CR(self) -> crate::common::Reg<RISAB_CR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0usize) as _) }
    }
    #[doc = "RISAB Illegal access status register"]
    #[inline(always)]
    pub const fn IASR(self) -> crate::common::Reg<RISAB_IASR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x08usize) as _) }
    }
    #[doc = "RISAB Illegal access clear register"]
    #[inline(always)]
    pub const fn IACR(self) -> crate::common::Reg<RISAB_IACR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0cusize) as _) }
    }
    #[doc = "RISAB RIF configuration lock register"]
    #[inline(always)]
    pub const fn RIFLOCKR(self) -> crate::common::Reg<RISAB_RIFLOCKR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x10usize) as _) }
    }
    #[doc = "RISAB Illegal access error status register"]
    #[inline(always)]
    pub const fn IAESR(self) -> crate::common::Reg<RISAB_IAESR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x20usize) as _) }
    }
    #[doc = "RISAB Illegal address register"]
    #[inline(always)]
    pub const fn IADDR(self) -> crate::common::Reg<RISAB_IADDR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x24usize) as _) }
    }
    #[doc = "RISAB Page x Security configuration register, 0x100-0x17C"]
    #[inline(always)]
    pub const fn PGSECCFGR(
        self,
        n: usize,
    ) -> crate::common::Reg<RISAB_PGSECCFGR, crate::common::RW> {
        assert!(n < 32usize);
        unsafe {
            crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0100usize + n * 4usize) as _)
        }
    }
    #[doc = "RISAB Page x Privileged configuration register, 0x200-0x27C"]
    #[inline(always)]
    pub const fn PGPRIVCFGR(
        self,
        n: usize,
    ) -> crate::common::Reg<RISAB_PGPRIVCFGR, crate::common::RW> {
        assert!(n < 32usize);
        unsafe {
            crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0200usize + n * 4usize) as _)
        }
    }
    #[doc = "RISAB Page x privileged configuration register for compartment 2, 0x600-0x67C"]
    #[inline(always)]
    pub const fn PGC2PRIVCFGR(
        self,
        n: usize,
    ) -> crate::common::Reg<RISAB_PGC2PRIVCFGR, crate::common::RW> {
        assert!(n < 32usize);
        unsafe {
            crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0600usize + n * 4usize) as _)
        }
    }
    #[inline(always)]
    pub const fn CID(self, n: usize) -> RISAB_PageComp {
        assert!(n < 7usize);
        unsafe { RISAB_PageComp::from_ptr(self.ptr.wrapping_add(0x0800usize + n * 32usize) as _) }
    }
    #[doc = "RISAB Compartment configuration for page x, 0xA00-0xA7C"]
    #[inline(always)]
    pub const fn PGCIDCFGR(
        self,
        n: usize,
    ) -> crate::common::Reg<RISAB_PGCIDCFGR, crate::common::RW> {
        assert!(n < 32usize);
        unsafe {
            crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0920usize + n * 4usize) as _)
        }
    }
    #[doc = "RISAB HW configuration register 3"]
    #[inline(always)]
    pub const fn HWCFGR3(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0fe8usize) as _) }
    }
    #[doc = "RISAB HW configuration register 2"]
    #[inline(always)]
    pub const fn HWCFGR2(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0fecusize) as _) }
    }
    #[doc = "RISAB HW configuration register 1"]
    #[inline(always)]
    pub const fn HWCFGR1(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0ff0usize) as _) }
    }
    #[doc = "RISAB Version register"]
    #[inline(always)]
    pub const fn VERR(self) -> crate::common::Reg<RISAB_VERR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0ff4usize) as _) }
    }
    #[doc = "RISAB Identification register"]
    #[inline(always)]
    pub const fn IPIDR(self) -> crate::common::Reg<RISAB_IPIDR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0ff8usize) as _) }
    }
    #[doc = "RISAB Size ID register"]
    #[inline(always)]
    pub const fn SIDR(self) -> crate::common::Reg<RISAB_SIDR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0ffcusize) as _) }
    }
}
#[doc = ""]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RISAB_PageComp {
    ptr: *mut u8,
}
unsafe impl Send for RISAB_PageComp {}
unsafe impl Sync for RISAB_PageComp {}
impl RISAB_PageComp {
    #[inline(always)]
    pub const unsafe fn from_ptr(ptr: *mut ()) -> Self {
        Self { ptr: ptr as _ }
    }
    #[inline(always)]
    pub const fn as_ptr(&self) -> *mut () {
        self.ptr as _
    }
    #[doc = "RISAB Compartment privilege configuration register"]
    #[inline(always)]
    pub const fn PRIVCFGR(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0usize) as _) }
    }
    #[doc = "RISAB Compartment read configuration register"]
    #[inline(always)]
    pub const fn RDCFGR(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x08usize) as _) }
    }
    #[doc = "RISAB Compartment write configuration register"]
    #[inline(always)]
    pub const fn WRCFGR(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x10usize) as _) }
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RISAB_CR(pub u32);
impl RISAB_CR {
    #[doc = "0x00000001"]
    #[must_use]
    #[inline(always)]
    pub const fn GLOCK(&self) -> bool {
        let val = (self.0 >> 0usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000001"]
    #[inline(always)]
    pub const fn set_GLOCK(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 0usize)) | (((val as u32) & 0x01) << 0usize);
    }
    #[must_use]
    #[inline(always)]
    pub const fn SRWIAD(&self) -> bool {
        let val = (self.0 >> 31usize) & 0x01;
        val != 0
    }
    #[inline(always)]
    pub const fn set_SRWIAD(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 31usize)) | (((val as u32) & 0x01) << 31usize);
    }
}
impl Default for RISAB_CR {
    #[inline(always)]
    fn default() -> RISAB_CR {
        RISAB_CR(0)
    }
}
impl core::fmt::Debug for RISAB_CR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("RISAB_CR")
            .field("GLOCK", &self.GLOCK())
            .field("SRWIAD", &self.SRWIAD())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for RISAB_CR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "RISAB_CR {{ GLOCK: {=bool:?}, SRWIAD: {=bool:?} }}",
            self.GLOCK(),
            self.SRWIAD()
        )
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RISAB_IACR(pub u32);
impl RISAB_IACR {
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
    #[must_use]
    #[inline(always)]
    pub const fn IAEF(&self) -> bool {
        let val = (self.0 >> 1usize) & 0x01;
        val != 0
    }
    #[inline(always)]
    pub const fn set_IAEF(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 1usize)) | (((val as u32) & 0x01) << 1usize);
    }
}
impl Default for RISAB_IACR {
    #[inline(always)]
    fn default() -> RISAB_IACR {
        RISAB_IACR(0)
    }
}
impl core::fmt::Debug for RISAB_IACR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("RISAB_IACR")
            .field("CAEF", &self.CAEF())
            .field("IAEF", &self.IAEF())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for RISAB_IACR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "RISAB_IACR {{ CAEF: {=bool:?}, IAEF: {=bool:?} }}",
            self.CAEF(),
            self.IAEF()
        )
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RISAB_IADDR(pub u32);
impl RISAB_IADDR {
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
impl Default for RISAB_IADDR {
    #[inline(always)]
    fn default() -> RISAB_IADDR {
        RISAB_IADDR(0)
    }
}
impl core::fmt::Debug for RISAB_IADDR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("RISAB_IADDR")
            .field("IADD", &self.IADD())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for RISAB_IADDR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(f, "RISAB_IADDR {{ IADD: {=u32:?} }}", self.IADD())
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RISAB_IAESR(pub u32);
impl RISAB_IAESR {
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
impl Default for RISAB_IAESR {
    #[inline(always)]
    fn default() -> RISAB_IAESR {
        RISAB_IAESR(0)
    }
}
impl core::fmt::Debug for RISAB_IAESR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("RISAB_IAESR")
            .field("IACID", &self.IACID())
            .field("IAPRIV", &self.IAPRIV())
            .field("IASEC", &self.IASEC())
            .field("IANRW", &self.IANRW())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for RISAB_IAESR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "RISAB_IAESR {{ IACID: {=u8:?}, IAPRIV: {=bool:?}, IASEC: {=bool:?}, IANRW: {=bool:?} }}",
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
pub struct RISAB_IASR(pub u32);
impl RISAB_IASR {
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
    #[must_use]
    #[inline(always)]
    pub const fn IAEF(&self) -> bool {
        let val = (self.0 >> 1usize) & 0x01;
        val != 0
    }
    #[inline(always)]
    pub const fn set_IAEF(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 1usize)) | (((val as u32) & 0x01) << 1usize);
    }
}
impl Default for RISAB_IASR {
    #[inline(always)]
    fn default() -> RISAB_IASR {
        RISAB_IASR(0)
    }
}
impl core::fmt::Debug for RISAB_IASR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("RISAB_IASR")
            .field("CAEF", &self.CAEF())
            .field("IAEF", &self.IAEF())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for RISAB_IASR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "RISAB_IASR {{ CAEF: {=bool:?}, IAEF: {=bool:?} }}",
            self.CAEF(),
            self.IAEF()
        )
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RISAB_IPIDR(pub u32);
impl RISAB_IPIDR {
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
impl Default for RISAB_IPIDR {
    #[inline(always)]
    fn default() -> RISAB_IPIDR {
        RISAB_IPIDR(0)
    }
}
impl core::fmt::Debug for RISAB_IPIDR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("RISAB_IPIDR")
            .field("ID", &self.ID())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for RISAB_IPIDR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(f, "RISAB_IPIDR {{ ID: {=u32:?} }}", self.ID())
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RISAB_PGC2PRIVCFGR(pub u32);
impl RISAB_PGC2PRIVCFGR {
    #[doc = "0x00000001"]
    #[must_use]
    #[inline(always)]
    pub const fn PRIV0(&self) -> bool {
        let val = (self.0 >> 0usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000001"]
    #[inline(always)]
    pub const fn set_PRIV0(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 0usize)) | (((val as u32) & 0x01) << 0usize);
    }
    #[doc = "0x00000002"]
    #[must_use]
    #[inline(always)]
    pub const fn PRIV1(&self) -> bool {
        let val = (self.0 >> 1usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000002"]
    #[inline(always)]
    pub const fn set_PRIV1(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 1usize)) | (((val as u32) & 0x01) << 1usize);
    }
    #[doc = "0x00000004"]
    #[must_use]
    #[inline(always)]
    pub const fn PRIV2(&self) -> bool {
        let val = (self.0 >> 2usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000004"]
    #[inline(always)]
    pub const fn set_PRIV2(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 2usize)) | (((val as u32) & 0x01) << 2usize);
    }
    #[doc = "0x00000008"]
    #[must_use]
    #[inline(always)]
    pub const fn PRIV3(&self) -> bool {
        let val = (self.0 >> 3usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000008"]
    #[inline(always)]
    pub const fn set_PRIV3(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 3usize)) | (((val as u32) & 0x01) << 3usize);
    }
    #[doc = "0x00000010"]
    #[must_use]
    #[inline(always)]
    pub const fn PRIV4(&self) -> bool {
        let val = (self.0 >> 4usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000010"]
    #[inline(always)]
    pub const fn set_PRIV4(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 4usize)) | (((val as u32) & 0x01) << 4usize);
    }
    #[doc = "0x00000020"]
    #[must_use]
    #[inline(always)]
    pub const fn PRIV5(&self) -> bool {
        let val = (self.0 >> 5usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000020"]
    #[inline(always)]
    pub const fn set_PRIV5(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 5usize)) | (((val as u32) & 0x01) << 5usize);
    }
    #[doc = "0x00000040"]
    #[must_use]
    #[inline(always)]
    pub const fn PRIV6(&self) -> bool {
        let val = (self.0 >> 6usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000040"]
    #[inline(always)]
    pub const fn set_PRIV6(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 6usize)) | (((val as u32) & 0x01) << 6usize);
    }
    #[must_use]
    #[inline(always)]
    pub const fn PRIV7(&self) -> bool {
        let val = (self.0 >> 7usize) & 0x01;
        val != 0
    }
    #[inline(always)]
    pub const fn set_PRIV7(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 7usize)) | (((val as u32) & 0x01) << 7usize);
    }
}
impl Default for RISAB_PGC2PRIVCFGR {
    #[inline(always)]
    fn default() -> RISAB_PGC2PRIVCFGR {
        RISAB_PGC2PRIVCFGR(0)
    }
}
impl core::fmt::Debug for RISAB_PGC2PRIVCFGR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("RISAB_PGC2PRIVCFGR")
            .field("PRIV0", &self.PRIV0())
            .field("PRIV1", &self.PRIV1())
            .field("PRIV2", &self.PRIV2())
            .field("PRIV3", &self.PRIV3())
            .field("PRIV4", &self.PRIV4())
            .field("PRIV5", &self.PRIV5())
            .field("PRIV6", &self.PRIV6())
            .field("PRIV7", &self.PRIV7())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for RISAB_PGC2PRIVCFGR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "RISAB_PGC2PRIVCFGR {{ PRIV0: {=bool:?}, PRIV1: {=bool:?}, PRIV2: {=bool:?}, PRIV3: {=bool:?}, PRIV4: {=bool:?}, PRIV5: {=bool:?}, PRIV6: {=bool:?}, PRIV7: {=bool:?} }}",
            self.PRIV0(),
            self.PRIV1(),
            self.PRIV2(),
            self.PRIV3(),
            self.PRIV4(),
            self.PRIV5(),
            self.PRIV6(),
            self.PRIV7()
        )
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RISAB_PGCIDCFGR(pub u32);
impl RISAB_PGCIDCFGR {
    #[doc = "0x00000001"]
    #[must_use]
    #[inline(always)]
    pub const fn CFEN(&self) -> bool {
        let val = (self.0 >> 0usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000001"]
    #[inline(always)]
    pub const fn set_CFEN(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 0usize)) | (((val as u32) & 0x01) << 0usize);
    }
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
impl Default for RISAB_PGCIDCFGR {
    #[inline(always)]
    fn default() -> RISAB_PGCIDCFGR {
        RISAB_PGCIDCFGR(0)
    }
}
impl core::fmt::Debug for RISAB_PGCIDCFGR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("RISAB_PGCIDCFGR")
            .field("CFEN", &self.CFEN())
            .field("DCEN", &self.DCEN())
            .field("DCCID", &self.DCCID())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for RISAB_PGCIDCFGR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "RISAB_PGCIDCFGR {{ CFEN: {=bool:?}, DCEN: {=bool:?}, DCCID: {=u8:?} }}",
            self.CFEN(),
            self.DCEN(),
            self.DCCID()
        )
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RISAB_PGPRIVCFGR(pub u32);
impl RISAB_PGPRIVCFGR {
    #[doc = "0x00000001"]
    #[must_use]
    #[inline(always)]
    pub const fn PRIV0(&self) -> bool {
        let val = (self.0 >> 0usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000001"]
    #[inline(always)]
    pub const fn set_PRIV0(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 0usize)) | (((val as u32) & 0x01) << 0usize);
    }
    #[doc = "0x00000002"]
    #[must_use]
    #[inline(always)]
    pub const fn PRIV1(&self) -> bool {
        let val = (self.0 >> 1usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000002"]
    #[inline(always)]
    pub const fn set_PRIV1(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 1usize)) | (((val as u32) & 0x01) << 1usize);
    }
    #[doc = "0x00000004"]
    #[must_use]
    #[inline(always)]
    pub const fn PRIV2(&self) -> bool {
        let val = (self.0 >> 2usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000004"]
    #[inline(always)]
    pub const fn set_PRIV2(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 2usize)) | (((val as u32) & 0x01) << 2usize);
    }
    #[doc = "0x00000008"]
    #[must_use]
    #[inline(always)]
    pub const fn PRIV3(&self) -> bool {
        let val = (self.0 >> 3usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000008"]
    #[inline(always)]
    pub const fn set_PRIV3(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 3usize)) | (((val as u32) & 0x01) << 3usize);
    }
    #[doc = "0x00000010"]
    #[must_use]
    #[inline(always)]
    pub const fn PRIV4(&self) -> bool {
        let val = (self.0 >> 4usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000010"]
    #[inline(always)]
    pub const fn set_PRIV4(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 4usize)) | (((val as u32) & 0x01) << 4usize);
    }
    #[doc = "0x00000020"]
    #[must_use]
    #[inline(always)]
    pub const fn PRIV5(&self) -> bool {
        let val = (self.0 >> 5usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000020"]
    #[inline(always)]
    pub const fn set_PRIV5(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 5usize)) | (((val as u32) & 0x01) << 5usize);
    }
    #[doc = "0x00000040"]
    #[must_use]
    #[inline(always)]
    pub const fn PRIV6(&self) -> bool {
        let val = (self.0 >> 6usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000040"]
    #[inline(always)]
    pub const fn set_PRIV6(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 6usize)) | (((val as u32) & 0x01) << 6usize);
    }
    #[must_use]
    #[inline(always)]
    pub const fn PRIV7(&self) -> bool {
        let val = (self.0 >> 7usize) & 0x01;
        val != 0
    }
    #[inline(always)]
    pub const fn set_PRIV7(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 7usize)) | (((val as u32) & 0x01) << 7usize);
    }
}
impl Default for RISAB_PGPRIVCFGR {
    #[inline(always)]
    fn default() -> RISAB_PGPRIVCFGR {
        RISAB_PGPRIVCFGR(0)
    }
}
impl core::fmt::Debug for RISAB_PGPRIVCFGR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("RISAB_PGPRIVCFGR")
            .field("PRIV0", &self.PRIV0())
            .field("PRIV1", &self.PRIV1())
            .field("PRIV2", &self.PRIV2())
            .field("PRIV3", &self.PRIV3())
            .field("PRIV4", &self.PRIV4())
            .field("PRIV5", &self.PRIV5())
            .field("PRIV6", &self.PRIV6())
            .field("PRIV7", &self.PRIV7())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for RISAB_PGPRIVCFGR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "RISAB_PGPRIVCFGR {{ PRIV0: {=bool:?}, PRIV1: {=bool:?}, PRIV2: {=bool:?}, PRIV3: {=bool:?}, PRIV4: {=bool:?}, PRIV5: {=bool:?}, PRIV6: {=bool:?}, PRIV7: {=bool:?} }}",
            self.PRIV0(),
            self.PRIV1(),
            self.PRIV2(),
            self.PRIV3(),
            self.PRIV4(),
            self.PRIV5(),
            self.PRIV6(),
            self.PRIV7()
        )
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RISAB_PGSECCFGR(pub u32);
impl RISAB_PGSECCFGR {
    #[doc = "0x00000001"]
    #[must_use]
    #[inline(always)]
    pub const fn SEC0(&self) -> bool {
        let val = (self.0 >> 0usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000001"]
    #[inline(always)]
    pub const fn set_SEC0(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 0usize)) | (((val as u32) & 0x01) << 0usize);
    }
    #[doc = "0x00000002"]
    #[must_use]
    #[inline(always)]
    pub const fn SEC1(&self) -> bool {
        let val = (self.0 >> 1usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000002"]
    #[inline(always)]
    pub const fn set_SEC1(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 1usize)) | (((val as u32) & 0x01) << 1usize);
    }
    #[doc = "0x00000004"]
    #[must_use]
    #[inline(always)]
    pub const fn SEC2(&self) -> bool {
        let val = (self.0 >> 2usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000004"]
    #[inline(always)]
    pub const fn set_SEC2(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 2usize)) | (((val as u32) & 0x01) << 2usize);
    }
    #[doc = "0x00000008"]
    #[must_use]
    #[inline(always)]
    pub const fn SEC3(&self) -> bool {
        let val = (self.0 >> 3usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000008"]
    #[inline(always)]
    pub const fn set_SEC3(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 3usize)) | (((val as u32) & 0x01) << 3usize);
    }
    #[doc = "0x00000010"]
    #[must_use]
    #[inline(always)]
    pub const fn SEC4(&self) -> bool {
        let val = (self.0 >> 4usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000010"]
    #[inline(always)]
    pub const fn set_SEC4(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 4usize)) | (((val as u32) & 0x01) << 4usize);
    }
    #[doc = "0x00000020"]
    #[must_use]
    #[inline(always)]
    pub const fn SEC5(&self) -> bool {
        let val = (self.0 >> 5usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000020"]
    #[inline(always)]
    pub const fn set_SEC5(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 5usize)) | (((val as u32) & 0x01) << 5usize);
    }
    #[doc = "0x00000040"]
    #[must_use]
    #[inline(always)]
    pub const fn SEC6(&self) -> bool {
        let val = (self.0 >> 6usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000040"]
    #[inline(always)]
    pub const fn set_SEC6(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 6usize)) | (((val as u32) & 0x01) << 6usize);
    }
    #[must_use]
    #[inline(always)]
    pub const fn SEC7(&self) -> bool {
        let val = (self.0 >> 7usize) & 0x01;
        val != 0
    }
    #[inline(always)]
    pub const fn set_SEC7(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 7usize)) | (((val as u32) & 0x01) << 7usize);
    }
}
impl Default for RISAB_PGSECCFGR {
    #[inline(always)]
    fn default() -> RISAB_PGSECCFGR {
        RISAB_PGSECCFGR(0)
    }
}
impl core::fmt::Debug for RISAB_PGSECCFGR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("RISAB_PGSECCFGR")
            .field("SEC0", &self.SEC0())
            .field("SEC1", &self.SEC1())
            .field("SEC2", &self.SEC2())
            .field("SEC3", &self.SEC3())
            .field("SEC4", &self.SEC4())
            .field("SEC5", &self.SEC5())
            .field("SEC6", &self.SEC6())
            .field("SEC7", &self.SEC7())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for RISAB_PGSECCFGR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "RISAB_PGSECCFGR {{ SEC0: {=bool:?}, SEC1: {=bool:?}, SEC2: {=bool:?}, SEC3: {=bool:?}, SEC4: {=bool:?}, SEC5: {=bool:?}, SEC6: {=bool:?}, SEC7: {=bool:?} }}",
            self.SEC0(),
            self.SEC1(),
            self.SEC2(),
            self.SEC3(),
            self.SEC4(),
            self.SEC5(),
            self.SEC6(),
            self.SEC7()
        )
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RISAB_RIFLOCKR(pub u32);
impl RISAB_RIFLOCKR {
    #[doc = "0x00000001"]
    #[must_use]
    #[inline(always)]
    pub const fn RLOCK0(&self) -> bool {
        let val = (self.0 >> 0usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000001"]
    #[inline(always)]
    pub const fn set_RLOCK0(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 0usize)) | (((val as u32) & 0x01) << 0usize);
    }
    #[doc = "0x00000010"]
    #[must_use]
    #[inline(always)]
    pub const fn RLOCK4(&self) -> bool {
        let val = (self.0 >> 4usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000010"]
    #[inline(always)]
    pub const fn set_RLOCK4(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 4usize)) | (((val as u32) & 0x01) << 4usize);
    }
    #[doc = "0x00000020"]
    #[must_use]
    #[inline(always)]
    pub const fn RLOCK5(&self) -> bool {
        let val = (self.0 >> 5usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000020"]
    #[inline(always)]
    pub const fn set_RLOCK5(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 5usize)) | (((val as u32) & 0x01) << 5usize);
    }
    #[doc = "0x00000040"]
    #[must_use]
    #[inline(always)]
    pub const fn RLOCK6(&self) -> bool {
        let val = (self.0 >> 6usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000040"]
    #[inline(always)]
    pub const fn set_RLOCK6(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 6usize)) | (((val as u32) & 0x01) << 6usize);
    }
    #[doc = "0x00000080"]
    #[must_use]
    #[inline(always)]
    pub const fn RLOCK7(&self) -> bool {
        let val = (self.0 >> 7usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000080"]
    #[inline(always)]
    pub const fn set_RLOCK7(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 7usize)) | (((val as u32) & 0x01) << 7usize);
    }
    #[doc = "0x00000100"]
    #[must_use]
    #[inline(always)]
    pub const fn RLOCK8(&self) -> bool {
        let val = (self.0 >> 8usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000100"]
    #[inline(always)]
    pub const fn set_RLOCK8(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 8usize)) | (((val as u32) & 0x01) << 8usize);
    }
    #[doc = "0x00000200"]
    #[must_use]
    #[inline(always)]
    pub const fn RLOCK9(&self) -> bool {
        let val = (self.0 >> 9usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000200"]
    #[inline(always)]
    pub const fn set_RLOCK9(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 9usize)) | (((val as u32) & 0x01) << 9usize);
    }
    #[doc = "0x00000400"]
    #[must_use]
    #[inline(always)]
    pub const fn RLOCK10(&self) -> bool {
        let val = (self.0 >> 10usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000400"]
    #[inline(always)]
    pub const fn set_RLOCK10(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 10usize)) | (((val as u32) & 0x01) << 10usize);
    }
    #[doc = "0x00000800"]
    #[must_use]
    #[inline(always)]
    pub const fn RLOCK11(&self) -> bool {
        let val = (self.0 >> 11usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000800"]
    #[inline(always)]
    pub const fn set_RLOCK11(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 11usize)) | (((val as u32) & 0x01) << 11usize);
    }
    #[doc = "0x00001000"]
    #[must_use]
    #[inline(always)]
    pub const fn RLOCK12(&self) -> bool {
        let val = (self.0 >> 12usize) & 0x01;
        val != 0
    }
    #[doc = "0x00001000"]
    #[inline(always)]
    pub const fn set_RLOCK12(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 12usize)) | (((val as u32) & 0x01) << 12usize);
    }
    #[doc = "0x00002000"]
    #[must_use]
    #[inline(always)]
    pub const fn RLOCK13(&self) -> bool {
        let val = (self.0 >> 13usize) & 0x01;
        val != 0
    }
    #[doc = "0x00002000"]
    #[inline(always)]
    pub const fn set_RLOCK13(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 13usize)) | (((val as u32) & 0x01) << 13usize);
    }
    #[doc = "0x00004000"]
    #[must_use]
    #[inline(always)]
    pub const fn RLOCK14(&self) -> bool {
        let val = (self.0 >> 14usize) & 0x01;
        val != 0
    }
    #[doc = "0x00004000"]
    #[inline(always)]
    pub const fn set_RLOCK14(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 14usize)) | (((val as u32) & 0x01) << 14usize);
    }
    #[doc = "0x00008000"]
    #[must_use]
    #[inline(always)]
    pub const fn RLOCK15(&self) -> bool {
        let val = (self.0 >> 15usize) & 0x01;
        val != 0
    }
    #[doc = "0x00008000"]
    #[inline(always)]
    pub const fn set_RLOCK15(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 15usize)) | (((val as u32) & 0x01) << 15usize);
    }
    #[doc = "0x00010000"]
    #[must_use]
    #[inline(always)]
    pub const fn RLOCK16(&self) -> bool {
        let val = (self.0 >> 16usize) & 0x01;
        val != 0
    }
    #[doc = "0x00010000"]
    #[inline(always)]
    pub const fn set_RLOCK16(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 16usize)) | (((val as u32) & 0x01) << 16usize);
    }
    #[doc = "0x00020000"]
    #[must_use]
    #[inline(always)]
    pub const fn RLOCK17(&self) -> bool {
        let val = (self.0 >> 17usize) & 0x01;
        val != 0
    }
    #[doc = "0x00020000"]
    #[inline(always)]
    pub const fn set_RLOCK17(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 17usize)) | (((val as u32) & 0x01) << 17usize);
    }
    #[doc = "0x00040000"]
    #[must_use]
    #[inline(always)]
    pub const fn RLOCK18(&self) -> bool {
        let val = (self.0 >> 18usize) & 0x01;
        val != 0
    }
    #[doc = "0x00040000"]
    #[inline(always)]
    pub const fn set_RLOCK18(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 18usize)) | (((val as u32) & 0x01) << 18usize);
    }
    #[doc = "0x00080000"]
    #[must_use]
    #[inline(always)]
    pub const fn RLOCK19(&self) -> bool {
        let val = (self.0 >> 19usize) & 0x01;
        val != 0
    }
    #[doc = "0x00080000"]
    #[inline(always)]
    pub const fn set_RLOCK19(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 19usize)) | (((val as u32) & 0x01) << 19usize);
    }
    #[doc = "0x00100000"]
    #[must_use]
    #[inline(always)]
    pub const fn RLOCK20(&self) -> bool {
        let val = (self.0 >> 20usize) & 0x01;
        val != 0
    }
    #[doc = "0x00100000"]
    #[inline(always)]
    pub const fn set_RLOCK20(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 20usize)) | (((val as u32) & 0x01) << 20usize);
    }
    #[doc = "0x00200000"]
    #[must_use]
    #[inline(always)]
    pub const fn RLOCK21(&self) -> bool {
        let val = (self.0 >> 21usize) & 0x01;
        val != 0
    }
    #[doc = "0x00200000"]
    #[inline(always)]
    pub const fn set_RLOCK21(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 21usize)) | (((val as u32) & 0x01) << 21usize);
    }
    #[doc = "0x00400000"]
    #[must_use]
    #[inline(always)]
    pub const fn RLOCK22(&self) -> bool {
        let val = (self.0 >> 22usize) & 0x01;
        val != 0
    }
    #[doc = "0x00400000"]
    #[inline(always)]
    pub const fn set_RLOCK22(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 22usize)) | (((val as u32) & 0x01) << 22usize);
    }
    #[doc = "0x00800000"]
    #[must_use]
    #[inline(always)]
    pub const fn RLOCK23(&self) -> bool {
        let val = (self.0 >> 23usize) & 0x01;
        val != 0
    }
    #[doc = "0x00800000"]
    #[inline(always)]
    pub const fn set_RLOCK23(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 23usize)) | (((val as u32) & 0x01) << 23usize);
    }
    #[doc = "0x01000000"]
    #[must_use]
    #[inline(always)]
    pub const fn RLOCK24(&self) -> bool {
        let val = (self.0 >> 24usize) & 0x01;
        val != 0
    }
    #[doc = "0x01000000"]
    #[inline(always)]
    pub const fn set_RLOCK24(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 24usize)) | (((val as u32) & 0x01) << 24usize);
    }
    #[doc = "0x02000000"]
    #[must_use]
    #[inline(always)]
    pub const fn RLOCK25(&self) -> bool {
        let val = (self.0 >> 25usize) & 0x01;
        val != 0
    }
    #[doc = "0x02000000"]
    #[inline(always)]
    pub const fn set_RLOCK25(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 25usize)) | (((val as u32) & 0x01) << 25usize);
    }
    #[doc = "0x04000000"]
    #[must_use]
    #[inline(always)]
    pub const fn RLOCK26(&self) -> bool {
        let val = (self.0 >> 26usize) & 0x01;
        val != 0
    }
    #[doc = "0x04000000"]
    #[inline(always)]
    pub const fn set_RLOCK26(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 26usize)) | (((val as u32) & 0x01) << 26usize);
    }
    #[doc = "0x08000000"]
    #[must_use]
    #[inline(always)]
    pub const fn RLOCK27(&self) -> bool {
        let val = (self.0 >> 27usize) & 0x01;
        val != 0
    }
    #[doc = "0x08000000"]
    #[inline(always)]
    pub const fn set_RLOCK27(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 27usize)) | (((val as u32) & 0x01) << 27usize);
    }
    #[doc = "0x10000000"]
    #[must_use]
    #[inline(always)]
    pub const fn RLOCK28(&self) -> bool {
        let val = (self.0 >> 28usize) & 0x01;
        val != 0
    }
    #[doc = "0x10000000"]
    #[inline(always)]
    pub const fn set_RLOCK28(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 28usize)) | (((val as u32) & 0x01) << 28usize);
    }
    #[doc = "0x20000000"]
    #[must_use]
    #[inline(always)]
    pub const fn RLOCK29(&self) -> bool {
        let val = (self.0 >> 29usize) & 0x01;
        val != 0
    }
    #[doc = "0x20000000"]
    #[inline(always)]
    pub const fn set_RLOCK29(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 29usize)) | (((val as u32) & 0x01) << 29usize);
    }
    #[doc = "0x40000000"]
    #[must_use]
    #[inline(always)]
    pub const fn RLOCK30(&self) -> bool {
        let val = (self.0 >> 30usize) & 0x01;
        val != 0
    }
    #[doc = "0x40000000"]
    #[inline(always)]
    pub const fn set_RLOCK30(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 30usize)) | (((val as u32) & 0x01) << 30usize);
    }
    #[must_use]
    #[inline(always)]
    pub const fn RLOCK31(&self) -> bool {
        let val = (self.0 >> 31usize) & 0x01;
        val != 0
    }
    #[inline(always)]
    pub const fn set_RLOCK31(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 31usize)) | (((val as u32) & 0x01) << 31usize);
    }
}
impl Default for RISAB_RIFLOCKR {
    #[inline(always)]
    fn default() -> RISAB_RIFLOCKR {
        RISAB_RIFLOCKR(0)
    }
}
impl core::fmt::Debug for RISAB_RIFLOCKR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("RISAB_RIFLOCKR")
            .field("RLOCK0", &self.RLOCK0())
            .field("RLOCK4", &self.RLOCK4())
            .field("RLOCK5", &self.RLOCK5())
            .field("RLOCK6", &self.RLOCK6())
            .field("RLOCK7", &self.RLOCK7())
            .field("RLOCK8", &self.RLOCK8())
            .field("RLOCK9", &self.RLOCK9())
            .field("RLOCK10", &self.RLOCK10())
            .field("RLOCK11", &self.RLOCK11())
            .field("RLOCK12", &self.RLOCK12())
            .field("RLOCK13", &self.RLOCK13())
            .field("RLOCK14", &self.RLOCK14())
            .field("RLOCK15", &self.RLOCK15())
            .field("RLOCK16", &self.RLOCK16())
            .field("RLOCK17", &self.RLOCK17())
            .field("RLOCK18", &self.RLOCK18())
            .field("RLOCK19", &self.RLOCK19())
            .field("RLOCK20", &self.RLOCK20())
            .field("RLOCK21", &self.RLOCK21())
            .field("RLOCK22", &self.RLOCK22())
            .field("RLOCK23", &self.RLOCK23())
            .field("RLOCK24", &self.RLOCK24())
            .field("RLOCK25", &self.RLOCK25())
            .field("RLOCK26", &self.RLOCK26())
            .field("RLOCK27", &self.RLOCK27())
            .field("RLOCK28", &self.RLOCK28())
            .field("RLOCK29", &self.RLOCK29())
            .field("RLOCK30", &self.RLOCK30())
            .field("RLOCK31", &self.RLOCK31())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for RISAB_RIFLOCKR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "RISAB_RIFLOCKR {{ RLOCK0: {=bool:?}, RLOCK4: {=bool:?}, RLOCK5: {=bool:?}, RLOCK6: {=bool:?}, RLOCK7: {=bool:?}, RLOCK8: {=bool:?}, RLOCK9: {=bool:?}, RLOCK10: {=bool:?}, RLOCK11: {=bool:?}, RLOCK12: {=bool:?}, RLOCK13: {=bool:?}, RLOCK14: {=bool:?}, RLOCK15: {=bool:?}, RLOCK16: {=bool:?}, RLOCK17: {=bool:?}, RLOCK18: {=bool:?}, RLOCK19: {=bool:?}, RLOCK20: {=bool:?}, RLOCK21: {=bool:?}, RLOCK22: {=bool:?}, RLOCK23: {=bool:?}, RLOCK24: {=bool:?}, RLOCK25: {=bool:?}, RLOCK26: {=bool:?}, RLOCK27: {=bool:?}, RLOCK28: {=bool:?}, RLOCK29: {=bool:?}, RLOCK30: {=bool:?}, RLOCK31: {=bool:?} }}",
            self.RLOCK0(),
            self.RLOCK4(),
            self.RLOCK5(),
            self.RLOCK6(),
            self.RLOCK7(),
            self.RLOCK8(),
            self.RLOCK9(),
            self.RLOCK10(),
            self.RLOCK11(),
            self.RLOCK12(),
            self.RLOCK13(),
            self.RLOCK14(),
            self.RLOCK15(),
            self.RLOCK16(),
            self.RLOCK17(),
            self.RLOCK18(),
            self.RLOCK19(),
            self.RLOCK20(),
            self.RLOCK21(),
            self.RLOCK22(),
            self.RLOCK23(),
            self.RLOCK24(),
            self.RLOCK25(),
            self.RLOCK26(),
            self.RLOCK27(),
            self.RLOCK28(),
            self.RLOCK29(),
            self.RLOCK30(),
            self.RLOCK31()
        )
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RISAB_SIDR(pub u32);
impl RISAB_SIDR {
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
impl Default for RISAB_SIDR {
    #[inline(always)]
    fn default() -> RISAB_SIDR {
        RISAB_SIDR(0)
    }
}
impl core::fmt::Debug for RISAB_SIDR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("RISAB_SIDR")
            .field("SID", &self.SID())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for RISAB_SIDR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(f, "RISAB_SIDR {{ SID: {=u32:?} }}", self.SID())
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RISAB_VERR(pub u32);
impl RISAB_VERR {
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
impl Default for RISAB_VERR {
    #[inline(always)]
    fn default() -> RISAB_VERR {
        RISAB_VERR(0)
    }
}
impl core::fmt::Debug for RISAB_VERR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("RISAB_VERR")
            .field("MINREV", &self.MINREV())
            .field("MAJREV", &self.MAJREV())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for RISAB_VERR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "RISAB_VERR {{ MINREV: {=u8:?}, MAJREV: {=u8:?} }}",
            self.MINREV(),
            self.MAJREV()
        )
    }
}
