//! Reader for 32-bit big-endian m68k ELF object files.
use std::rc::Rc;

pub const R_32: u8 = 1;
pub const R_16: u8 = 2;
pub const R_8: u8 = 3;
pub const R_PC32: u8 = 4;
pub const R_PC16: u8 = 5;
pub const R_PC8: u8 = 6;

pub struct Reloc {
    pub at: u32,
    pub kind: u8,
    pub sym: usize,
    pub add: i32,
}

pub struct Section {
    pub name: String,
    pub code: bool,
    pub bss: bool,
    pub alloc: bool,
    pub retain: bool,
    pub align: u32,
    pub size: u32,
    pub data: Vec<u8>,
    pub relocs: Vec<Reloc>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Place {
    Undefined,
    Absolute,
    Common,
    Section(usize),
}

pub struct Symbol {
    pub name: Rc<str>,
    pub global: bool,
    pub weak: bool,
    pub is_section: bool,
    pub place: Place,
    pub value: u32,
    pub size: u32,
}

pub struct Object {
    pub name: String,
    pub sections: Vec<Section>,
    pub symbols: Vec<Symbol>,
}

struct R<'a>(&'a [u8]);
impl R<'_> {
    fn u16(&self, a: usize) -> Result<u32, String> {
        self.0.get(a..a + 2).map(|b| u16::from_be_bytes(b.try_into().unwrap()) as u32).ok_or("object is cut off".into())
    }
    fn u32(&self, a: usize) -> Result<u32, String> {
        self.0.get(a..a + 4).map(|b| u32::from_be_bytes(b.try_into().unwrap())).ok_or("object is cut off".into())
    }
    fn str(&self, a: usize) -> String {
        let s = self.0.get(a..).unwrap_or(&[]);
        let end = s.iter().position(|c| *c == 0).unwrap_or(s.len());
        String::from_utf8_lossy(&s[..end]).into_owned()
    }
}

pub fn is_elf(d: &[u8]) -> bool {
    d.starts_with(b"\x7fELF")
}

pub fn read(name: &str, d: &[u8]) -> Result<Object, String> {
    let r = R(d);
    if !is_elf(d) || d.len() < 52 || d[4] != 1 || d[5] != 2 || r.u16(16)? != 1 || r.u16(18)? != 4 {
        return Err(format!("{name}: not an m68k ELF object"));
    }
    let (shoff, shnum, shstr) = (r.u32(32)? as usize, r.u16(48)? as usize, r.u16(50)? as usize);
    let sh = |i: usize, f: usize| r.u32(shoff + i * 40 + f * 4);
    let names = sh(shstr, 4)? as usize;
    let mut sections = vec![];
    for i in 0..shnum {
        let (kind, flags, off, size) = (sh(i, 1)?, sh(i, 2)?, sh(i, 4)? as usize, sh(i, 5)?);
        let bss = kind == 8;
        let alloc = flags & 2 != 0;
        let data = if alloc && !bss {
            d.get(off..off + size as usize).ok_or(format!("{name}: section is cut off"))?.to_vec()
        } else {
            vec![]
        };
        sections.push(Section {
            name: r.str(names + sh(i, 0)? as usize),
            code: flags & 4 != 0,
            bss,
            alloc,
            retain: flags & 0x20_0000 != 0,
            align: sh(i, 8)?.max(1),
            size,
            data,
            relocs: vec![],
        });
    }
    let mut symbols = vec![];
    for i in 0..shnum {
        if sh(i, 1)? != 2 {
            continue;
        }
        let (off, size, strs) = (sh(i, 4)? as usize, sh(i, 5)? as usize, sh(sh(i, 6)? as usize, 4)? as usize);
        for s in (off..off + size).step_by(16) {
            let (info, shndx) = (d[s + 12], r.u16(s + 14)?);
            symbols.push(Symbol {
                name: r.str(strs + r.u32(s)? as usize).into(),
                global: info >> 4 != 0,
                weak: info >> 4 == 2,
                is_section: info & 15 == 3,
                place: match shndx {
                    0 => Place::Undefined,
                    0xfff1 => Place::Absolute,
                    0xfff2 => Place::Common,
                    n => Place::Section(n as usize),
                },
                value: r.u32(s + 4)?,
                size: r.u32(s + 8)?,
            });
        }
    }
    for i in 0..shnum {
        let kind = sh(i, 1)?;
        let target = sh(i, 7)? as usize;
        if kind == 9 && sections[target].alloc {
            return Err(format!("{name}: REL relocations are not used on m68k"));
        }
        if kind != 4 || !sections[target].alloc {
            continue;
        }
        let (off, size) = (sh(i, 4)? as usize, sh(i, 5)? as usize);
        for e in (off..off + size).step_by(12) {
            let info = r.u32(e + 4)?;
            sections[target].relocs.push(Reloc {
                at: r.u32(e)?,
                kind: info as u8,
                sym: (info >> 8) as usize,
                add: r.u32(e + 8)? as i32,
            });
        }
    }
    Ok(Object { name: name.into(), sections, symbols })
}
