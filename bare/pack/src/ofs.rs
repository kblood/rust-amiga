//! An Amiga file system volume (OFS, `DOS\0`) holding one file: the one-disk image of the game. Runs on the PC.
//!
//! Layout as the Linux kernel reads it (`fs/affs/amigaffs.h`, `fs/affs/affs.h`, `fs/affs/file.c`, `fs/affs/namei.c`,
//! `fs/affs/bitmap.c`, fetched and read): the root block in the middle of the volume, a bitmap block (bit set = free, from block
//! 2), the file header with a table of 72 data-block pointers stored from the end of the table, extension blocks of 72 pointers
//! each, and data blocks of 488 bytes with a 24-byte header. Every block but the bitmap has its checksum at byte 20 (the bitmap's
//! at byte 0): the longs of the block sum to zero.
//! The data block's sequence number is 1-based, as the AmigaOS developer documentation says; the Linux code is not clear on it.
//! Not checked against AmigaDOS itself.

use crate::Res;

const BLOCK: usize = 512;
/// The first two blocks are the boot block, which the volume leaves empty.
const RESERVED: u32 = 2;
/// Bytes of file data in one OFS data block.
const DATA: usize = BLOCK - 24;
/// Pointers in a file header or an extension block (the hash table of the root has the same size).
const SLOTS: usize = 72;
/// Bits in one bitmap block: 127 longs.
const BITS: usize = (BLOCK - 4) * 8;
/// The root's list of bitmap blocks has 25 entries.
const BITMAPS: usize = 25;
const T_HEADER: u32 = 2;
const T_LIST: u32 = 16;
const T_DATA: u32 = 8;
const ST_ROOT: u32 = 1;
const ST_FILE: u32 = (-3i32) as u32;
const NONE: u32 = 0xFFFF_FFFF;

fn w(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_be_bytes());
}

