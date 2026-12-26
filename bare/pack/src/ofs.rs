//! An Amiga file system volume (OFS, `DOS\0`) with files, and folders in its root. Runs on the PC.
//!
//! Layout as the Linux kernel reads it (`fs/affs/amigaffs.h`, `fs/affs/affs.h`, `fs/affs/file.c`, `fs/affs/namei.c`,
//! `fs/affs/bitmap.c`, fetched and read): the root block in the middle of the volume, a bitmap block (bit set = free, from block
//! 2), the file header with a table of 72 data-block pointers stored from the end of the table, extension blocks of 72 pointers
//! each, and data blocks of 488 bytes with a 24-byte header. Every block but the bitmap has its checksum at byte 20 (the bitmap's
//! at byte 0): the longs of the block sum to zero.
//! The data block's sequence number is 1-based, as the AmigaOS developer documentation says; the Linux code is not clear on it.
//! Checked by AROS, which starts a game from such a volume; not by AmigaDOS itself.

use crate::Res;
use std::collections::BTreeMap;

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
/// A folder in the root.
const ST_FOLDER: u32 = 2;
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

/// One block after the other, except the root's.
struct Blocks {
    next: u32,
    root: u32,
}
impl Blocks {
    fn take(&mut self, count: usize) -> Vec<u32> {
        let mut out = vec![];
        while out.len() < count {
            if self.next != self.root {
                out.push(self.next);
            }
            self.next += 1;
        }
        out
    }
}

/// How many extension blocks a file of `d` data blocks needs.
fn lists(d: usize) -> usize {
    d.saturating_sub(SLOTS).div_ceil(SLOTS)
}

/// Puts the header `new`, which is called `name`, into the folder (or root) at `folder`: into the table there, or at the end of the row of
/// those that have the same place in it.
fn enter(img: &mut [u8], folder: u32, name: &str, new: u32) -> Res<()> {
    let (mut at, mut field) = (folder as usize * BLOCK, 24 + 4 * hash(name));
    loop {
        let next = long(&img[at..], field) as usize;
        if next == 0 {
            break;
        }
        (at, field) = (next * BLOCK, 496);
        if text(&img[at..at + BLOCK], 432).eq_ignore_ascii_case(name) {
            return Err(format!("`{name}` is there twice").into());
        }
    }
    let b = &mut img[at..at + BLOCK];
    w(b, field, new);
    seal(b, 20);
    Ok(())
}

