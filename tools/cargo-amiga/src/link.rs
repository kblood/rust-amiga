//! Joins ELF objects and writes an AmigaOS hunk executable.
//!
//! Sections go to hunks by kind: code, data (with read-only data), bss, and data and bss in chip
//! memory for sections whose name contains `chip`. Sections nothing refers to are left out.
use crate::elf::*;
use std::collections::HashMap;
use std::fmt::Write;
use std::rc::Rc;

const NAMES: [&str; 5] = ["code", "data", "bss", "chip data", "chip bss"];
const CODE: usize = 0;
const CHIP: u32 = 0x4000_0000;

#[derive(Clone, Copy, PartialEq)]
enum Addr {
    /// Hunk and offset in it.
    At(usize, u32),
    Abs(u32),
}

pub struct Output {
    pub file: Vec<u8>,
    pub map: String,
    pub sizes: [u32; 5],
}

/// Called by AmigaOS with the length of the command line in D0 and its address in A0; hands both
/// to a C function `int entry(length, address)`.
fn stub(entry: u32) -> Vec<u8> {
    let mut s = vec![0x2f, 0x08, 0x2f, 0x00, 0x4e, 0xb9];
    s.extend(entry.to_be_bytes());
    s.extend([0x50, 0x8f, 0x4e, 0x75]);
    s
}
const STUB_RELOC: u32 = 6;

fn hunk_of(s: &Section) -> usize {
    match (s.name.contains("chip"), s.bss, s.code) {
        (true, true, _) => 4,
        (true, ..) => 3,
        (_, true, _) => 2,
        (_, _, true) => CODE,
        _ => 1,
    }
}

