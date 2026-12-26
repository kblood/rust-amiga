//! The disk itself.

use crate::{Made, Res, elf::Program};
use amiga_bare_format::{
    Machine,
    disk::{HEAD, Head, Kind, PARTS, PROGRAM_AT, Part, SAVES_AT, SECTOR, SECTORS, list_at, sum},
};
use std::collections::BTreeMap;

/// Where the boot block has its numbers, 16 bytes for each machine.
const INFO: usize = 992;

/// What the disk has for one machine.
pub struct Side<K> {
    pub machine: Machine,
    pub program: Program,
    pub parts: Vec<Made<K>>,
}

/// LZ4 if that is smaller.
pub fn pack(bytes: &[u8]) -> (bool, Vec<u8>) {
    let small = lz4_flex::block::compress(bytes);
    if small.len() < bytes.len() { (true, small) } else { (false, bytes.to_vec()) }
}

/// One disk for all of them.
pub fn disk<K: Kind>(boot: &[u8], sides: &[Side<K>]) -> Res<Vec<u8>> {
    let lies: Vec<Vec<Vec<usize>>> = sides.iter().map(|s| vec![vec![0]; s.parts.len()]).collect();
    Ok(disks(boot, sides, &lies, 1)?.remove(0))
}

/// The disks of a game, `count` of them. Disk 1 boots and has the programs; the others have no boot block. `lies[s][p]` is the
/// disks, from 0, where part `p` of side `s` lies, the first one where it is listed first. The list of a machine names every
/// entry of every disk, in the same order on each disk, with the disk and the sector of each; so the game finds a part on any
/// disk from any disk.
pub fn disks<K: Kind>(boot: &[u8], sides: &[Side<K>], lies: &[Vec<Vec<usize>>], count: usize) -> Res<Vec<Vec<u8>>> {
    if boot.len() != 2 * SECTOR || count == 0 || lies.len() != sides.len() || count > u8::MAX as usize {
        return Err(format!("a boot block of {} bytes, {count} disks, or the plan does not match the parts", boot.len()).into());
    }
    let mut bufs: Vec<Vec<u8>> = (0..count).map(|_| vec![0; PROGRAM_AT * SECTOR]).collect();
    bufs[0][..boot.len()].copy_from_slice(boot);
    let disk = &mut bufs[0];
    for s in sides {
        let (p, code) = (&s.program, s.program.bytes()?);
        println!("{:?}: program {} bytes and {} to clear, {} addresses", s.machine, p.image.len(), p.bss, p.addresses.len());
        let info = [disk.len(), code.len().next_multiple_of(SECTOR), p.image.len(), p.bss as usize];
        for (i, n) in info.iter().enumerate() {
            disk[INFO + s.machine as usize * 16 + i * 4..][..4].copy_from_slice(&(*n as u32).to_be_bytes());
        }
        disk.extend(&code);
        disk.resize(disk.len().next_multiple_of(SECTOR), 0);
    }

    // What is there twice on a disk lies on it once, for one machine or for both, so the game sees by the sector that it has it.
    let mut known: Vec<BTreeMap<&[u8], usize>> = vec![BTreeMap::new(); count];
    let mut stamps = vec![];
    let mut lists = vec![];
    for (s, side) in sides.iter().enumerate() {
        println!("{:?}", side.machine);
        if lies[s].len() != side.parts.len() {
            return Err("the plan does not have every part".into());
        }
        let (mut list, mut stamp, mut entries) = (vec![], 0, 0);
        for (p, part) in side.parts.iter().enumerate() {
            let (packed, bytes) = pack(&part.bytes);
            for &d in &lies[s][p] {
                let end = bufs[d].len() / SECTOR;
                let sector = *known[d].entry(part.bytes.as_slice()).or_insert(end);
                let entry = Part {
                    kind: part.kind.number(),
                    id: part.id,
                    sub: part.sub,
                    disk: d as u8,
                    sector: sector as u16,
                    packed,
                    stored: bytes.len() as u32,
                    size: part.bytes.len() as u32,
                };
                if part.kind == K::STAMP {
                    stamp = sum(&part.bytes);
                }
                println!(
                    "  {:5} {:8} {:24} {:7} of {:7} on disk {}",
                    sector,
                    format!("{:?}", part.kind),
                    part.name,
                    entry.stored,
                    entry.size,
                    d + 1
                );
                list.extend(entry.write());
                entries += 1;
                if sector == end {
                    bufs[d].extend(&bytes);
                    let len = bufs[d].len().next_multiple_of(SECTOR);
                    bufs[d].resize(len, 0);
                }
            }
        }
        if entries > PARTS {
            return Err(format!("{:?}: {entries} entries, a list holds {PARTS}", side.machine).into());
        }
        stamps.push(stamp);
        lists.push((side.machine, entries, list));
    }
    if stamps.windows(2).any(|s| s[0] != s[1]) {
        return Err("the machines do not have the same story, so they could not have the same saved games".into());
    }

    let mut out = vec![];
    for (d, mut disk) in bufs.into_iter().enumerate() {
        println!("disk {}: {} KB of {} used", d + 1, disk.len().div_ceil(1024), SAVES_AT * SECTOR / 1024);
        if disk.len() > SAVES_AT * SECTOR {
            return Err(if count == 1 { "too much for one disk".to_string() } else { format!("too much for disk {}", d + 1) }.into());
        }
        for ((machine, entries, list), stamp) in lists.iter().zip(&stamps) {
            let at = list_at(*machine) * SECTOR;
            let head = Head { machine: *machine as u8, disk: d as u8, disks: count as u8, stamp: *stamp }.write::<K>(*entries);
            disk[at..at + HEAD].copy_from_slice(&head);
            disk[at + HEAD..at + HEAD + list.len()].copy_from_slice(list);
        }
        disk.resize(SECTORS * SECTOR, 0);
        if d == 0 {
            // Kickstart starts a boot block whose longs add up to all ones, with what overflows added again.
            let sum = disk[..2 * SECTOR].chunks_exact(4).fold(0u32, |sum, b| {
                let (n, over) = sum.overflowing_add(u32::from_be_bytes([b[0], b[1], b[2], b[3]]));
                n + over as u32
            });
            disk[4..8].copy_from_slice(&(!sum).to_be_bytes());
        }
        out.push(disk);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    /// What is packed here must be unpacked there.
    #[test]
    fn lz4_there_and_back() {
        let mut n = 1u32;
        for long in [1usize, 5, 13, 300, 5000, 70000] {
            let text: Vec<u8> = (0..long)
                .map(|i| {
                    n = n.wrapping_mul(1_103_515_245).wrapping_add(12345);
                    if i / 40 % 3 == 0 { (n >> 16) as u8 } else { (i / 7) as u8 }
                })
                .collect();
            let small = lz4_flex::block::compress(&text);
            let mut back = vec![0; long];
            assert!(amiga_bare_format::lz4::unpack(&small, &mut back) && back == text, "{long} bytes");
            // The Amiga gets it track by track, with what was left over in front.
            for piece in [amiga_bare_format::lz4::OVER, 700, 5632] {
                let (mut unpack, mut rest, mut from) = (amiga_bare_format::lz4::Unpack::new(), vec![], &small[..]);
                back.fill(0);
                while !from.is_empty() {
                    let (now, later) = from.split_at(piece.min(from.len()));
                    rest.extend(now);
                    let used = unpack.feed(&rest, &mut back, later.is_empty()).expect("whole");
                    rest.drain(..used);
                    assert!(rest.len() < amiga_bare_format::lz4::OVER);
                    from = later;
                }
                assert!(back == text, "{long} bytes in pieces of {piece}");
            }
            // Damaged ones must be refused or give something else, but never write outside.
            for i in 0..small.len().min(400) {
                let mut bad = small.clone();
                bad[i] ^= 0x55;
                amiga_bare_format::lz4::unpack(&bad, &mut back);
            }
            assert!(!amiga_bare_format::lz4::unpack(&small[..small.len() - 1], &mut back));
        }
    }
}
