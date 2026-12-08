#![allow(non_camel_case_types)]
#![allow(non_snake_case)]
#![allow(non_upper_case_globals)]
#![doc = "Peripheral access API (generated using chiptool v0.1.0 (bcf538a 2026-05-18))"]
#[doc = ""]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RIFSC_ID {
    ptr: *mut u8,
}
unsafe impl Send for RIFSC_ID {}
unsafe impl Sync for RIFSC_ID {}
impl RIFSC_ID {
    #[inline(always)]
    pub const unsafe fn from_ptr(ptr: *mut ()) -> Self {
        Self { ptr: ptr as _ }
    }
    #[inline(always)]
    pub const fn as_ptr(&self) -> *mut () {
        self.ptr as _
    }
    #[doc = "RIFSC peripheral protection status register 0"]
    #[inline(always)]
    pub const fn PPSR0(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0fb0usize) as _) }
    }
    #[doc = "RIFSC peripheral protection status register 1"]
    #[inline(always)]
    pub const fn PPSR1(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0fb4usize) as _) }
    }
    #[doc = "RIFSC peripheral protection status register 2"]
    #[inline(always)]
    pub const fn PPSR2(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0fb8usize) as _) }
    }
    #[doc = "RIFSC peripheral protection status register 3"]
    #[inline(always)]
    pub const fn PPSR3(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0fbcusize) as _) }
    }
    #[doc = "RIFSC HW configuration register 3"]
    #[inline(always)]
    pub const fn HWCFGR3(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0fe8usize) as _) }
    }
    #[doc = "RIFSC HW configuration register 2"]
    #[inline(always)]
    pub const fn HWCFGR2(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0fecusize) as _) }
    }
    #[doc = "RIFSC HW configuration register 1"]
    #[inline(always)]
    pub const fn HWCFGR1(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0ff0usize) as _) }
    }
    #[doc = "RIFSC Version register"]
    #[inline(always)]
    pub const fn VERR(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0ff4usize) as _) }
    }
    #[doc = "RIFSC Identification register"]
    #[inline(always)]
    pub const fn IPIDR(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0ff8usize) as _) }
    }
    #[doc = "RIFSC Size ID register"]
    #[inline(always)]
    pub const fn SIDR(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0ffcusize) as _) }
    }
}
#[doc = ""]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RIMC {
    ptr: *mut u8,
}
unsafe impl Send for RIMC {}
unsafe impl Sync for RIMC {}
impl RIMC {
    #[inline(always)]
    pub const unsafe fn from_ptr(ptr: *mut ()) -> Self {
        Self { ptr: ptr as _ }
    }
    #[inline(always)]
    pub const fn as_ptr(&self) -> *mut () {
        self.ptr as _
    }
    #[doc = "RIMC Configuration register"]
    #[inline(always)]
    pub const fn CR(self) -> crate::common::Reg<RIMC_CR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0c00usize) as _) }
    }
    #[doc = "RIMC Status register"]
    #[inline(always)]
    pub const fn SR(self) -> crate::common::Reg<RIMC_SR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0c04usize) as _) }
    }
    #[doc = "RIMC Attribute register x, 0xC10-0xC4C"]
    #[inline(always)]
    pub const fn ATTR(self, n: usize) -> crate::common::Reg<RIMC_ATTR, crate::common::RW> {
        assert!(n < 16usize);
        unsafe {
            crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0c10usize + n * 4usize) as _)
        }
    }
}
#[doc = ""]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RISC {
    ptr: *mut u8,
}
unsafe impl Send for RISC {}
unsafe impl Sync for RISC {}
impl RISC {
    #[inline(always)]
    pub const unsafe fn from_ptr(ptr: *mut ()) -> Self {
        Self { ptr: ptr as _ }
    }
    #[inline(always)]
    pub const fn as_ptr(&self) -> *mut () {
        self.ptr as _
    }
    #[doc = "RISC Control register"]
    #[inline(always)]
    pub const fn CR(self) -> crate::common::Reg<RISC_CR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0usize) as _) }
    }
    #[inline(always)]
    pub const fn ID(self) -> RIFSC_ID {
        unsafe { RIFSC_ID::from_ptr(self.ptr.wrapping_add(0x0usize) as _) }
    }
    #[inline(always)]
    pub const fn RIMC(self) -> RIMC {
        unsafe { RIMC::from_ptr(self.ptr.wrapping_add(0x0usize) as _) }
    }
    #[doc = "RISC Security configuration register x, 0x010-0x024"]
    #[inline(always)]
    pub const fn SECCFGR(self, n: usize) -> crate::common::Reg<u32, crate::common::RW> {
        assert!(n < 6usize);
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x10usize + n * 4usize) as _) }
    }
    #[doc = "RISC Privileged configuration register x, 0x030-0x044"]
    #[inline(always)]
    pub const fn PRIVCFGR(self, n: usize) -> crate::common::Reg<u32, crate::common::RW> {
        assert!(n < 6usize);
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x30usize + n * 4usize) as _) }
    }
    #[doc = "RISC Resource configuration lock register x, 0x050-0x064"]
    #[inline(always)]
    pub const fn RCFGLOCKR(self, n: usize) -> crate::common::Reg<u32, crate::common::RW> {
        assert!(n < 6usize);
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x50usize + n * 4usize) as _) }
    }
    #[inline(always)]
    pub const fn PER(self, n: usize) -> RISC_Comp {
        assert!(n < 128usize);
        unsafe { RISC_Comp::from_ptr(self.ptr.wrapping_add(0x0100usize + n * 8usize) as _) }
    }
    #[doc = "RISAL Region 1 subregion A configuration register"]
    #[inline(always)]
    pub const fn REG1ACFGR(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0900usize) as _) }
    }
    #[doc = "RISAL Region 1 subregion B configuration register"]
    #[inline(always)]
    pub const fn REG1BCFGR(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0908usize) as _) }
    }
    #[doc = "RISAL Region 2 subregion A configuration register"]
    #[inline(always)]
    pub const fn REG2ACFGR(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0910usize) as _) }
    }
    #[doc = "RISAL Region 2 subregion B configuration register"]
    #[inline(always)]
    pub const fn REG2BCFGR(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0918usize) as _) }
    }
    #[doc = "RISAL Region 3 subregion A configuration register"]
    #[inline(always)]
    pub const fn REG3ACFGR(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0920usize) as _) }
    }
    #[doc = "RISAL Region 3 subregion A address register"]
    #[inline(always)]
    pub const fn REG3AADDR(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0924usize) as _) }
    }
    #[doc = "RISAL Region 3 subregion B configuration register"]
    #[inline(always)]
    pub const fn REG3BCFGR(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0928usize) as _) }
    }
    #[doc = "RISAL Region 3 subregion B address register"]
    #[inline(always)]
    pub const fn REG3BADDR(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x092cusize) as _) }
    }
}
#[doc = ""]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RISC_Comp {
    ptr: *mut u8,
}
unsafe impl Send for RISC_Comp {}
unsafe impl Sync for RISC_Comp {}
impl RISC_Comp {
    #[inline(always)]
    pub const unsafe fn from_ptr(ptr: *mut ()) -> Self {
        Self { ptr: ptr as _ }
    }
    #[inline(always)]
    pub const fn as_ptr(&self) -> *mut () {
        self.ptr as _
    }
    #[doc = "RISC CID configuration register for peripheral x"]
    #[inline(always)]
    pub const fn CIDCFGR(self) -> crate::common::Reg<RISC_PERCIDCFGR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0usize) as _) }
    }
    #[doc = "RISC Semaphore control register for peripheral x"]
    #[inline(always)]
    pub const fn SEMCR(self) -> crate::common::Reg<RISC_PERSEMCR, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x04usize) as _) }
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RIMC_ATTR(pub u32);
impl RIMC_ATTR {
    #[doc = "0x00000004"]
    #[must_use]
    #[inline(always)]
    pub const fn CIDSEL(&self) -> bool {
        let val = (self.0 >> 2usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000004"]
    #[inline(always)]
    pub const fn set_CIDSEL(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 2usize)) | (((val as u32) & 0x01) << 2usize);
    }
    #[doc = "0x00000000"]
    #[must_use]
    #[inline(always)]
    pub const fn MCID(&self) -> u8 {
        let val = (self.0 >> 4usize) & 0x07;
        val as u8
    }
    #[doc = "0x00000000"]
    #[inline(always)]
    pub const fn set_MCID(&mut self, val: u8) {
        self.0 = (self.0 & !(0x07 << 4usize)) | (((val as u32) & 0x07) << 4usize);
    }
    #[doc = "0x00000100"]
    #[must_use]
    #[inline(always)]
    pub const fn MSEC(&self) -> bool {
        let val = (self.0 >> 8usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000100"]
    #[inline(always)]
    pub const fn set_MSEC(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 8usize)) | (((val as u32) & 0x01) << 8usize);
    }
    #[must_use]
    #[inline(always)]
    pub const fn MPRIV(&self) -> bool {
        let val = (self.0 >> 9usize) & 0x01;
        val != 0
    }
    #[inline(always)]
    pub const fn set_MPRIV(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 9usize)) | (((val as u32) & 0x01) << 9usize);
    }
}
impl Default for RIMC_ATTR {
    #[inline(always)]
    fn default() -> RIMC_ATTR {
        RIMC_ATTR(0)
    }
}
impl core::fmt::Debug for RIMC_ATTR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("RIMC_ATTR")
            .field("CIDSEL", &self.CIDSEL())
            .field("MCID", &self.MCID())
            .field("MSEC", &self.MSEC())
            .field("MPRIV", &self.MPRIV())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for RIMC_ATTR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "RIMC_ATTR {{ CIDSEL: {=bool:?}, MCID: {=u8:?}, MSEC: {=bool:?}, MPRIV: {=bool:?} }}",
            self.CIDSEL(),
            self.MCID(),
            self.MSEC(),
            self.MPRIV()
        )
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RIMC_CR(pub u32);
impl RIMC_CR {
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
    #[doc = "0x00000002"]
    #[must_use]
    #[inline(always)]
    pub const fn WUCDONE(&self) -> bool {
        let val = (self.0 >> 1usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000002"]
    #[inline(always)]
    pub const fn set_WUCDONE(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 1usize)) | (((val as u32) & 0x01) << 1usize);
    }
    #[doc = "0x00000000"]
    #[must_use]
    #[inline(always)]
    pub const fn TDCID(&self) -> u8 {
        let val = (self.0 >> 4usize) & 0x07;
        val as u8
    }
    #[doc = "0x00000000"]
    #[inline(always)]
    pub const fn set_TDCID(&mut self, val: u8) {
        self.0 = (self.0 & !(0x07 << 4usize)) | (((val as u32) & 0x07) << 4usize);
    }
    #[doc = "0x00000000"]
    #[must_use]
    #[inline(always)]
    pub const fn DAPCID(&self) -> u8 {
        let val = (self.0 >> 8usize) & 0x07;
        val as u8
    }
    #[doc = "0x00000000"]
    #[inline(always)]
    pub const fn set_DAPCID(&mut self, val: u8) {
        self.0 = (self.0 & !(0x07 << 8usize)) | (((val as u32) & 0x07) << 8usize);
    }
    #[must_use]
    #[inline(always)]
    pub const fn DDEN(&self) -> bool {
        let val = (self.0 >> 15usize) & 0x01;
        val != 0
    }
    #[inline(always)]
    pub const fn set_DDEN(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 15usize)) | (((val as u32) & 0x01) << 15usize);
    }
}
impl Default for RIMC_CR {
    #[inline(always)]
    fn default() -> RIMC_CR {
        RIMC_CR(0)
    }
}
impl core::fmt::Debug for RIMC_CR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("RIMC_CR")
            .field("GLOCK", &self.GLOCK())
            .field("WUCDONE", &self.WUCDONE())
            .field("TDCID", &self.TDCID())
            .field("DAPCID", &self.DAPCID())
            .field("DDEN", &self.DDEN())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for RIMC_CR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "RIMC_CR {{ GLOCK: {=bool:?}, WUCDONE: {=bool:?}, TDCID: {=u8:?}, DAPCID: {=u8:?}, DDEN: {=bool:?} }}",
            self.GLOCK(),
            self.WUCDONE(),
            self.TDCID(),
            self.DAPCID(),
            self.DDEN()
        )
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RIMC_SR(pub u32);
impl RIMC_SR {
    #[doc = "0x00000001"]
    #[must_use]
    #[inline(always)]
    pub const fn GDPEN(&self) -> bool {
        let val = (self.0 >> 0usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000001"]
    #[inline(always)]
    pub const fn set_GDPEN(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 0usize)) | (((val as u32) & 0x01) << 0usize);
    }
    #[must_use]
    #[inline(always)]
    pub const fn WUCEN(&self) -> bool {
        let val = (self.0 >> 1usize) & 0x01;
        val != 0
    }
    #[inline(always)]
    pub const fn set_WUCEN(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 1usize)) | (((val as u32) & 0x01) << 1usize);
    }
}
impl Default for RIMC_SR {
    #[inline(always)]
    fn default() -> RIMC_SR {
        RIMC_SR(0)
    }
}
impl core::fmt::Debug for RIMC_SR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("RIMC_SR")
            .field("GDPEN", &self.GDPEN())
            .field("WUCEN", &self.WUCEN())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for RIMC_SR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "RIMC_SR {{ GDPEN: {=bool:?}, WUCEN: {=bool:?} }}",
            self.GDPEN(),
            self.WUCEN()
        )
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RISC_CR(pub u32);
impl RISC_CR {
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
impl Default for RISC_CR {
    #[inline(always)]
    fn default() -> RISC_CR {
        RISC_CR(0)
    }
}
impl core::fmt::Debug for RISC_CR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("RISC_CR")
            .field("GLOCK", &self.GLOCK())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for RISC_CR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(f, "RISC_CR {{ GLOCK: {=bool:?} }}", self.GLOCK())
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RISC_PERCIDCFGR(pub u32);
impl RISC_PERCIDCFGR {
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
    #[doc = "0x00000002"]
    #[must_use]
    #[inline(always)]
    pub const fn SEMEN(&self) -> bool {
        let val = (self.0 >> 1usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000002"]
    #[inline(always)]
    pub const fn set_SEMEN(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 1usize)) | (((val as u32) & 0x01) << 1usize);
    }
    #[doc = "0x00000000"]
    #[must_use]
    #[inline(always)]
    pub const fn SCID(&self) -> u8 {
        let val = (self.0 >> 4usize) & 0x07;
        val as u8
    }
    #[doc = "0x00000000"]
    #[inline(always)]
    pub const fn set_SCID(&mut self, val: u8) {
        self.0 = (self.0 & !(0x07 << 4usize)) | (((val as u32) & 0x07) << 4usize);
    }
    #[doc = "0x00010000"]
    #[must_use]
    #[inline(always)]
    pub const fn SEMWL(&self) -> u8 {
        let val = (self.0 >> 16usize) & 0xff;
        val as u8
    }
    #[doc = "0x00010000"]
    #[inline(always)]
    pub const fn set_SEMWL(&mut self, val: u8) {
        self.0 = (self.0 & !(0xff << 16usize)) | (((val as u32) & 0xff) << 16usize);
    }
}
impl Default for RISC_PERCIDCFGR {
    #[inline(always)]
    fn default() -> RISC_PERCIDCFGR {
        RISC_PERCIDCFGR(0)
    }
}
impl core::fmt::Debug for RISC_PERCIDCFGR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("RISC_PERCIDCFGR")
            .field("CFEN", &self.CFEN())
            .field("SEMEN", &self.SEMEN())
            .field("SCID", &self.SCID())
            .field("SEMWL", &self.SEMWL())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for RISC_PERCIDCFGR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "RISC_PERCIDCFGR {{ CFEN: {=bool:?}, SEMEN: {=bool:?}, SCID: {=u8:?}, SEMWL: {=u8:?} }}",
            self.CFEN(),
            self.SEMEN(),
            self.SCID(),
            self.SEMWL()
        )
    }
}
#[doc = ""]
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RISC_PERSEMCR(pub u32);
impl RISC_PERSEMCR {
    #[doc = "0x00000001"]
    #[must_use]
    #[inline(always)]
    pub const fn SEMMUTEX(&self) -> bool {
        let val = (self.0 >> 0usize) & 0x01;
        val != 0
    }
    #[doc = "0x00000001"]
    #[inline(always)]
    pub const fn set_SEMMUTEX(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 0usize)) | (((val as u32) & 0x01) << 0usize);
    }
    #[doc = "0x00000000"]
    #[must_use]
    #[inline(always)]
    pub const fn SEMCID(&self) -> u8 {
        let val = (self.0 >> 4usize) & 0x07;
        val as u8
    }
    #[doc = "0x00000000"]
    #[inline(always)]
    pub const fn set_SEMCID(&mut self, val: u8) {
        self.0 = (self.0 & !(0x07 << 4usize)) | (((val as u32) & 0x07) << 4usize);
    }
}
impl Default for RISC_PERSEMCR {
    #[inline(always)]
    fn default() -> RISC_PERSEMCR {
        RISC_PERSEMCR(0)
    }
}
impl core::fmt::Debug for RISC_PERSEMCR {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("RISC_PERSEMCR")
            .field("SEMMUTEX", &self.SEMMUTEX())
            .field("SEMCID", &self.SEMCID())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for RISC_PERSEMCR {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "RISC_PERSEMCR {{ SEMMUTEX: {=bool:?}, SEMCID: {=u8:?} }}",
            self.SEMMUTEX(),
            self.SEMCID()
        )
    }
}
