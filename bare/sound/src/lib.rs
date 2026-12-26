//! Sounds and music on the four channels, played in the vertical blank (hook 1 of `amiga_bare::time`). What it plays must lie in
//! chip memory and stay there until [`stop`], or until [`quiet`] says so.
#![no_std]

pub mod player;

#[cfg(target_arch = "m68k")]
pub use machine::*;

#[cfg(target_arch = "m68k")]
mod machine {
    use crate::player::{Chip, Player};
    use amiga_bare::{chips, os, time};
    use amiga_bare_format::sound::{Music, Sound};
    use core::cell::UnsafeCell;

    /// Of the first channel; the others follow, 16 bytes each.
    const AUD0LC: usize = 0x0a0;
    const AUD0LEN: usize = 0x0a4;
    const AUD0PER: usize = 0x0a6;
    const AUD0VOL: usize = 0x0a8;
    const ADKCON: usize = 0x09e;
    const SET: u16 = 0x8000;

    struct Paula;

    impl Chip for Paula {
        fn off(&mut self, channels: u16) {
            chips::set(chips::DMACON, channels);
        }
        fn on(&mut self, channels: u16) {
            chips::set(chips::DMACON, SET | channels);
        }
        fn samples(&mut self, channel: usize, samples: &'static [u8]) {
            chips::set_long(AUD0LC + channel * 16, chips::address(samples.as_ptr()));
            chips::set(AUD0LEN + channel * 16, (samples.len() / 2) as u16);
        }
        fn period(&mut self, channel: usize, period: u16) {
            chips::set(AUD0PER + channel * 16, period);
        }
        fn volume(&mut self, channel: usize, volume: u16) {
            chips::set(AUD0VOL + channel * 16, volume);
        }
    }

    struct Shared(UnsafeCell<Player>);
    // SAFETY: the vertical blank has it for itself, everybody else goes through `with`.
    unsafe impl Sync for Shared {}
    static PLAYER: Shared = Shared(UnsafeCell::new(Player::new()));

    /// While no interrupt can come between.
    fn with<T>(f: impl FnOnce(&mut Player) -> T) -> T {
        unsafe {
            os::Disable();
            let r = f(&mut *PLAYER.0.get());
            os::Enable();
            r
        }
    }

    /// Silence, and the hook of the vertical blank.
    pub fn start() {
        // No channel changes another one, as somebody before us may have left it.
        chips::set(ADKCON, 0x00ff);
        stop();
        // SAFETY: only here, in the interrupt.
        time::hook(1, || unsafe { (*PLAYER.0.get()).tick(&mut Paula) });
    }
    /// On channel 3, or on 2 while 3 is busy.
    pub fn play(sound: Sound<'static>) {
        with(|p| p.play(sound));
    }
    /// The old piece fades out, then this one comes; each takes 1.3 seconds. The one that is heard goes on if it is asked for again.
    pub fn music(piece: Option<Music<'static>>) {
        with(|p| p.music(piece));
    }
    /// What the player set in the menu. Music goes on unheard.
    pub fn allow(sounds: bool, music: bool) {
        with(|p| p.allow(sounds, music));
    }
    /// Nothing is read any more: the piece has faded out and the last sound has ended.
    pub fn quiet() -> bool {
        with(|p| p.quiet())
    }
    /// Nothing is heard any more and nothing is read: before memory is given back.
    pub fn stop() {
        with(|p| p.stop(&mut Paula));
    }
}
