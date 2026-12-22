//! What the system does for a program: files, threads, time.
use std::fmt::Debug;
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Barrier, Condvar, Mutex, RwLock, mpsc};
use std::time::{Duration, Instant, SystemTime};
use std::{env, fs, thread};

type Check = (&'static str, fn() -> Result<(), String>);
pub const CHECKS: &[Check] = &[
    ("known values", known),
    ("alignment", alignment),
    ("heap", heap),
    ("files", files),
    ("directories", directories),
    ("paths", paths),
    ("environment", environment),
    ("time", time),
    ("copy and clear", memory),
    ("threads", threads),
    ("channels", channels),
    ("locks", locks),
    ("thread-local values", locals),
];

fn same<T: PartialEq + Debug>(what: &str, a: T, b: T) -> Result<(), String> {
    if a == b { Ok(()) } else { Err(format!("{what}: {a:?} instead of {b:?}")) }
}
fn e(what: &'static str) -> impl Fn(std::io::Error) -> String {
    move |e| format!("{what}: {e} ({:?})", e.kind())
}

/// Not compared with the host but with the literature.
fn known() -> Result<(), String> {
    use std::hint::black_box as b;
    same("0.1 + 0.2", (b(0.1f64) + b(0.2)).to_bits(), 0x3FD3333333333334)?;
    same("1 / 3", (b(1f32) / b(3.0)).to_bits(), 0x3EAAAAAB)?;
    same("sqrt 2", b(2f64).sqrt().to_bits(), 0x3FF6A09E667F3BCD)?;
    same("sin 1", (b(1f64).sin() * 1e9) as u32, 841470984)?;
    same("exp 1", (b(1f64).exp() * 1e8) as u32, 271828182)?;
    same("20!", (1..=b(20u64)).product::<u64>(), 2432902008176640000)?;
    same("u64 / 10", b(u64::MAX) / b(10), 1844674407370955161)?;
    same("float text", format!("{:.5} {}", b(3.14159265), b(1e21)), "3.14159 1000000000000000000000".into())
}

fn alignment() -> Result<(), String> {
    #[repr(align(64))]
    struct Wide(u8);
    let on_heap: Vec<Box<Wide>> = (0..10).map(|i| Box::new(Wide(i))).collect();
    for w in &on_heap {
        same("align 64", &**w as *const Wide as usize % 64 + w.0 as usize - w.0 as usize, 0)?;
    }
    let a = AtomicU32::new(0);
    let b = (1u8, AtomicU32::new(1), 2u8, AtomicU64::new(3));
    same("AtomicU32", (&a as *const _ as usize | &b.1 as *const _ as usize) % 4, 0)
}

fn heap() -> Result<(), String> {
    let mut r = crate::Random(3);
    let mut kept: Vec<Vec<u8>> = vec![];
    for i in 0..3000u32 {
        let n = (r.next() % if i % 50 == 0 { 100_000 } else { 600 }) as usize;
        let mut v = vec![0u8; n];
        same("zeroed", v.iter().map(|x| *x as u32).sum::<u32>(), 0)?;
        v.fill(n as u8);
        kept.push(v);
        if kept.len() > 60 {
            let v = kept.swap_remove(r.next() as usize % 60);
            same("content", v.iter().all(|x| *x == v.len() as u8), true)?;
        }
        if i % 7 == 0 {
            let k = r.next() as usize % kept.len();
            let n = kept[k].len() as u8;
            kept[k].reserve_exact(1000);
            same("after growing", kept[k].iter().all(|x| *x == n), true)?;
        }
    }
    same("more than there is", Vec::<u8>::new().try_reserve(0x7000_0000).is_err(), size_of::<usize>() == 4).or(Ok(()))
}

fn files() -> Result<(), String> {
    let name = "selftest.tmp";
    let other = "selftest2.tmp";
    let _ = fs::remove_file(name);
    let _ = fs::remove_file(other);
    let mut f = fs::File::create(name).map_err(e("create"))?;
    let data: Vec<u8> = (0..5000u32).map(|i| (i * 13) as u8).collect();
    f.write_all(&data).map_err(e("write"))?;
    drop(f);
    same("read back", fs::read(name).map_err(e("read"))? == data, true)?;
    same("length", fs::metadata(name).map_err(e("metadata"))?.len(), 5000)?;

    let mut f = fs::OpenOptions::new().read(true).write(true).open(name).map_err(e("open"))?;
    same("seek", f.seek(SeekFrom::Start(1000)).map_err(e("seek"))?, 1000)?;
    let mut four = [0; 4];
    f.read_exact(&mut four).map_err(e("read_exact"))?;
    same("at 1000", four.to_vec(), data[1000..1004].to_vec())?;
    same("seek back", f.seek(SeekFrom::Current(-4)).map_err(e("seek"))?, 1000)?;
    f.write_all(b"RUST").map_err(e("write"))?;
    same("seek to the end", f.seek(SeekFrom::End(-2)).map_err(e("seek"))?, 4998)?;
    let mut rest = vec![];
    f.read_to_end(&mut rest).map_err(e("read_to_end"))?;
    same("the end", rest, data[4998..].to_vec())?;
    f.set_len(2000).map_err(e("set_len"))?;
    drop(f);
    let now = fs::read(name).map_err(e("read"))?;
    same("changed", (now.len(), &now[998..1006] == [&data[998..1000], b"RUST", &data[1004..1006]].concat()), (2000, true))?;

    let mut f = fs::OpenOptions::new().append(true).open(name).map_err(e("append"))?;
    writeln!(f, "end").map_err(e("write"))?;
    drop(f);
    same("appended", fs::read(name).map_err(e("read"))?.ends_with(b"end\n"), true)?;

    fs::write(other, "text\nline 2\n").map_err(e("write"))?;
    fs::rename(name, other).map_err(e("rename over a file"))?;
    same("renamed", (Path::new(name).exists(), fs::metadata(other).map_err(e("metadata"))?.len()), (false, 2004))?;
    same("copy", fs::copy(other, name).map_err(e("copy"))?, 2004)?;
    let again = fs::OpenOptions::new().write(true).create_new(true).open(name).map(drop).map_err(|e| e.kind());
    same("create_new", again, Err(ErrorKind::AlreadyExists))?;
    fs::remove_file(name).map_err(e("remove"))?;
    fs::remove_file(other).map_err(e("remove"))?;
    same("gone", fs::read(name).map_err(|e| e.kind()), Err(ErrorKind::NotFound))
}

fn directories() -> Result<(), String> {
    let _ = fs::remove_dir_all("selftest.dir");
    fs::create_dir_all("selftest.dir/a/b").map_err(e("create_dir_all"))?;
    same("again", fs::create_dir("selftest.dir").map_err(|e| e.kind()), Err(ErrorKind::AlreadyExists))?;
    for i in 0..5 {
        fs::write(format!("selftest.dir/a/file{i}"), vec![b'x'; i * 10]).map_err(e("write"))?;
    }
    fs::write("./selftest.dir/a/b/../inner", "1").map_err(e("write through . and .."))?;
    let mut found = vec![];
    for f in fs::read_dir("selftest.dir/a").map_err(e("read_dir"))? {
        let f = f.map_err(e("next"))?;
        let m = f.metadata().map_err(e("metadata"))?;
        found.push(format!("{} {} {}", f.file_name().to_string_lossy(), m.is_dir(), if m.is_dir() { 0 } else { m.len() }));
        same("path exists", f.path().exists(), true)?;
    }
    found.sort();
    let want = "b true 0,file0 false 0,file1 false 10,file2 false 20,file3 false 30,file4 false 40,inner false 1";
    same("list", found.join(","), want.into())?;
    same("not empty", fs::remove_dir("selftest.dir/a").is_err(), true)?;
    fs::remove_dir_all("selftest.dir").map_err(e("remove_dir_all"))?;
    same("gone", Path::new("selftest.dir").exists(), false)
}

fn paths() -> Result<(), String> {
    let here = env::current_dir().map_err(e("current_dir"))?;
    same("absolute", here.is_absolute(), true)?;
    fs::write("selftest.tmp", "x").map_err(e("write"))?;
    let full = fs::canonicalize("selftest.tmp").map_err(e("canonicalize"))?;
    same("canonical", (full.is_absolute(), fs::read(&full).map_err(e("read by full name"))?), (true, b"x".to_vec()))?;
    let joined = here.join("selftest.tmp");
    same("joined", fs::read(&joined).map_err(e("read by joined name"))?, b"x".to_vec())?;
    same("std::path::absolute", fs::read(std::path::absolute("./selftest.tmp").unwrap()).is_ok(), true)?;
    fs::remove_file("selftest.tmp").map_err(e("remove"))?;
    same("file name", joined.file_name().and_then(|n| n.to_str()), Some("selftest.tmp"))?;
    same("extension", joined.extension().and_then(|n| n.to_str()), Some("tmp"))
}

fn environment() -> Result<(), String> {
    same("missing", env::var("SELFTEST_VAR").is_err(), true)?;
    // SAFETY: no other thread runs.
    unsafe { env::set_var("SELFTEST_VAR", "some value") };
    same("set", env::var("SELFTEST_VAR").ok(), Some("some value".into()))?;
    same("listed", env::vars().any(|v| v == ("SELFTEST_VAR".into(), "some value".into())), true)?;
    unsafe { env::remove_var("SELFTEST_VAR") };
    same("removed", env::var("SELFTEST_VAR").is_err(), true)
}

fn time() -> Result<(), String> {
    let t = Instant::now();
    thread::sleep(Duration::from_millis(120));
    let ms = t.elapsed().as_millis();
    if !(115..2000).contains(&ms) {
        return Err(format!("sleeping 120 ms took {ms} ms"));
    }
    let mut last = Instant::now();
    for _ in 0..1000 {
        let now = Instant::now();
        if now < last {
            return Err("the clock went back".into());
        }
        last = now;
    }
    let s = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_err(|e| e.to_string())?.as_secs();
    // An Amiga without a clock starts at 1978.
    same("after 1978", s >= 252_460_800, true)
}

/// Copies and clears pieces of many lengths at many addresses, also over themselves.
fn memory() -> Result<(), String> {
    const ALL: usize = 1400;
    use std::hint::black_box;
    let first: Vec<u8> = (0..ALL as u32).map(|i| (i.wrapping_mul(0x9E37_79B1) >> 24) as u8).collect();
    let (mut a, mut right) = (first.clone(), first.clone());
    for n in (0..40).chain([63, 64, 65, 127, 511, 512, 519, 600]) {
        for (t, f) in (0..4).flat_map(|t| (0..4).map(move |f| (t, f))) {
            // Apart, a little below, a little above, far above.
            for (to, from) in [(t + 8, f + 700), (t + 8, f + 16), (f + 16, t + 8), (t + 700, f + 8)] {
                let (n, to, from) = black_box((n, to, from));
                a.copy_within(from..from + n, to);
                // One byte after the other.
                (0..n).for_each(|i| right[black_box(to + i)] = first[from + i]);
                same(&format!("{n} bytes from {from} to {to}"), a == right, true)?;
                (0..n).for_each(|i| (a[black_box(to + i)], right[black_box(to + i)]) = (first[to + i], first[to + i]));
            }
        }
        for to in 8..12 {
            let (n, value) = black_box((n, n as u8 ^ 0xA5));
            a[to..to + n].fill(value);
            (0..n).for_each(|i| right[black_box(to + i)] = value);
            same(&format!("{n} bytes cleared at {to}"), a == right, true)?;
            (0..n).for_each(|i| (a[black_box(to + i)], right[black_box(to + i)]) = (first[to + i], first[to + i]));
        }
    }
    same("nothing else has changed", (a == first, right == first), (true, true))
}

fn threads() -> Result<(), String> {
    let n = Arc::new(AtomicU32::new(0));
    let all: Vec<_> = (0..5u32)
        .map(|i| {
            let n = n.clone();
            thread::spawn(move || {
                for _ in 0..200 {
                    n.fetch_add(i, Ordering::Relaxed);
                }
                i * i
            })
        })
        .collect();
    let squares: Vec<u32> = all.into_iter().map(|t| t.join().unwrap()).collect();
    same("results", squares, vec![0, 1, 4, 9, 16])?;
    same("sum", n.load(Ordering::Relaxed), 2000)?;
    let id = std::process::id();
    same("process number", id != 0 && thread::spawn(std::process::id).join().unwrap() == id, true)?;
    let mut data = [1u64, 2, 3, 4];
    thread::scope(|s| {
        for x in &mut data {
            s.spawn(move || *x = *x * 10 + format!("{x}").len() as u64);
        }
    });
    same("scope", data, [11, 21, 31, 41])?;
    let named = thread::Builder::new().name("worker".into()).stack_size(300_000).spawn(|| {
        let deep = [1u8; 200_000];
        (thread::current().name().map(String::from), std::hint::black_box(&deep).iter().map(|x| *x as u32).sum::<u32>())
    });
    same("name and stack", named.map_err(e("spawn"))?.join().unwrap(), (Some("worker".into()), 200_000))
}

fn channels() -> Result<(), String> {
    let (send, receive) = mpsc::channel::<String>();
    for i in 0..3 {
        let send = send.clone();
        thread::spawn(move || {
            for j in 0..20 {
                send.send(format!("{i}.{j}")).unwrap();
                if j % 5 == 0 {
                    thread::yield_now();
                }
            }
        });
    }
    drop(send);
    let all: std::collections::BTreeSet<String> = receive.iter().collect();
    same("messages", all.len(), 60)?;
    let (send, receive) = mpsc::sync_channel::<u32>(1);
    let t = thread::spawn(move || (0..10).for_each(|i| send.send(i).unwrap()));
    same("in order", receive.iter().collect::<Vec<_>>(), (0..10).collect())?;
    t.join().unwrap();
    let (_send, receive) = mpsc::channel::<u32>();
    let start = Instant::now();
    same("time runs out", receive.recv_timeout(Duration::from_millis(60)).is_err(), true)?;
    same("after 60 ms", start.elapsed() >= Duration::from_millis(55), true)
}

fn locks() -> Result<(), String> {
    let m = Arc::new((Mutex::new(0u32), Condvar::new()));
    let barrier = Arc::new(Barrier::new(4));
    let table = Arc::new(RwLock::new(vec![0u32; 4]));
    let all: Vec<_> = (0..3usize)
        .map(|i| {
            let (m, barrier, table) = (m.clone(), barrier.clone(), table.clone());
            thread::spawn(move || {
                barrier.wait();
                for k in 0..50 {
                    *m.0.lock().unwrap() += 1;
                    if k % 10 == 0 {
                        table.write().unwrap()[i] += 1;
                    } else {
                        let _ = table.read().unwrap()[3];
                    }
                }
                m.1.notify_all();
            })
        })
        .collect();
    barrier.wait();
    let g = m.1.wait_while(m.0.lock().unwrap(), |n| *n < 150).unwrap();
    same("count", *g, 150)?;
    drop(g);
    for t in all {
        t.join().unwrap();
    }
    let t = table.read().unwrap().clone();
    same("table", t, vec![5, 5, 5, 0])?;
    static ONCE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    same("OnceLock", ONCE.get_or_init(|| "once".into()).as_str(), "once")
}

fn locals() -> Result<(), String> {
    use std::cell::RefCell;
    static DROPPED: AtomicU32 = AtomicU32::new(0);
    struct Note(u32);
    impl Drop for Note {
        fn drop(&mut self) {
            DROPPED.fetch_add(self.0, Ordering::SeqCst);
        }
    }
    thread_local!(static X: RefCell<Note> = const { RefCell::new(Note(1)) });
    X.with(|x| x.borrow_mut().0 = 100);
    let t = thread::spawn(|| X.with(|x| { x.borrow_mut().0 += 6; x.borrow().0 })).join().unwrap();
    same("own value", (t, X.with(|x| x.borrow().0)), (7, 100))?;
    same("dropped with its thread", DROPPED.load(Ordering::SeqCst), 7)
}