fn long(b: &[u8], at: usize) -> u32 {
    u32::from_be_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// Sets the checksum at `at` so that the longs of the block sum to zero.
fn seal(b: &mut [u8], at: usize) {
    w(b, at, 0);
    let sum = (0..BLOCK).step_by(4).fold(0u32, |s, i| s.wrapping_add(long(b, i)));
    w(b, at, sum.wrapping_neg());
}

fn sums_to_zero(b: &[u8]) -> bool {
    (0..BLOCK).step_by(4).fold(0u32, |s, i| s.wrapping_add(long(b, i))) == 0
}

/// The directory hash of a name, as `fs/affs/namei.c` makes it: for the name's first 30 bytes, uppercase, the hash of the
/// length and each byte in turn, times 13 plus the byte, masked to 11 bits, then modulo the table size.
pub fn hash(name: &str) -> usize {
    let bytes = &name.as_bytes()[..name.len().min(30)];
    let h = bytes.iter().fold(bytes.len() as u32, |h, c| (h * 13 + c.to_ascii_uppercase() as u32) & 0x7ff);
    h as usize % SLOTS
}

/// A BCPL string (a length byte, then the text) at `at`, at most 30 bytes.
fn bcpl(b: &mut [u8], at: usize, text: &str) {
    let text = &text.as_bytes()[..text.len().min(30)];
    b[at] = text.len() as u8;
    b[at + 1..at + 1 + text.len()].copy_from_slice(text);
}

/// The volume of `data` as the file `file`, in a volume called `label`. The volume has a whole number of 32-block cylinders.
pub fn volume(label: &str, file: &str, data: &[u8]) -> Res<Vec<u8>> {
    let d = data.len().div_ceil(DATA);
    let lists = if d <= SLOTS { 0 } else { (d - SLOTS).div_ceil(SLOTS) };
    // Blocks: two boot blocks, the root, the bitmap blocks, the file header, the extension blocks and the data.
    let mut blocks: usize = 32;
    let bitmaps = loop {
        let bm = (blocks - RESERVED as usize).div_ceil(BITS);
        let need = RESERVED as usize + 1 + bm + 1 + lists + d;
        let next = need.next_multiple_of(32);
        if next == blocks {
            break bm;
        }
        blocks = next;
    };
    if bitmaps > BITMAPS {
        return Err("the file is too big for one bitmap root".into());
    }
    let root = (blocks / 2) as u32;
    let mut used = vec![false; blocks];
    used[root as usize] = true;
    let mut next = RESERVED;
    let mut take = |used: &mut Vec<bool>| {
        if next == root {
            next += 1;
        }
        let b = next;
        next += 1;
        used[b as usize] = true;
        b
    };
    let bitmap_blocks: Vec<u32> = (0..bitmaps).map(|_| take(&mut used)).collect();
    let header = take(&mut used);
    let list_blocks: Vec<u32> = (0..lists).map(|_| take(&mut used)).collect();
    let data_blocks: Vec<u32> = (0..d).map(|_| take(&mut used)).collect();

    let mut img = vec![0u8; blocks * BLOCK];
    let at = |b: u32| b as usize * BLOCK;

    for (i, &blk) in data_blocks.iter().enumerate() {
        let chunk = &data[i * DATA..((i + 1) * DATA).min(data.len())];
        let b = &mut img[at(blk)..][..BLOCK];
        w(b, 0, T_DATA);
        w(b, 4, header);
        w(b, 8, i as u32 + 1);
        w(b, 12, chunk.len() as u32);
        w(b, 16, data_blocks.get(i + 1).copied().unwrap_or(0));
        b[24..24 + chunk.len()].copy_from_slice(chunk);
        seal(b, 20);
    }

    // The table holds the blocks of this block's part of the file, from the end: entry `k` is at 24 + 4 * (71 - k).
    let table = |b: &mut [u8], part: &[u32]| {
        for (k, &blk) in part.iter().enumerate() {
            w(b, 24 + 4 * (SLOTS - 1 - k), blk);
        }
    };
    for (j, &blk) in list_blocks.iter().enumerate() {
        let part = &data_blocks[(j + 1) * SLOTS..((j + 2) * SLOTS).min(d)];
        let b = &mut img[at(blk)..][..BLOCK];
        w(b, 0, T_LIST);
        w(b, 4, blk);
        w(b, 8, part.len() as u32);
        table(b, part);
        w(b, 496, 0);
        w(b, 500, header);
        w(b, 504, list_blocks.get(j + 1).copied().unwrap_or(0));
        w(b, 508, ST_FILE);
        seal(b, 20);
    }
    {
        let first = &data_blocks[..d.min(SLOTS)];
        let b = &mut img[at(header)..][..BLOCK];
        w(b, 0, T_HEADER);
        w(b, 4, header);
        w(b, 8, first.len() as u32);
        w(b, 16, data_blocks.first().copied().unwrap_or(0));
        table(b, first);
        w(b, 320, 0);
        w(b, 324, data.len() as u32);
        bcpl(b, 432, file);
        w(b, 496, 0);
        w(b, 500, root);
        w(b, 504, list_blocks.first().copied().unwrap_or(0));
        w(b, 508, ST_FILE);
        seal(b, 20);
    }
    {
        let b = &mut img[at(root)..][..BLOCK];
        w(b, 0, T_HEADER);
        w(b, 12, SLOTS as u32);
        w(b, 24 + 4 * hash(file), header);
        w(b, 312, NONE);
        for (k, &blk) in bitmap_blocks.iter().enumerate() {
            w(b, 316 + 4 * k, blk);
        }
        w(b, 416, 0);
        bcpl(b, 432, label);
        w(b, 508, ST_ROOT);
        seal(b, 20);
    }
    for (k, &blk) in bitmap_blocks.iter().enumerate() {
        let b = &mut img[at(blk)..][..BLOCK];
        for i in 0..BITS {
            let block = RESERVED as usize + k * BITS + i;
            if block < blocks && !used[block] {
                let idx = 4 * (1 + i / 32);
                let v = long(b, idx) | (1 << (i % 32));
                w(b, idx, v);
            }
        }
        seal(b, 0);
    }
    Ok(img)
}

/// Reads the file `name` of a volume made by `volume`, checks every block it reaches and the bitmap, and returns its bytes.
pub fn file(vol: &[u8], name: &str) -> Res<Vec<u8>> {
    if vol.is_empty() || vol.len() % BLOCK != 0 {
        return Err("a volume is a whole number of blocks".into());
    }
    let blocks = vol.len() / BLOCK;
    let root = blocks / 2;
    let rb = &vol[root * BLOCK..][..BLOCK];
    if long(rb, 0) != T_HEADER || long(rb, 508) != ST_ROOT || !sums_to_zero(rb) {
        return Err("no root block in the middle of the volume, or its checksum is wrong".into());
    }
    let mut used = vec![false; blocks];
    used[root] = true;
    for b in 0..RESERVED as usize {
        used[b] = true;
    }
    let mut bitmaps = vec![];
    for k in 0..BITMAPS {
        let blk = long(rb, 316 + 4 * k) as usize;
        if blk == 0 {
            break;
        }
        if blk >= blocks {
            return Err("a bitmap pointer is past the end".into());
        }
        bitmaps.push(blk);
        used[blk] = true;
    }
    let header = long(rb, 24 + 4 * hash(name)) as usize;
    if header == 0 {
        return Err(format!("no file {name} in the root").into());
    }
    let hb = block(vol, header)?;
    if long(hb, 0) != T_HEADER || long(hb, 508) != ST_FILE || !sums_to_zero(hb) {
        return Err(format!("the header of {name} is wrong").into());
    }
    if text(hb, 432) != name {
        return Err(format!("the header at {header} names {:?}", text(hb, 432)).into());
    }
    used[header] = true;
    let size = long(hb, 324) as usize;
    let mut data = vec![];
    let mut part = hb;
    let mut index = 0usize;
    loop {
        let count = long(part, 8) as usize;
        for k in 0..count {
            let blk = long(part, 24 + 4 * (SLOTS - 1 - k)) as usize;
            let db = block(vol, blk)?;
            if long(db, 0) != T_DATA || long(db, 4) as usize != header || long(db, 8) as usize != index + 1 || !sums_to_zero(db) {
                return Err(format!("data block {blk} of {name} is wrong").into());
            }
            used[blk] = true;
            let n = long(db, 12) as usize;
            data.extend_from_slice(&db[24..24 + n]);
            index += 1;
        }
        let next = long(part, 504) as usize;
        if next == 0 {
            break;
        }
        let lb = block(vol, next)?;
        if long(lb, 0) != T_LIST || long(lb, 4) as usize != next || !sums_to_zero(lb) {
            return Err(format!("the extension block {next} is wrong").into());
        }
        used[next] = true;
        part = lb;
    }
    if data.len() != size {
        return Err(format!("{name} has {} bytes in its blocks and {size} in its header", data.len()).into());
    }
    // Every block is used or free as the bitmap says: a bit set means free.
    for (k, &blk) in bitmaps.iter().enumerate() {
        let b = block(vol, blk)?;
        if !sums_to_zero(b) {
            return Err(format!("the bitmap block {blk} has a wrong checksum").into());
        }
        for i in 0..BITS {
            let block_no = RESERVED as usize + k * BITS + i;
            if block_no >= blocks {
                break;
            }
            let free = ((long(b, 4 * (1 + i / 32)) >> (i % 32)) & 1) == 1;
            if free == used[block_no] {
                return Err(
                    format!("block {block_no} is {} in the bitmap but used by the files", if free { "free" } else { "used" }).into()
                );
            }
        }
    }
    Ok(data)
}

fn block(vol: &[u8], n: usize) -> Res<&[u8]> {
    vol.get(n * BLOCK..(n + 1) * BLOCK).ok_or_else(|| format!("block {n} is past the end").into())
}

fn text(b: &[u8], at: usize) -> String {
    let n = (b[at] as usize).min(30);
    String::from_utf8_lossy(&b[at + 1..at + 1 + n]).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hash_is_the_kernels() {
        // length 2 -> 2; 'G' 71: 2*13+71 = 97; 'O' 79: 97*13+79 = 1340, and 1340 % 72 = 44
        assert_eq!(hash("GO"), 44);
    }

    #[test]
    fn a_file_reads_back_from_its_volume() {
        for len in [0, 1, 487, 488, 489, 72 * 488, 72 * 488 + 1, 1760 * 512] {
            let data: Vec<u8> = (0..len).map(|i| (i * 31 % 253) as u8).collect();
            let vol = volume("GAME", "game.adf", &data).unwrap();
            assert_eq!(vol.len() % (32 * BLOCK), 0, "not whole cylinders at {len}");
            assert_eq!(file(&vol, "game.adf").unwrap(), data, "len {len}");
        }
    }

    #[test]
    fn a_wrong_block_is_found() {
        let vol = volume("GAME", "game.adf", &[7; 5000]).unwrap();
        let mut bad = vol.clone();
        let root = vol.len() / BLOCK / 2;
        bad[root * BLOCK + 300] ^= 1;
        assert!(file(&bad, "game.adf").is_err());
        let mut data_bad = vol.clone();
        let hdr = long(&vol[(vol.len() / BLOCK / 2) * BLOCK..], 24 + 4 * hash("game.adf")) as usize;
        data_bad[hdr * BLOCK + 40] ^= 1;
        assert!(file(&data_bad, "game.adf").is_err());
    }
}
