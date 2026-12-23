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
    // From 65280 sections on, their number and that of the names stand in the first section header.
    let shnum = if shnum == 0 && shoff != 0 { sh(0, 5)? as usize } else { shnum };
    let shstr = if shstr == 0xffff { sh(0, 6)? as usize } else { shstr };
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
        // Section numbers too large for a symbol's 16 bits stand in a table of their own.
        let mut wide = None;
        for w in 0..shnum {
            if sh(w, 1)? == 18 && sh(w, 6)? as usize == i {
                wide = Some(sh(w, 4)? as usize);
            }
        }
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
                    0xffff => {
                        let table = wide.ok_or(format!("{name}: the table of large section numbers is missing"))?;
                        Place::Section(r.u32(table + (s - off) / 4)? as usize)
                    }
                    n @ 0xff00.. => return Err(format!("{name}: symbol in the unknown special section {n:#x}")),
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

#[cfg(test)]
mod tests {
    use super::*;

    /// An object with `n` sections: names, symbols, the table of large section numbers, empty ones, and `.text` as the last.
    fn object(n: u32) -> Vec<u8> {
        let many = n >= 0xff00;
        let names = b"\0.text\0start\0";
        let mut d = b"\x7fELF\x01\x02\x01".to_vec();
        d.resize(52, 0);
        d[17] = 1;
        d[19] = 4;
        let strings = d.len() as u32;
        d.extend(names);
        d.resize(d.len().next_multiple_of(4), 0);
        let symbols = d.len() as u32;
        d.extend([0; 16]);
        let place = if many { 0xffff } else { n - 1 };
        for w in [7, 2, 0, 0x1000_0000 | place] {
            d.extend(w.to_be_bytes());
        }
        let large = d.len() as u32;
        d.extend([0; 4]);
        d.extend((if many { n - 1 } else { 0 }).to_be_bytes());
        let text = d.len() as u32;
        d.extend([0x4e, 0x71, 0x4e, 0x75]);
        let headers = d.len() as u32;
        for i in 0..n {
            // name, type, flags, address, offset, size, link, info, alignment, size of an entry
            let h = match i {
                0 if many => [0, 0, 0, 0, 0, n, 1, 0, 0, 0],
                1 => [0, 3, 0, 0, strings, names.len() as u32, 0, 0, 1, 0],
                2 => [0, 2, 0, 0, symbols, 32, 1, 1, 4, 16],
                3 => [0, 18, 0, 0, large, 8, 2, 0, 4, 4],
                i if i == n - 1 => [1, 1, 6, 0, text, 4, 0, 0, 2, 0],
                _ => [0; 10],
            };
            d.extend(h.iter().flat_map(|w| w.to_be_bytes()));
        }
        d[32..36].copy_from_slice(&headers.to_be_bytes());
        let (count, names) = if many { (0, 0xffff) } else { (n as u16, 1u16) };
        d[48..50].copy_from_slice(&count.to_be_bytes());
        d[50..52].copy_from_slice(&names.to_be_bytes());
        d
    }

    #[test]
    fn more_sections_than_16_bits_hold() {
        // The last count that fits, the first that does not, and one past all 16 bits.
        for n in [5, 0xfeff, 0xff00, 70_000] {
            let o = read("test", &object(n)).unwrap();
            assert_eq!(o.sections.len(), n as usize);
            let s = o.symbols.iter().find(|s| &*s.name == "start").unwrap();
            assert_eq!((s.place, s.value), (Place::Section(n as usize - 1), 2));
            let text = &o.sections[n as usize - 1];
            assert_eq!((text.name.as_str(), text.code, &text.data[..]), (".text", true, &[0x4e, 0x71, 0x4e, 0x75][..]));
        }
    }

    #[test]
    fn broken_section_numbers_are_errors() {
        let mut d = object(0xff00);
        let table = 52 + 16 + 32 + 8 + 4 + 3 * 40 + 4;
        assert_eq!(d[table + 3], 18);
        d[table + 3] = 1;
        assert!(read("test", &d).err().unwrap().contains("large section numbers"));
        let mut d = object(5);
        d[52 + 16 + 16 + 14..][..2].copy_from_slice(&[0xff, 0x05]);
        assert!(read("test", &d).err().unwrap().contains("0xff05"));
    }
}
