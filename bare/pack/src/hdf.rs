//! The hard disk image of a game: a rigid disk block and one partition from which an Amiga starts. The game's disks are files in it,
//! and its programs are programs of AmigaDOS, see [`game`]. Runs on the PC.
//!
//! Layout, as the Linux kernel reads it (`include/uapi/linux/affs_hardblocks.h` and `block/partitions/amiga.c`): block 0 is the
//! "RDSK" block, block 1 the first "PART" block, the partition starts at cylinder 1. Every block of 512 bytes with a header
//! (the RDB and the PART blocks) sums to zero over its first 64 longs; the checksum field holds the negated sum of the others.
//! The environment table: the kernel reads entries 3 (heads), 5 (blocks per track), 9 and 10 (first and last cylinder) and 16
//! (the DOS type). The other entries are as HDToolbox writes them, which the kernel does not read; not checked here.

use crate::{Res, adf, elf::Program, hunk, ofs};
use amiga_bare_format::{Machine, disk::Kind};

/// Bytes in a block.
pub const BLOCK: usize = 512;
/// Blocks on one cylinder: one head of 32 sectors.
pub const CYLINDER: usize = 32;
/// Cylinder 0 holds the rigid disk block and the partition list; the partition starts at cylinder 1.
const RESERVED: usize = 1;
/// The header of the RDB and of a PART block: 64 longs.
const HEADER: usize = 256;
/// The SCSI id of the drive, as the Amiga uses it.
const HOST: u32 = 7;
const NONE: u32 = 0xFFFF_FFFF;
/// The DOS type of the partition: "DOS" and a 0, the first file system, which every Kickstart has.
const DOS: u32 = u32::from_be_bytes(*b"DOS\0");

/// What `read` finds in an image.
#[derive(Debug, PartialEq, Eq)]
pub struct Info {
    pub cylinders: u32,
    /// The first block of the partition.
    pub first: u32,
    /// The blocks of the partition.
    pub blocks: u32,
    pub dos_type: u32,
    pub name: String,
}

fn long(b: &[u8], at: usize) -> u32 {
    u32::from_be_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn set(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_be_bytes());
}

/// Puts the checksum in a header so that its 64 longs sum to zero.
fn seal(b: &mut [u8]) {
    set(b, 8, 0);
    let sum = (0..HEADER).step_by(4).fold(0u32, |s, at| s.wrapping_add(long(b, at)));
    set(b, 8, sum.wrapping_neg());
}

fn sums_to_zero(b: &[u8]) -> bool {
    (0..HEADER).step_by(4).fold(0u32, |s, at| s.wrapping_add(long(b, at))) == 0
}

/// A hard disk that starts the game by itself, without a floppy; copied into a folder of any other hard disk its files start there too.
/// `name`: what the game is called to `amiga-bare` (`AMIGA_NAME`). `launch`: the code of `start/launch.s`. The rest as for
/// [`adf::disks`], with programs built with the `hdf` feature.
///
/// The files: `<name>` finds out which machine it is and loads `<name>.a500` or `<name>.aga`, which reads `<name>-1.adf` and so on, the
/// game's disks without programs. `s/startup-sequence` starts the first.
pub fn game<K: Kind>(name: &str, launch: &[u8], mut sides: Vec<adf::Side<K>>, lies: &[Vec<Vec<usize>>], count: usize) -> Res<Vec<u8>> {
    if count > 8 {
        return Err(format!("{count} disks; a program for the hard disk opens 8").into());
    }
    let names = [Machine::A500, Machine::Aga].map(|m| (m, format!("{name}.{}", if m == Machine::A500 { "a500" } else { "aga" })));
    let mut files = vec![(name.to_string(), hunk::launcher(launch, &names[0].1, &names[1].1)?)];
    for (machine, file) in names {
        let side = sides.iter_mut().find(|s| s.machine == machine).ok_or("a hard disk is for both machines")?;
        files.push((file, hunk::file(&core::mem::replace(&mut side.program, Program { image: vec![], bss: 0, addresses: vec![] }))));
    }
    for (nr, disk) in (1..).zip(adf::disks(&[0; 2 * BLOCK], &sides, lies, count)?) {
        files.push((format!("{name}-{nr}.adf"), disk));
    }
    files.push(("s/startup-sequence".into(), format!("{name}\n").into_bytes()));
    let files: Vec<(&str, &[u8])> = files.iter().map(|f| (f.0.as_str(), f.1.as_slice())).collect();
    let label = name.to_uppercase();
    image(&ofs::volume(&label, &files)?, &label)
}