/// A volume called `label` with these files: a name, or `folder/name`. It has a whole number of 32-block cylinders.
pub fn volume(label: &str, files: &[(&str, &[u8])]) -> Res<Vec<u8>> {
    let mut folders: Vec<&str> = files.iter().filter_map(|f| f.0.split_once('/')).map(|f| f.0).collect();
    folders.sort();
    folders.dedup();
    for name in files.iter().flat_map(|f| f.0.splitn(2, '/')).chain([label]) {
        if name.is_empty() || name.len() > 30 || !name.is_ascii() || name.contains([':', '/']) {
            return Err(format!("`{name}` cannot be a name on an Amiga disk").into());
        }
    }
    // Two boot blocks, the root, the bitmap blocks, the headers, the extension blocks and the data.
    let need: usize = files.iter().map(|f| f.1.len().div_ceil(DATA)).map(|d| 1 + lists(d) + d).sum::<usize>() + folders.len();
    let mut blocks: usize = 32;
    let bitmaps = loop {
        let bm = (blocks - RESERVED as usize).div_ceil(BITS);
        let next = (RESERVED as usize + 1 + bm + need).next_multiple_of(32);
        if next <= blocks {
            break bm;
        }
        blocks = next;
    };
    if bitmaps > BITMAPS {
        return Err("the files are too big for one bitmap root".into());
    }
    let root = (blocks / 2) as u32;
    let mut free = Blocks { next: RESERVED, root };
    let bitmap_blocks = free.take(bitmaps);
    let mut img = vec![0u8; blocks * BLOCK];
    // So a file system knows the volume; there is nothing to boot by itself.
    img[..4].copy_from_slice(b"DOS\0");
    let at = |b: u32| b as usize * BLOCK;
    {
        let b = &mut img[at(root)..][..BLOCK];
        w(b, 0, T_HEADER);
        w(b, 12, SLOTS as u32);
        w(b, 312, NONE);
        for (k, &blk) in bitmap_blocks.iter().enumerate() {
            w(b, 316 + 4 * k, blk);
        }
        bcpl(b, 432, label);
        w(b, 508, ST_ROOT);
        seal(b, 20);
    }
    let homes = free.take(folders.len());
    for (name, &home) in folders.iter().zip(&homes) {
        let b = &mut img[at(home)..][..BLOCK];
        w(b, 0, T_HEADER);
        w(b, 4, home);
        bcpl(b, 432, name);
        w(b, 500, root);
        w(b, 508, ST_FOLDER);
        seal(b, 20);
        enter(&mut img, root, name, home)?;
    }
    // The table holds the blocks of this block's part of the file, from the end: entry `k` is at 24 + 4 * (71 - k).
    let table = |b: &mut [u8], part: &[u32]| {
        for (k, &blk) in part.iter().enumerate() {
            w(b, 24 + 4 * (SLOTS - 1 - k), blk);
        }
    };
    for (path, data) in files {
        let (home, name) = match path.split_once('/') {
            Some((folder, name)) => (homes[folders.iter().position(|f| *f == folder).unwrap_or(0)], name),
            None => (root, *path),
        };
        let d = data.len().div_ceil(DATA);
        let header = free.take(1)[0];
        let (list_blocks, data_blocks) = (free.take(lists(d)), free.take(d));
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
        for (j, &blk) in list_blocks.iter().enumerate() {
            let part = &data_blocks[(j + 1) * SLOTS..((j + 2) * SLOTS).min(d)];
            let b = &mut img[at(blk)..][..BLOCK];
            w(b, 0, T_LIST);
            w(b, 4, blk);
            w(b, 8, part.len() as u32);
            table(b, part);
            w(b, 500, header);
            w(b, 504, list_blocks.get(j + 1).copied().unwrap_or(0));
            w(b, 508, ST_FILE);
            seal(b, 20);
        }
        let first = &data_blocks[..d.min(SLOTS)];
        let b = &mut img[at(header)..][..BLOCK];
        w(b, 0, T_HEADER);
        w(b, 4, header);
        w(b, 8, first.len() as u32);
        w(b, 16, data_blocks.first().copied().unwrap_or(0));
        table(b, first);
        w(b, 324, data.len() as u32);
        bcpl(b, 432, name);
        w(b, 500, home);
        w(b, 504, list_blocks.first().copied().unwrap_or(0));
        w(b, 508, ST_FILE);
        seal(b, 20);
        enter(&mut img, home, name, header)?;
    }
    for (k, &blk) in bitmap_blocks.iter().enumerate() {
        let b = &mut img[at(blk)..][..BLOCK];
        for i in 0..BITS {
            let block = RESERVED as usize + k * BITS + i;
            if block < blocks && block as u32 >= free.next && block as u32 != root {
                let idx = 4 * (1 + i / 32);
                let v = long(b, idx) | (1 << (i % 32));
                w(b, idx, v);
            }
        }
        seal(b, 0);
    }
    Ok(img)
}

/// Reads all files of a volume made by `volume`, by their paths, and checks every block it reaches and the bitmap.
pub fn files(vol: &[u8]) -> Res<BTreeMap<String, Vec<u8>>> {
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
    used[..RESERVED as usize].fill(true);
    let mut bitmaps = vec![];
    for k in 0..BITMAPS {
        let blk = long(rb, 316 + 4 * k) as usize;
        if blk == 0 {
            break;
        }
        block(vol, blk)?;
        bitmaps.push(blk);
        used[blk] = true;
    }
    let mut out = BTreeMap::new();
    let mut todo = vec![(root, String::new())];
    while let Some((folder, path)) = todo.pop() {
        for slot in 0..SLOTS {
            let mut at = long(block(vol, folder)?, 24 + 4 * slot) as usize;
            while at != 0 {
                let hb = block(vol, at)?;
                let name = format!("{path}{}", text(hb, 432));
                if long(hb, 0) != T_HEADER || long(hb, 4) as usize != at || long(hb, 500) as usize != folder || !sums_to_zero(hb) {
                    return Err(format!("the header of {name} is wrong").into());
                }
                if hash(&text(hb, 432)) != slot || used[at] {
                    return Err(format!("{name} is not where it belongs").into());
                }
                used[at] = true;
                match long(hb, 508) {
                    ST_FOLDER => todo.push((at, format!("{name}/"))),
                    ST_FILE => {
                        let bytes = contents(vol, at, &name, &mut used)?;
                        out.insert(name, bytes);
                    }
                    kind => return Err(format!("{name} is of kind {kind}").into()),
                }
                at = long(hb, 496) as usize;
            }
        }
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
                return Err(format!("block {block_no}: the bitmap says {}, the files do not", if free { "free" } else { "used" }).into());
            }
        }
    }
    Ok(out)
}

