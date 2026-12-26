//! The registers of the custom chips.

const BASE: usize = 0xdff000;

pub const DMACONR: usize = 0x002;
pub const VPOSR: usize = 0x004;
pub const JOY0DAT: usize = 0x00a;
pub const POTGOR: usize = 0x016;
pub const BLTCON0: usize = 0x040;
pub const BLTCON1: usize = 0x042;
pub const BLTAFWM: usize = 0x044;
pub const BLTCPT: usize = 0x048;
pub const BLTBPT: usize = 0x04c;
pub const BLTAPT: usize = 0x050;
pub const BLTDPT: usize = 0x054;
pub const BLTSIZE: usize = 0x058;
pub const BLTCMOD: usize = 0x060;
pub const BLTBMOD: usize = 0x062;
pub const BLTAMOD: usize = 0x064;
pub const BLTDMOD: usize = 0x066;
pub const BLTADAT: usize = 0x074;
pub const COP1LC: usize = 0x080;
pub const COPJMP1: usize = 0x088;
pub const DIWSTRT: usize = 0x08e;
pub const DIWSTOP: usize = 0x090;
pub const DDFSTRT: usize = 0x092;
pub const DDFSTOP: usize = 0x094;
pub const DMACON: usize = 0x096;
pub const BPL1PT: usize = 0x0e0;
pub const BPLCON0: usize = 0x100;
pub const BPLCON1: usize = 0x102;
pub const BPLCON2: usize = 0x104;
pub const BPLCON3: usize = 0x106;
pub const BPL1MOD: usize = 0x108;
pub const BPL2MOD: usize = 0x10a;
pub const BPLCON4: usize = 0x10c;
pub const BPL1DAT: usize = 0x110;
pub const SPR0PT: usize = 0x120;
pub const COLOR00: usize = 0x180;
pub const BEAMCON0: usize = 0x1dc;
pub const FMODE: usize = 0x1fc;

#[inline(always)]
pub fn set(register: usize, value: u16) {
    unsafe { ((BASE + register) as *mut u16).write_volatile(value) }
}
#[inline(always)]
pub fn set_long(register: usize, value: u32) {
    unsafe { ((BASE + register) as *mut u32).write_volatile(value) }
}
#[inline(always)]
pub fn get(register: usize) -> u16 {
    unsafe { ((BASE + register) as *const u16).read_volatile() }
}
/// An address for a chip.
#[inline(always)]
pub fn address<T>(p: *const T) -> u32 {
    p as usize as u32
}