/// The image of a disk: the partition is the disk's bytes, padded to whole cylinders. `maker`: what the drive says of itself, 8
/// letters at most.
pub fn image(partition: &[u8], maker: &str) -> Res<Vec<u8>> {
    let blocks = partition.len().div_ceil(BLOCK).next_multiple_of(CYLINDER);
    if blocks == 0 {
        return Err("the partition is empty".into());
    }
    if !maker.is_ascii() {
        return Err(format!("`{maker}`: the name of the drive must be ASCII").into());
    }
    let cylinders = RESERVED + blocks / CYLINDER;
    let first = RESERVED * CYLINDER;
    let mut img = vec![0u8; (first + blocks) * BLOCK];
    img[first * BLOCK..][..partition.len()].copy_from_slice(partition);

    let mut rdb = [0u8; HEADER];
    rdb[0..4].copy_from_slice(b"RDSK");
    set(&mut rdb, 4, (HEADER / 4) as u32);
    set(&mut rdb, 12, HOST);
    set(&mut rdb, 16, BLOCK as u32);
    set(&mut rdb, 24, NONE);
    set(&mut rdb, 28, 1);
    set(&mut rdb, 32, NONE);
    set(&mut rdb, 36, NONE);
    set(&mut rdb, 64, cylinders as u32);
    set(&mut rdb, 68, CYLINDER as u32);
    set(&mut rdb, 72, 1);
    set(&mut rdb, 132, first as u32);
    set(&mut rdb, 136, RESERVED as u32);
    set(&mut rdb, 140, cylinders as u32 - 1);
    set(&mut rdb, 144, CYLINDER as u32);
    set(&mut rdb, 152, 1);
    rdb[160..168].copy_from_slice(format!("{maker:8.8}").as_bytes());
    rdb[168..184].copy_from_slice(b"GAME DISK       ");
    rdb[184..188].copy_from_slice(b"1.0 ");
    seal(&mut rdb);
    img[..HEADER].copy_from_slice(&rdb);

    let mut pb = [0u8; HEADER];
    pb[0..4].copy_from_slice(b"PART");
    set(&mut pb, 4, (HEADER / 4) as u32);
    set(&mut pb, 12, HOST);
    set(&mut pb, 16, NONE);
    set(&mut pb, 20, 1);
    pb[36] = 3;
    pb[37..40].copy_from_slice(b"DH0");
    let env = [16, 128, 0, 1, 1, CYLINDER as u32, 2, 0, 0, RESERVED as u32, cylinders as u32 - 1, 30, 0, 0x1_FE00, 0xFFFF_FFFE, 0, DOS];
    for (i, v) in env.iter().enumerate() {
        set(&mut pb, 128 + 4 * i, *v);
    }
    seal(&mut pb);
    img[BLOCK..BLOCK + HEADER].copy_from_slice(&pb);
    Ok(img)
}

/// Reads an image back and checks its two headers: the ids, the checksums and the cylinders.
pub fn read(img: &[u8]) -> Res<Info> {
    if img.len() < (RESERVED * CYLINDER) * BLOCK || img.len() % (CYLINDER * BLOCK) != 0 {
        return Err("not a whole number of cylinders, or too short for the reserved cylinder".into());
    }
    let rdb = &img[..HEADER];
    if &rdb[0..4] != b"RDSK" || long(rdb, 4) as usize != HEADER / 4 || !sums_to_zero(rdb) {
        return Err("no rigid disk block at block 0, or its checksum is wrong".into());
    }
    let cylinders = long(rdb, 64);
    if long(rdb, 16) as usize != BLOCK || long(rdb, 68) as usize != CYLINDER || long(rdb, 72) != 1 {
        return Err("the rigid disk block does not have 512-byte blocks, 32 sectors and 1 head".into());
    }
    let at = long(rdb, 28) as usize * BLOCK;
    let pb = img.get(at..at + HEADER).ok_or("the partition list is past the end")?;
    if &pb[0..4] != b"PART" || long(pb, 4) as usize != HEADER / 4 || !sums_to_zero(pb) {
        return Err("no partition block at the partition list, or its checksum is wrong".into());
    }
    if long(pb, 16) != NONE {
        return Err("more than one partition, which this image does not make".into());
    }
    let env = |i: usize| long(pb, 128 + 4 * i);
    let (heads, per_track, low, high) = (env(3), env(5), env(9), env(10));
    let first = low * heads * per_track;
    let blocks = (high + 1 - low) * heads * per_track;
    if first as usize != RESERVED * CYLINDER || (first + blocks) as usize * BLOCK != img.len() || cylinders != high + 1 {
        return Err("the partition does not fill the image after its reserved cylinder".into());
    }
    let len = pb[36] as usize;
    Ok(Info { cylinders, first, blocks, dos_type: env(16), name: String::from_utf8_lossy(&pb[37..37 + len.min(31)]).into_owned() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_partition_holds_the_disk_as_a_file() {
        let disk: Vec<u8> = (0..1760 * BLOCK).map(|i| (i * 7 % 251) as u8).collect();
        let vol = ofs::volume("GAME", &[("game.adf", &disk)]).unwrap();
        let img = image(&vol, "GAME").unwrap();
        let info = read(&img).unwrap();
        assert_eq!(info.first, 32);
        assert_eq!(info.blocks as usize * BLOCK, vol.len());
        assert_eq!(info.dos_type, DOS);
        assert_eq!(info.name, "DH0");
        assert_eq!(&img[32 * BLOCK..][..vol.len()], &vol[..]);
        assert_eq!(ofs::files(&img[32 * BLOCK..]).unwrap()["game.adf"], disk);
    }

    #[test]
    fn pads_to_whole_cylinders() {
        let info = read(&image(&vec![9; 1000 * BLOCK], "GAME").unwrap()).unwrap();
        assert_eq!((info.blocks, info.cylinders), (1024, 33));
    }

    #[test]
    fn a_bad_checksum_is_found_in_either_header() {
        let img = image(&[1; BLOCK], "GAME").unwrap();
        for at in [20, BLOCK + 20] {
            let mut bad = img.clone();
            bad[at] ^= 1;
            assert!(read(&bad).is_err(), "a change at {at} went unseen");
        }
    }
}