/// The bytes of the file whose header is at `header`.
fn contents(vol: &[u8], header: usize, name: &str, used: &mut [bool]) -> Res<Vec<u8>> {
    let mut part = block(vol, header)?;
    let size = long(part, 324) as usize;
    let (mut data, mut index) = (vec![], 0);
    loop {
        for k in 0..long(part, 8) as usize {
            let blk = long(part, 24 + 4 * (SLOTS - 1 - k)) as usize;
            let db = block(vol, blk)?;
            if long(db, 0) != T_DATA || long(db, 4) as usize != header || long(db, 8) as usize != index + 1 || !sums_to_zero(db) {
                return Err(format!("data block {blk} of {name} is wrong").into());
            }
            used[blk] = true;
            data.extend_from_slice(&db[24..24 + long(db, 12) as usize]);
            index += 1;
        }
        let next = long(part, 504) as usize;
        if next == 0 {
            break;
        }
        part = block(vol, next)?;
        if long(part, 0) != T_LIST || long(part, 4) as usize != next || !sums_to_zero(part) {
            return Err(format!("the extension block {next} is wrong").into());
        }
        used[next] = true;
    }
    if data.len() != size {
        return Err(format!("{name} has {} bytes in its blocks and {size} in its header", data.len()).into());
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
    fn files_read_back_from_their_volume() {
        for len in [0, 1, 487, 488, 489, 72 * 488, 72 * 488 + 1, 1760 * 512] {
            let data: Vec<u8> = (0..len).map(|i| (i * 31 % 253) as u8).collect();
            // Many names, so that some of them share a place in the table.
            let many: Vec<(String, Vec<u8>)> = (0..60).map(|i| (format!("n{i}"), vec![i as u8; i * 20])).collect();
            let mut files: Vec<(&str, &[u8])> = vec![("game-1.adf", &data), ("s/startup-sequence", b"game\n"), ("s/other", &[])];
            files.extend(many.iter().map(|f| (f.0.as_str(), f.1.as_slice())));
            let vol = volume("GAME", &files).unwrap();
            assert_eq!(vol.len() % (32 * BLOCK), 0, "not whole cylinders at {len}");
            let read = super::files(&vol).unwrap();
            assert_eq!(read.len(), files.len());
            assert!(files.iter().all(|f| read[f.0] == f.1), "len {len}");
        }
    }

    #[test]
    fn names_that_cannot_be_are_refused() {
        for files in [vec!["a", "A"], vec![""], vec!["a:b"], vec!["a/b/c"], vec!["a name that is longer than an Amiga has"], vec!["s", "s/x"]] {
            let files: Vec<(&str, &[u8])> = files.iter().map(|n| (*n, &b""[..])).collect();
            assert!(volume("GAME", &files).is_err(), "{files:?}");
        }
    }

    #[test]
    fn a_wrong_block_is_found() {
        let vol = volume("GAME", &[("game.adf", &[7; 5000])]).unwrap();
        let root = vol.len() / 2;
        let header = long(&vol[root..], 24 + 4 * hash("game.adf")) as usize * BLOCK;
        let data = long(&vol[header..], 16) as usize * BLOCK;
        for at in [root + 300, header + 40, data + 40, long(&vol[root..], 316) as usize * BLOCK + 60] {
            let mut bad = vol.clone();
            bad[at] ^= 1;
            assert!(files(&bad).is_err(), "a change at {at} went unseen");
        }
    }
}
