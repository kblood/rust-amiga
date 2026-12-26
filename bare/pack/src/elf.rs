//! Takes the program out of the file that GNU `ld --emit-relocs` wrote: one image from address 0, and the places in it that hold
//! an address.

use crate::Res;

pub struct Program {
    pub image: Vec<u8>,
    pub bss: u32,
    pub addresses: Vec<u32>,
}

fn half(b: &[u8], at: usize) -> usize {
    u16::from_be_bytes([b[at], b[at + 1]]) as usize
}
fn long(b: &[u8], at: usize) -> usize {
    u32::from_be_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]) as usize
}

/// Size and bytes of a section; no bytes if the file has none for it.
pub fn section(elf: &[u8], name: &str) -> Res<(usize, Vec<u8>)> {
    if elf.len() < 52 || !elf.starts_with(b"\x7fELF\x01\x02") {
        return Err("not a big-endian ELF file of 32 bits".into());
    }
    let (table, size, count, names) = (long(elf, 32), half(elf, 46), half(elf, 48), half(elf, 50));
    let names = long(elf, table + names * size + 16);
    for i in 0..count {
        let h = &elf[table + i * size..][..size];
        let at = names + long(h, 0);
        if elf[at..].starts_with(name.as_bytes()) && elf[at + name.len()] == 0 {
            let (from, size) = (long(h, 16), long(h, 20));
            // Kind 8 has only a size.
            let bytes = if long(h, 4) == 8 { vec![] } else { elf[from..from + size].to_vec() };
            return Ok((size, bytes));
        }
    }
    Err(format!("the program has no section {name}").into())
}

pub fn program(elf: &[u8]) -> Res<Program> {
    let image = section(elf, ".image")?.1;
    let (_, places) = section(elf, ".rela.image")?;
    let mut addresses = vec![];
    for r in places.chunks_exact(12) {
        match r[7] {
            1 => addresses.push(long(r, 0) as u32),
            // Distances within the image stay as they are.
            0 | 4..=6 => {}
            kind => return Err(format!("an address of kind {kind} at {:#x}", long(r, 0)).into()),
        }
    }
    addresses.sort();
    addresses.dedup();
    let bss = section(elf, ".bss").map_or(0, |s| s.0) as u32;
    if image.len() % 4 != 0 || bss % 4 != 0 || long(elf, 24) != 0 {
        return Err("the program must begin at 0 and be a multiple of 4 bytes long".into());
    }
    if let Some(a) = addresses.iter().find(|a| **a % 2 != 0) {
        return Err(format!("the address at {a:#x} lies on an odd place").into());
    }
    Ok(Program { image, bss, addresses })
}

impl Program {
    /// Image, then the distance from each address to the next as a word, 0 at the end.
    pub fn bytes(&self) -> Res<Vec<u8>> {
        let mut out = self.image.clone();
        let mut last = 0;
        for a in &self.addresses {
            let far = u16::try_from(a - last).ok().filter(|f| *f > 0).ok_or("64 KB without an address in the program")?;
            out.extend(far.to_be_bytes());
            last = *a;
        }
        out.extend([0, 0]);
        Ok(out)
    }
}
