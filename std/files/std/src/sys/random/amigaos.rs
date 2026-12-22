/// AmigaOS has no source of randomness. This mixes the clock, which differs from run to run.
/// Good enough against accidental collisions in hash maps, useless for cryptography.
pub fn fill_bytes(bytes: &mut [u8]) {
    use crate::sync::atomic::{AtomicU64, Ordering};
    use crate::sys::pal::rt::clock;
    static STATE: AtomicU64 = AtomicU64::new(0);
    let (secs, micros) = clock::system_time();
    let time = clock::eclock().0 ^ (secs as u64) << 32 ^ (micros as u64) << 12;
    let mut state = STATE.load(Ordering::Relaxed) ^ time ^ (&raw const time as usize as u64) << 40;
    for chunk in bytes.chunks_mut(8) {
        // splitmix64
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        chunk.copy_from_slice(&(z ^ (z >> 31)).to_ne_bytes()[..chunk.len()]);
    }
    STATE.store(state, Ordering::Relaxed);
}

/// The crate `getrandom` calls this where it does not know the system (`getrandom_backend="custom"`,
/// which `cargo amiga` sets). Weak, so that a program can bring something better.
#[linkage = "weak"]
#[unsafe(no_mangle)]
unsafe extern "Rust" fn __getrandom_v03_custom(dest: *mut u8, len: usize) -> Result<(), crate::num::NonZero<u32>> {
    // SAFETY: `dest` has room for `len` bytes. They may never have been written, so that comes first.
    fill_bytes(unsafe {
        dest.write_bytes(0, len);
        crate::slice::from_raw_parts_mut(dest, len)
    });
    Ok(())
}
