//! Programs as files that AmigaDOS loads and starts (`LoadSeg`): the numbers are those of the AmigaDOS manual's chapter on binary files.

use crate::{Res, elf::Program};

const HEADER: u32 = 0x3f3;
const CODE: u32 = 0x3e9;
const ADDRESSES: u32 = 0x3ec;
const END: u32 = 0x3f2;

/// Bytes of a name in `start/launch.s`, its zero included.
const NAME: usize = 32;

/// One piece, whose first byte is the first instruction. What must be zero at the start is in the file as zeros: the system clears it
/// only since version 36, and the code counts on it being right behind the rest.
pub fn file(p: &Program) -> Vec<u8> {
    let longs = (p.image.len() as u32 + p.bss) / 4;
    let mut out: Vec<u8> = [HEADER, 0, 1, 0, 0, longs, CODE, longs].iter().flat_map(|n| n.to_be_bytes()).collect();
    out.extend(&p.image);
    out.resize(out.len() + p.bss as usize, 0);
    if !p.addresses.is_empty() {
        out.extend([ADDRESSES, p.addresses.len() as u32, 0].iter().chain(&p.addresses).chain(&[0]).flat_map(|n| n.to_be_bytes()));
    }
    out.extend(END.to_be_bytes());
    out
}

/// What the user starts, from the code of `start/launch.s`: it loads one of the two programs, by the names of their files.
pub fn launcher(code: &[u8], a500: &str, aga: &str) -> Res<Vec<u8>> {
    let mut image = code.to_vec();
    let at = image.len().checked_sub(2 * NAME).filter(|at| at % 4 == 0 && image[*at..].iter().all(|b| *b == 0));
    let at = at.ok_or("this is not the code of start/launch.s")?;
    for (i, name) in [a500, aga].into_iter().enumerate() {
        if !name.is_ascii() || name.is_empty() || name.len() >= NAME {
            return Err(format!("`{name}` cannot be the name of a program").into());
        }
        image[at + i * NAME..][..name.len()].copy_from_slice(name.as_bytes());
    }
    Ok(file(&Program { image, bss: 0, addresses: vec![] }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Loads a file as AmigaDOS does, to `place`.
    fn load(f: &[u8], place: u32) -> Vec<u8> {
        let long = |i: usize| u32::from_be_bytes(f[i * 4..i * 4 + 4].try_into().unwrap());
        assert_eq!((0..5).map(long).collect::<Vec<_>>(), [HEADER, 0, 1, 0, 0]);
        assert_eq!((long(5), long(6)), (long(7), CODE));
        let n = long(7) as usize;
        let (mut out, mut at) = (f[32..32 + n * 4].to_vec(), 8 + n);
        if long(at) == ADDRESSES {
            let count = long(at + 1) as usize;
            assert_eq!((long(at + 2), long(at + 3 + count)), (0, 0));
            for i in 0..count {
                let a = long(at + 3 + i) as usize;
                let v = u32::from_be_bytes(out[a..a + 4].try_into().unwrap()) + place;
                out[a..a + 4].copy_from_slice(&v.to_be_bytes());
            }
            at += 4 + count;
        }
        assert_eq!((long(at), (at + 1) * 4), (END, f.len()));
        out
    }

    #[test]
    fn a_program_is_loaded_with_its_addresses_corrected_and_zeros_behind() {
        let p = Program { image: vec![0x4e, 0x71, 0, 0, 0, 12, 0, 0], bss: 8, addresses: vec![2] };
        assert_eq!(load(&file(&p), 0x10000), [0x4e, 0x71, 0, 1, 0, 12, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(load(&file(&Program { image: vec![1; 4], bss: 0, addresses: vec![] }), 5), [1; 4]);
    }

    #[test]
    fn the_launcher_has_the_names() {
        let code = [vec![7; 8], vec![0; 2 * NAME]].concat();
        let made = load(&launcher(&code, "game.a500", "game.aga").unwrap(), 0);
        assert_eq!((&made[..8], &made[8..18], &made[40..49]), (&[7; 8][..], &b"game.a500\0"[..], &b"game.aga\0"[..]));
        assert!(launcher(&code, "", "x").is_err() && launcher(&[1; 80], "a", "b").is_err());
    }
}
