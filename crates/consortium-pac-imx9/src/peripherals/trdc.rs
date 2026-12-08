#![allow(non_camel_case_types)]
#![allow(non_snake_case)]
#![allow(non_upper_case_globals)]
#![doc = "Peripheral access API (generated using chiptool v0.1.0 (bcf538a 2026-05-18))"]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct Mbc {
    ptr: *mut u8,
}
unsafe impl Send for Mbc {}
unsafe impl Sync for Mbc {}
impl Mbc {
    #[inline(always)]
    pub const unsafe fn from_ptr(ptr: *mut ()) -> Self {
        Self { ptr: ptr as _ }
    }
    #[inline(always)]
    pub const fn as_ptr(&self) -> *mut () {
        self.ptr as _
    }
    #[inline(always)]
    pub const fn GLBCFG(self, n: usize) -> crate::common::Reg<Glbcfg, crate::common::R> {
        assert!(n < 4usize);
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0usize + n * 4usize) as _) }
    }
    #[inline(always)]
    pub const fn GLBAC(self, n: usize) -> crate::common::Reg<Glbac, crate::common::RW> {
        assert!(n < 8usize);
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x20usize + n * 4usize) as _) }
    }
    #[inline(always)]
    pub const fn DOMAIN(self, n: usize) -> MbcDomain {
        assert!(n < 16usize);
        unsafe { MbcDomain::from_ptr(self.ptr.wrapping_add(0x40usize + n * 512usize) as _) }
    }
}
#[doc = "Domain block registers. The port's GLBCFG bounds the implemented words."]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct MbcDomain {
    ptr: *mut u8,
}
unsafe impl Send for MbcDomain {}
unsafe impl Sync for MbcDomain {}
impl MbcDomain {
    #[inline(always)]
    pub const unsafe fn from_ptr(ptr: *mut ()) -> Self {
        Self { ptr: ptr as _ }
    }
    #[inline(always)]
    pub const fn as_ptr(&self) -> *mut () {
        self.ptr as _
    }
    #[inline(always)]
    pub const fn MEM0_CFG(self, n: usize) -> crate::common::Reg<BlockConfig, crate::common::RW> {
        assert!(n < 16usize);
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0usize + n * 4usize) as _) }
    }
    #[inline(always)]
    pub const fn MEM0_NSE(self, n: usize) -> crate::common::Reg<u32, crate::common::RW> {
        assert!(n < 4usize);
        unsafe {
            crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0100usize + n * 4usize) as _)
        }
    }
    #[inline(always)]
    pub const fn MEM1_CFG(self, n: usize) -> crate::common::Reg<BlockConfig, crate::common::RW> {
        assert!(n < 5usize);
        unsafe {
            crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0140usize + n * 4usize) as _)
        }
    }
    #[inline(always)]
    pub const fn MEM1_NSE(self, n: usize) -> crate::common::Reg<u32, crate::common::RW> {
        assert!(n < 2usize);
        unsafe {
            crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0160usize + n * 4usize) as _)
        }
    }
    #[inline(always)]
    pub const fn MEM2_CFG(self, n: usize) -> crate::common::Reg<BlockConfig, crate::common::RW> {
        assert!(n < 5usize);
        unsafe {
            crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0168usize + n * 4usize) as _)
        }
    }
    #[inline(always)]
    pub const fn MEM2_NSE(self, n: usize) -> crate::common::Reg<u32, crate::common::RW> {
        assert!(n < 2usize);
        unsafe {
            crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0188usize + n * 4usize) as _)
        }
    }
    #[inline(always)]
    pub const fn MEM3_CFG(self, n: usize) -> crate::common::Reg<BlockConfig, crate::common::RW> {
        assert!(n < 6usize);
        unsafe {
            crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0190usize + n * 4usize) as _)
        }
    }
    #[inline(always)]
    pub const fn MEM3_NSE(self, n: usize) -> crate::common::Reg<u32, crate::common::RW> {
        assert!(n < 2usize);
        unsafe {
            crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x01b0usize + n * 4usize) as _)
        }
    }
}
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct Mrc2 {
    ptr: *mut u8,
}
unsafe impl Send for Mrc2 {}
unsafe impl Sync for Mrc2 {}
impl Mrc2 {
    #[inline(always)]
    pub const unsafe fn from_ptr(ptr: *mut ()) -> Self {
        Self { ptr: ptr as _ }
    }
    #[inline(always)]
    pub const fn as_ptr(&self) -> *mut () {
        self.ptr as _
    }
    #[inline(always)]
    pub const fn GLBCFG(self) -> crate::common::Reg<RegionCount, crate::common::R> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0usize) as _) }
    }
    #[inline(always)]
    pub const fn GLBAC(self, n: usize) -> crate::common::Reg<Glbac, crate::common::RW> {
        assert!(n < 8usize);
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x20usize + n * 4usize) as _) }
    }
    #[inline(always)]
    pub const fn DOMAIN(self, n: usize) -> MrcDomain2 {
        assert!(n < 16usize);
        unsafe { MrcDomain2::from_ptr(self.ptr.wrapping_add(0x40usize + n * 256usize) as _) }
    }
}
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct Mrc4 {
    ptr: *mut u8,
}
unsafe impl Send for Mrc4 {}
unsafe impl Sync for Mrc4 {}
impl Mrc4 {
    #[inline(always)]
    pub const unsafe fn from_ptr(ptr: *mut ()) -> Self {
        Self { ptr: ptr as _ }
    }
    #[inline(always)]
    pub const fn as_ptr(&self) -> *mut () {
        self.ptr as _
    }
    #[inline(always)]
    pub const fn GLBCFG(self) -> crate::common::Reg<RegionCount, crate::common::R> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0usize) as _) }
    }
    #[inline(always)]
    pub const fn GLBAC(self, n: usize) -> crate::common::Reg<Glbac, crate::common::RW> {
        assert!(n < 8usize);
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x20usize + n * 4usize) as _) }
    }
    #[inline(always)]
    pub const fn DOMAIN(self, n: usize) -> MrcDomain4 {
        assert!(n < 16usize);
        unsafe { MrcDomain4::from_ptr(self.ptr.wrapping_add(0x40usize + n * 256usize) as _) }
    }
}
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct MrcDomain2 {
    ptr: *mut u8,
}
unsafe impl Send for MrcDomain2 {}
unsafe impl Sync for MrcDomain2 {}
impl MrcDomain2 {
    #[inline(always)]
    pub const unsafe fn from_ptr(ptr: *mut ()) -> Self {
        Self { ptr: ptr as _ }
    }
    #[inline(always)]
    pub const fn as_ptr(&self) -> *mut () {
        self.ptr as _
    }
    #[inline(always)]
    pub const fn REGION(self, n: usize) -> Region {
        assert!(n < 8usize);
        unsafe { Region::from_ptr(self.ptr.wrapping_add(0x0usize + n * 8usize) as _) }
    }
    #[inline(always)]
    pub const fn NSE(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x80usize) as _) }
    }
}
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct MrcDomain4 {
    ptr: *mut u8,
}
unsafe impl Send for MrcDomain4 {}
unsafe impl Sync for MrcDomain4 {}
impl MrcDomain4 {
    #[inline(always)]
    pub const unsafe fn from_ptr(ptr: *mut ()) -> Self {
        Self { ptr: ptr as _ }
    }
    #[inline(always)]
    pub const fn as_ptr(&self) -> *mut () {
        self.ptr as _
    }
    #[inline(always)]
    pub const fn REGION(self, n: usize) -> Region {
        assert!(n < 16usize);
        unsafe { Region::from_ptr(self.ptr.wrapping_add(0x0usize + n * 8usize) as _) }
    }
    #[inline(always)]
    pub const fn NSE(self) -> crate::common::Reg<u32, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x80usize) as _) }
    }
}
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct Region {
    ptr: *mut u8,
}
unsafe impl Send for Region {}
unsafe impl Sync for Region {}
impl Region {
    #[inline(always)]
    pub const unsafe fn from_ptr(ptr: *mut ()) -> Self {
        Self { ptr: ptr as _ }
    }
    #[inline(always)]
    pub const fn as_ptr(&self) -> *mut () {
        self.ptr as _
    }
    #[inline(always)]
    pub const fn START(self) -> crate::common::Reg<RegionStart, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x0usize) as _) }
    }
    #[inline(always)]
    pub const fn END(self) -> crate::common::Reg<RegionEnd, crate::common::RW> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0x04usize) as _) }
    }
}
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct TrdcMbc2 {
    ptr: *mut u8,
}
unsafe impl Send for TrdcMbc2 {}
unsafe impl Sync for TrdcMbc2 {}
impl TrdcMbc2 {
    #[inline(always)]
    pub const unsafe fn from_ptr(ptr: *mut ()) -> Self {
        Self { ptr: ptr as _ }
    }
    #[inline(always)]
    pub const fn as_ptr(&self) -> *mut () {
        self.ptr as _
    }
    #[inline(always)]
    pub const fn HWCFG0(self) -> crate::common::Reg<Hwcfg, crate::common::R> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0xf0usize) as _) }
    }
    #[inline(always)]
    pub const fn MBC(self, n: usize) -> Mbc {
        assert!(n < 2usize);
        unsafe { Mbc::from_ptr(self.ptr.wrapping_add(0x0001_0000usize + n * 8192usize) as _) }
    }
    #[inline(always)]
    pub const fn MRC(self, n: usize) -> Mrc2 {
        assert!(n < 2usize);
        unsafe { Mrc2::from_ptr(self.ptr.wrapping_add(0x0001_4000usize + n * 4096usize) as _) }
    }
}
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct TrdcMbc4 {
    ptr: *mut u8,
}
unsafe impl Send for TrdcMbc4 {}
unsafe impl Sync for TrdcMbc4 {}
impl TrdcMbc4 {
    #[inline(always)]
    pub const unsafe fn from_ptr(ptr: *mut ()) -> Self {
        Self { ptr: ptr as _ }
    }
    #[inline(always)]
    pub const fn as_ptr(&self) -> *mut () {
        self.ptr as _
    }
    #[inline(always)]
    pub const fn HWCFG0(self) -> crate::common::Reg<Hwcfg, crate::common::R> {
        unsafe { crate::common::Reg::from_ptr(self.ptr.wrapping_add(0xf0usize) as _) }
    }
    #[inline(always)]
    pub const fn MBC(self, n: usize) -> Mbc {
        assert!(n < 4usize);
        unsafe { Mbc::from_ptr(self.ptr.wrapping_add(0x0001_0000usize + n * 8192usize) as _) }
    }
    #[inline(always)]
    pub const fn MRC(self, n: usize) -> Mrc4 {
        assert!(n < 1usize);
        unsafe { Mrc4::from_ptr(self.ptr.wrapping_add(0x0001_8000usize + n * 4036usize) as _) }
    }
}
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct BlockConfig(pub u32);
impl BlockConfig {
    #[must_use]
    #[inline(always)]
    pub const fn MBACSEL(&self, n: usize) -> u8 {
        assert!(n < 8usize);
        let offs = 0usize + n * 4usize;
        let val = (self.0 >> offs) & 0x07;
        val as u8
    }
    #[inline(always)]
    pub const fn set_MBACSEL(&mut self, n: usize, val: u8) {
        assert!(n < 8usize);
        let offs = 0usize + n * 4usize;
        self.0 = (self.0 & !(0x07 << offs)) | (((val as u32) & 0x07) << offs);
    }
    #[must_use]
    #[inline(always)]
    pub const fn NSE(&self, n: usize) -> bool {
        assert!(n < 8usize);
        let offs = 3usize + n * 4usize;
        let val = (self.0 >> offs) & 0x01;
        val != 0
    }
    #[inline(always)]
    pub const fn set_NSE(&mut self, n: usize, val: bool) {
        assert!(n < 8usize);
        let offs = 3usize + n * 4usize;
        self.0 = (self.0 & !(0x01 << offs)) | (((val as u32) & 0x01) << offs);
    }
}
impl Default for BlockConfig {
    #[inline(always)]
    fn default() -> BlockConfig {
        BlockConfig(0)
    }
}
impl core::fmt::Debug for BlockConfig {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("BlockConfig")
            .field("MBACSEL[0]", &self.MBACSEL(0usize))
            .field("MBACSEL[1]", &self.MBACSEL(1usize))
            .field("MBACSEL[2]", &self.MBACSEL(2usize))
            .field("MBACSEL[3]", &self.MBACSEL(3usize))
            .field("MBACSEL[4]", &self.MBACSEL(4usize))
            .field("MBACSEL[5]", &self.MBACSEL(5usize))
            .field("MBACSEL[6]", &self.MBACSEL(6usize))
            .field("MBACSEL[7]", &self.MBACSEL(7usize))
            .field("NSE[0]", &self.NSE(0usize))
            .field("NSE[1]", &self.NSE(1usize))
            .field("NSE[2]", &self.NSE(2usize))
            .field("NSE[3]", &self.NSE(3usize))
            .field("NSE[4]", &self.NSE(4usize))
            .field("NSE[5]", &self.NSE(5usize))
            .field("NSE[6]", &self.NSE(6usize))
            .field("NSE[7]", &self.NSE(7usize))
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for BlockConfig {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "BlockConfig {{ MBACSEL[0]: {=u8:?}, MBACSEL[1]: {=u8:?}, MBACSEL[2]: {=u8:?}, MBACSEL[3]: {=u8:?}, MBACSEL[4]: {=u8:?}, MBACSEL[5]: {=u8:?}, MBACSEL[6]: {=u8:?}, MBACSEL[7]: {=u8:?}, NSE[0]: {=bool:?}, NSE[1]: {=bool:?}, NSE[2]: {=bool:?}, NSE[3]: {=bool:?}, NSE[4]: {=bool:?}, NSE[5]: {=bool:?}, NSE[6]: {=bool:?}, NSE[7]: {=bool:?} }}",
            self.MBACSEL(0usize),
            self.MBACSEL(1usize),
            self.MBACSEL(2usize),
            self.MBACSEL(3usize),
            self.MBACSEL(4usize),
            self.MBACSEL(5usize),
            self.MBACSEL(6usize),
            self.MBACSEL(7usize),
            self.NSE(0usize),
            self.NSE(1usize),
            self.NSE(2usize),
            self.NSE(3usize),
            self.NSE(4usize),
            self.NSE(5usize),
            self.NSE(6usize),
            self.NSE(7usize)
        )
    }
}
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct Glbac(pub u32);
impl Glbac {
    #[must_use]
    #[inline(always)]
    pub const fn NUX(&self) -> bool {
        let val = (self.0 >> 0usize) & 0x01;
        val != 0
    }
    #[inline(always)]
    pub const fn set_NUX(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 0usize)) | (((val as u32) & 0x01) << 0usize);
    }
    #[must_use]
    #[inline(always)]
    pub const fn NUW(&self) -> bool {
        let val = (self.0 >> 1usize) & 0x01;
        val != 0
    }
    #[inline(always)]
    pub const fn set_NUW(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 1usize)) | (((val as u32) & 0x01) << 1usize);
    }
    #[must_use]
    #[inline(always)]
    pub const fn NUR(&self) -> bool {
        let val = (self.0 >> 2usize) & 0x01;
        val != 0
    }
    #[inline(always)]
    pub const fn set_NUR(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 2usize)) | (((val as u32) & 0x01) << 2usize);
    }
    #[must_use]
    #[inline(always)]
    pub const fn NPX(&self) -> bool {
        let val = (self.0 >> 4usize) & 0x01;
        val != 0
    }
    #[inline(always)]
    pub const fn set_NPX(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 4usize)) | (((val as u32) & 0x01) << 4usize);
    }
    #[must_use]
    #[inline(always)]
    pub const fn NPW(&self) -> bool {
        let val = (self.0 >> 5usize) & 0x01;
        val != 0
    }
    #[inline(always)]
    pub const fn set_NPW(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 5usize)) | (((val as u32) & 0x01) << 5usize);
    }
    #[must_use]
    #[inline(always)]
    pub const fn NPR(&self) -> bool {
        let val = (self.0 >> 6usize) & 0x01;
        val != 0
    }
    #[inline(always)]
    pub const fn set_NPR(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 6usize)) | (((val as u32) & 0x01) << 6usize);
    }
    #[must_use]
    #[inline(always)]
    pub const fn SUX(&self) -> bool {
        let val = (self.0 >> 8usize) & 0x01;
        val != 0
    }
    #[inline(always)]
    pub const fn set_SUX(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 8usize)) | (((val as u32) & 0x01) << 8usize);
    }
    #[must_use]
    #[inline(always)]
    pub const fn SUW(&self) -> bool {
        let val = (self.0 >> 9usize) & 0x01;
        val != 0
    }
    #[inline(always)]
    pub const fn set_SUW(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 9usize)) | (((val as u32) & 0x01) << 9usize);
    }
    #[must_use]
    #[inline(always)]
    pub const fn SUR(&self) -> bool {
        let val = (self.0 >> 10usize) & 0x01;
        val != 0
    }
    #[inline(always)]
    pub const fn set_SUR(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 10usize)) | (((val as u32) & 0x01) << 10usize);
    }
    #[must_use]
    #[inline(always)]
    pub const fn SPX(&self) -> bool {
        let val = (self.0 >> 12usize) & 0x01;
        val != 0
    }
    #[inline(always)]
    pub const fn set_SPX(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 12usize)) | (((val as u32) & 0x01) << 12usize);
    }
    #[must_use]
    #[inline(always)]
    pub const fn SPW(&self) -> bool {
        let val = (self.0 >> 13usize) & 0x01;
        val != 0
    }
    #[inline(always)]
    pub const fn set_SPW(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 13usize)) | (((val as u32) & 0x01) << 13usize);
    }
    #[must_use]
    #[inline(always)]
    pub const fn SPR(&self) -> bool {
        let val = (self.0 >> 14usize) & 0x01;
        val != 0
    }
    #[inline(always)]
    pub const fn set_SPR(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 14usize)) | (((val as u32) & 0x01) << 14usize);
    }
}
impl Default for Glbac {
    #[inline(always)]
    fn default() -> Glbac {
        Glbac(0)
    }
}
impl core::fmt::Debug for Glbac {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("Glbac")
            .field("NUX", &self.NUX())
            .field("NUW", &self.NUW())
            .field("NUR", &self.NUR())
            .field("NPX", &self.NPX())
            .field("NPW", &self.NPW())
            .field("NPR", &self.NPR())
            .field("SUX", &self.SUX())
            .field("SUW", &self.SUW())
            .field("SUR", &self.SUR())
            .field("SPX", &self.SPX())
            .field("SPW", &self.SPW())
            .field("SPR", &self.SPR())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for Glbac {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "Glbac {{ NUX: {=bool:?}, NUW: {=bool:?}, NUR: {=bool:?}, NPX: {=bool:?}, NPW: {=bool:?}, NPR: {=bool:?}, SUX: {=bool:?}, SUW: {=bool:?}, SUR: {=bool:?}, SPX: {=bool:?}, SPW: {=bool:?}, SPR: {=bool:?} }}",
            self.NUX(),
            self.NUW(),
            self.NUR(),
            self.NPX(),
            self.NPW(),
            self.NPR(),
            self.SUX(),
            self.SUW(),
            self.SUR(),
            self.SPX(),
            self.SPW(),
            self.SPR()
        )
    }
}
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct Glbcfg(pub u32);
impl Glbcfg {
    #[must_use]
    #[inline(always)]
    pub const fn NBLKS(&self) -> u16 {
        let val = (self.0 >> 0usize) & 0x03ff;
        val as u16
    }
    #[inline(always)]
    pub const fn set_NBLKS(&mut self, val: u16) {
        self.0 = (self.0 & !(0x03ff << 0usize)) | (((val as u32) & 0x03ff) << 0usize);
    }
    #[must_use]
    #[inline(always)]
    pub const fn SIZE_LOG2(&self) -> u8 {
        let val = (self.0 >> 16usize) & 0x1f;
        val as u8
    }
    #[inline(always)]
    pub const fn set_SIZE_LOG2(&mut self, val: u8) {
        self.0 = (self.0 & !(0x1f << 16usize)) | (((val as u32) & 0x1f) << 16usize);
    }
}
impl Default for Glbcfg {
    #[inline(always)]
    fn default() -> Glbcfg {
        Glbcfg(0)
    }
}
impl core::fmt::Debug for Glbcfg {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("Glbcfg")
            .field("NBLKS", &self.NBLKS())
            .field("SIZE_LOG2", &self.SIZE_LOG2())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for Glbcfg {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "Glbcfg {{ NBLKS: {=u16:?}, SIZE_LOG2: {=u8:?} }}",
            self.NBLKS(),
            self.SIZE_LOG2()
        )
    }
}
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct Hwcfg(pub u32);
impl Hwcfg {
    #[must_use]
    #[inline(always)]
    pub const fn NDID(&self) -> u8 {
        let val = (self.0 >> 0usize) & 0x1f;
        val as u8
    }
    #[inline(always)]
    pub const fn set_NDID(&mut self, val: u8) {
        self.0 = (self.0 & !(0x1f << 0usize)) | (((val as u32) & 0x1f) << 0usize);
    }
    #[must_use]
    #[inline(always)]
    pub const fn NMBC(&self) -> u8 {
        let val = (self.0 >> 16usize) & 0x0f;
        val as u8
    }
    #[inline(always)]
    pub const fn set_NMBC(&mut self, val: u8) {
        self.0 = (self.0 & !(0x0f << 16usize)) | (((val as u32) & 0x0f) << 16usize);
    }
    #[must_use]
    #[inline(always)]
    pub const fn NMRC(&self) -> u8 {
        let val = (self.0 >> 24usize) & 0x1f;
        val as u8
    }
    #[inline(always)]
    pub const fn set_NMRC(&mut self, val: u8) {
        self.0 = (self.0 & !(0x1f << 24usize)) | (((val as u32) & 0x1f) << 24usize);
    }
}
impl Default for Hwcfg {
    #[inline(always)]
    fn default() -> Hwcfg {
        Hwcfg(0)
    }
}
impl core::fmt::Debug for Hwcfg {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("Hwcfg")
            .field("NDID", &self.NDID())
            .field("NMBC", &self.NMBC())
            .field("NMRC", &self.NMRC())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for Hwcfg {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "Hwcfg {{ NDID: {=u8:?}, NMBC: {=u8:?}, NMRC: {=u8:?} }}",
            self.NDID(),
            self.NMBC(),
            self.NMRC()
        )
    }
}
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RegionCount(pub u32);
impl RegionCount {
    #[must_use]
    #[inline(always)]
    pub const fn NRGNS(&self) -> u8 {
        let val = (self.0 >> 0usize) & 0x1f;
        val as u8
    }
    #[inline(always)]
    pub const fn set_NRGNS(&mut self, val: u8) {
        self.0 = (self.0 & !(0x1f << 0usize)) | (((val as u32) & 0x1f) << 0usize);
    }
}
impl Default for RegionCount {
    #[inline(always)]
    fn default() -> RegionCount {
        RegionCount(0)
    }
}
impl core::fmt::Debug for RegionCount {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("RegionCount")
            .field("NRGNS", &self.NRGNS())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for RegionCount {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(f, "RegionCount {{ NRGNS: {=u8:?} }}", self.NRGNS())
    }
}
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RegionEnd(pub u32);
impl RegionEnd {
    #[must_use]
    #[inline(always)]
    pub const fn VLD(&self) -> bool {
        let val = (self.0 >> 0usize) & 0x01;
        val != 0
    }
    #[inline(always)]
    pub const fn set_VLD(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 0usize)) | (((val as u32) & 0x01) << 0usize);
    }
    #[must_use]
    #[inline(always)]
    pub const fn NSE(&self) -> bool {
        let val = (self.0 >> 4usize) & 0x01;
        val != 0
    }
    #[inline(always)]
    pub const fn set_NSE(&mut self, val: bool) {
        self.0 = (self.0 & !(0x01 << 4usize)) | (((val as u32) & 0x01) << 4usize);
    }
    #[must_use]
    #[inline(always)]
    pub const fn END_ADDR(&self) -> u32 {
        let val = (self.0 >> 14usize) & 0x0003_ffff;
        val as u32
    }
    #[inline(always)]
    pub const fn set_END_ADDR(&mut self, val: u32) {
        self.0 = (self.0 & !(0x0003_ffff << 14usize)) | (((val as u32) & 0x0003_ffff) << 14usize);
    }
}
impl Default for RegionEnd {
    #[inline(always)]
    fn default() -> RegionEnd {
        RegionEnd(0)
    }
}
impl core::fmt::Debug for RegionEnd {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("RegionEnd")
            .field("VLD", &self.VLD())
            .field("NSE", &self.NSE())
            .field("END_ADDR", &self.END_ADDR())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for RegionEnd {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "RegionEnd {{ VLD: {=bool:?}, NSE: {=bool:?}, END_ADDR: {=u32:?} }}",
            self.VLD(),
            self.NSE(),
            self.END_ADDR()
        )
    }
}
#[repr(transparent)]
#[derive(Copy, Clone, Eq, PartialEq)]
pub struct RegionStart(pub u32);
impl RegionStart {
    #[must_use]
    #[inline(always)]
    pub const fn MRACSEL(&self) -> u8 {
        let val = (self.0 >> 0usize) & 0x07;
        val as u8
    }
    #[inline(always)]
    pub const fn set_MRACSEL(&mut self, val: u8) {
        self.0 = (self.0 & !(0x07 << 0usize)) | (((val as u32) & 0x07) << 0usize);
    }
    #[must_use]
    #[inline(always)]
    pub const fn STRT_ADDR(&self) -> u32 {
        let val = (self.0 >> 14usize) & 0x0003_ffff;
        val as u32
    }
    #[inline(always)]
    pub const fn set_STRT_ADDR(&mut self, val: u32) {
        self.0 = (self.0 & !(0x0003_ffff << 14usize)) | (((val as u32) & 0x0003_ffff) << 14usize);
    }
}
impl Default for RegionStart {
    #[inline(always)]
    fn default() -> RegionStart {
        RegionStart(0)
    }
}
impl core::fmt::Debug for RegionStart {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("RegionStart")
            .field("MRACSEL", &self.MRACSEL())
            .field("STRT_ADDR", &self.STRT_ADDR())
            .finish()
    }
}
#[cfg(feature = "defmt")]
impl defmt::Format for RegionStart {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "RegionStart {{ MRACSEL: {=u8:?}, STRT_ADDR: {=u32:?} }}",
            self.MRACSEL(),
            self.STRT_ADDR()
        )
    }
}