pub fn link(objects: Vec<Object>, archives: Vec<Object>, entry: &str, symbols: bool) -> Result<Output, String> {
    let mut objects = objects;
    let mut defs: HashMap<Rc<str>, (usize, usize)> = HashMap::new();
    let mut spare: Vec<Option<Object>> = archives.into_iter().map(Some).collect();
    let mut seen = 0;
    loop {
        while seen < objects.len() {
            for (i, s) in objects[seen].symbols.iter().enumerate() {
                if !s.global || s.place == Place::Undefined {
                    continue;
                }
                if let Some(&(o, j)) = defs.get(&s.name) {
                    let old = &objects[o].symbols[j];
                    let strong = |s: &Symbol| !s.weak && s.place != Place::Common;
                    if strong(old) && strong(s) {
                        return Err(format!("{} is defined in {} and in {}", s.name, objects[o].name, objects[seen].name));
                    }
                    if strong(old) || !strong(s) {
                        continue;
                    }
                }
                defs.insert(s.name.clone(), (seen, i));
            }
            seen += 1;
        }
        // Take archive members that define something still missing.
        let missing: std::collections::HashSet<Rc<str>> = objects
            .iter()
            .flat_map(|o| &o.symbols)
            .filter(|s| s.global && !s.weak && s.place == Place::Undefined && !defs.contains_key(&s.name))
            .map(|s| s.name.clone())
            .collect();
        let found = spare.iter_mut().find(|o| {
            o.as_ref().is_some_and(|o| {
                o.symbols.iter().any(|s| s.global && s.place != Place::Undefined && missing.contains(&s.name))
            })
        });
        match found.and_then(|o| o.take()) {
            Some(o) => objects.push(o),
            None => break,
        }
    }

    // What the program can reach, from the entry point on.
    let &(eo, es) = defs.get(entry).ok_or(format!("the entry point `{entry}` is missing"))?;
    let resolve = |o: usize, s: usize| -> Option<(usize, usize)> {
        let sym = &objects[o].symbols[s];
        if sym.global { defs.get(&sym.name).copied() } else { Some((o, s)) }
    };
    let mut live: Vec<Vec<bool>> = objects.iter().map(|o| vec![false; o.sections.len()]).collect();
    let mut todo = vec![];
    let place = |(o, s): (usize, usize)| match objects[o].symbols[s].place {
        Place::Section(n) => Some((o, n)),
        _ => None,
    };
    todo.extend(place((eo, es)));
    for (o, obj) in objects.iter().enumerate() {
        todo.extend(obj.sections.iter().enumerate().filter(|(_, s)| s.alloc && s.retain).map(|(n, _)| (o, n)));
    }
    // Name, and the first section that wants it.
    let mut undefined: Vec<(String, String)> = vec![];
    while let Some((o, n)) = todo.pop() {
        if std::mem::replace(&mut live[o][n], true) {
            continue;
        }
        for r in &objects[o].sections[n].relocs {
            match resolve(o, r.sym) {
                Some(t) => todo.extend(place(t)),
                None => {
                    let s = &objects[o].symbols[r.sym];
                    if !s.weak && !undefined.iter().any(|u| *u.0 == *s.name) {
                        undefined.push((s.name.to_string(), objects[o].sections[n].name.to_string()));
                    }
                }
            }
        }
    }
    if !undefined.is_empty() {
        undefined.sort();
        let list: Vec<String> = undefined
            .iter()
            .map(|(name, by)| {
                let by = [".text.ir2c.f_", ".text.ir2c.", ".text.", ".rodata.", ".data."].iter().find_map(|p| by.strip_prefix(p)).unwrap_or(by);
                format!("  {name}, wanted by {by}")
            })
            .collect();
        return Err(format!(
            "undefined symbols: these functions are nowhere in the program\n{}\n\
             Mostly they belong to a C library or to another system, which a crate expects. `cargo amiga doctor` looks for such crates;\n\
             a function of your own in assembly or C must be linked as an m68k ELF object.",
            list.join("\n")
        ));
    }

    // Layout.
    let mut data: [Vec<u8>; 5] = Default::default();
    let mut sizes = [0u32; 5];
    data[CODE] = stub(0);
    sizes[CODE] = data[CODE].len() as u32;
    let mut at: HashMap<(usize, usize), (usize, u32)> = HashMap::new();
    let mut commons: HashMap<(usize, usize), u32> = HashMap::new();
    for (o, obj) in objects.iter().enumerate() {
        for (n, s) in obj.sections.iter().enumerate() {
            if !live[o][n] || !s.alloc {
                continue;
            }
            let h = hunk_of(s);
            // AmigaOS loads hunks at addresses that are multiples of 8, not more.
            sizes[h] = sizes[h].next_multiple_of(s.align.max(4));
            at.insert((o, n), (h, sizes[h]));
            sizes[h] += s.size;
            if !s.bss {
                data[h].resize((sizes[h] - s.size) as usize, 0);
                data[h].extend_from_slice(&s.data);
            }
        }
        for (i, s) in obj.symbols.iter().enumerate() {
            if s.place == Place::Common && defs.get(&s.name) == Some(&(o, i)) {
                sizes[2] = sizes[2].next_multiple_of(s.value.max(4));
                commons.insert((o, i), sizes[2]);
                sizes[2] += s.size;
            }
        }
    }
    for h in 0..5 {
        sizes[h] = sizes[h].next_multiple_of(4);
        if !data[h].is_empty() {
            data[h].resize(sizes[h] as usize, 0);
        }
    }
    let address = |o: usize, s: usize| -> Addr {
        let Some((o, s)) = resolve(o, s) else { return Addr::Abs(0) };
        let sym = &objects[o].symbols[s];
        match sym.place {
            Place::Section(n) => {
                at.get(&(o, n)).map_or(Addr::Abs(0), |(h, off)| Addr::At(*h, off.wrapping_add(sym.value)))
            }
            Place::Common => Addr::At(2, commons[&(o, s)]),
            Place::Absolute => Addr::Abs(sym.value),
            Place::Undefined => Addr::Abs(0),
        }
    };

    // Relocations: absolute ones are left to AmigaOS, relative ones are done here.
    let mut relocs: [[Vec<u32>; 5]; 5] = Default::default();
    for (&(o, n), &(h, off)) in &at {
        let obj = &objects[o];
        for r in &obj.sections[n].relocs {
            let sym = &obj.symbols[r.sym];
            let fail = |why: &str| format!("{}: {} at {:#x}: {why} ({})", obj.name, obj.sections[n].name, r.at, sym.name);
            let pos = off + r.at;
            let p = pos as usize;
            let target = address(o, r.sym);
            let width = match r.kind {
                0 => continue,
                R_32 | R_PC32 => 4,
                R_16 | R_PC16 => 2,
                R_8 | R_PC8 => 1,
                k => return Err(fail(&format!("relocation type {k} is not supported"))),
            };
            let value = match (r.kind, target) {
                (R_32, Addr::At(th, to)) => {
                    relocs[h][th].push(pos);
                    to as i64 + r.add as i64
                }
                (R_32 | R_16 | R_8, Addr::Abs(v)) => v as i64 + r.add as i64,
                (R_PC32 | R_PC16 | R_PC8, Addr::At(th, to)) if th == h => to as i64 + r.add as i64 - pos as i64,
                (R_PC32 | R_PC16 | R_PC8, _) => return Err(fail("relative reference to another hunk")),
                _ => return Err(fail("16-bit address of something that AmigaOS places")),
            };
            let limit = 1i64 << (width * 8 - 1);
            if width < 4 && !(-limit..limit).contains(&value) {
                return Err(fail("the distance is too large"));
            }
            data[h][p..p + width].copy_from_slice(&(value as u32).to_be_bytes()[4 - width..]);
        }
    }
    let Addr::At(CODE, start) = address(eo, es) else { return Err("the entry point is not code".into()) };
    let head = stub(start);
    data[CODE][..head.len()].copy_from_slice(&head);
    relocs[CODE][CODE].push(STUB_RELOC);

    // The file.
    let used: Vec<usize> = (0..5).filter(|h| sizes[*h] > 0).collect();
    let number = |h: usize| used.iter().position(|u| *u == h).unwrap() as u32;
    let mut f: Vec<u32> = vec![0x3f3, 0, used.len() as u32, 0, used.len() as u32 - 1];
    f.extend(used.iter().map(|&h| sizes[h] / 4 | if h >= 3 { CHIP } else { 0 }));
    let mut map = String::new();
    let mut by_hunk: Vec<Vec<(u32, u32, &str)>> = vec![vec![]; 5];
    for (o, obj) in objects.iter().enumerate() {
        for (i, s) in obj.symbols.iter().enumerate() {
            if s.is_section || s.name.is_empty() || (s.global && defs.get(&s.name) != Some(&(o, i))) {
                continue;
            }
            if let Addr::At(h, a) = address(o, i) {
                by_hunk[h].push((a, s.size, &s.name));
            }
        }
    }
    for &h in &used {
        f.push([0x3e9, 0x3ea, 0x3eb, 0x3ea, 0x3eb][h]);
        f.push(sizes[h] / 4);
        f.extend(data[h].chunks(4).map(|c| u32::from_be_bytes(c.try_into().unwrap())));
        if relocs[h].iter().any(|r| !r.is_empty()) {
            f.push(0x3ec);
            for th in 0..5 {
                let r = &mut relocs[h][th];
                r.sort_unstable();
                // Old loaders read the count as 16 bits.
                for part in r.chunks(0xfff0) {
                    f.push(part.len() as u32);
                    f.push(number(th));
                    f.extend(part);
                }
            }
            f.push(0);
        }
        by_hunk[h].sort();
        let _ = writeln!(map, "hunk {} ({}), {} bytes", number(h), NAMES[h], sizes[h]);
        for (a, size, n) in &by_hunk[h] {
            let _ = writeln!(map, "  {a:08x} {size:6} {n}");
        }
        if symbols && !by_hunk[h].is_empty() {
            f.push(0x3f0);
            for (a, _, n) in &by_hunk[h] {
                let mut b = n.as_bytes()[..n.len().min(120)].to_vec();
                b.resize(b.len().next_multiple_of(4), 0);
                f.push(b.len() as u32 / 4);
                f.extend(b.chunks(4).map(|c| u32::from_be_bytes(c.try_into().unwrap())));
                f.push(*a);
            }
            f.push(0);
        }
        f.push(0x3f2);
    }
    Ok(Output { file: f.iter().flat_map(|w| w.to_be_bytes()).collect(), map, sizes })
}
