//! A window or a whole screen to draw pictures in, and the keyboard, mouse and joypad.
//!
//! ```ignore
//! let mut d = Display::window("Hello", 320, 200)?;       // or Display::screen("Hello", 640, 480)
//! let mut picture = vec![0u32; d.width() * d.height()];  // 0x00RRGGBB
//! 'run: loop {
//!     while let Some(e) = d.event() {
//!         if let Event::Close | Event::Key { code: key::ESCAPE, .. } = e { break 'run }
//!     }
//!     // draw into picture
//!     d.show(&picture);
//! }
//! ```
//!
//! On a graphics card (cybergraphics.library, which CyberGraphX and Picasso96 both offer) the
//! picture is shown in true colour. On the machine's own graphics (AGA, ECS) it is dithered to the
//! colours there are. Needs AmigaOS 3.1.
use crate::intuition::*;
use crate::rt::os::*;
use crate::rt::own::{amiga_disown, amiga_own};
use alloc::boxed::Box;
use alloc::vec::Vec;
use core::ffi::{CStr, c_void};
use core::fmt;
use core::ptr::{null, null_mut};

mod buffered;
mod planar;
use buffered::Buffered;

/// Elapsed time in the units of the caller's wrapping counter.
#[derive(Clone, Copy, Default)]
pub struct IndexedTiming {
    pub convert: u32,
    pub write: u32,
    pub safe: u32,
    pub swap: u32,
}

/// Why there is no display.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// This library is missing or too old.
    Library(&'static str),
    Screen,
    Window,
    Memory,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Error::Library(name) => write!(f, "needs {name}, version 40 or later"),
            Error::Screen => f.write_str("cannot open a screen"),
            Error::Window => f.write_str("cannot open a window"),
            Error::Memory => f.write_str("not enough memory for a window"),
        }
    }
}
impl core::error::Error for Error {}

/// What the user did. Places are counted from the upper left corner of the picture and may lie
/// outside of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// The close gadget, or Ctrl-C in the shell.
    Close,
    /// `code` names the place on the keyboard, see [`key`]; `text` is what the user's keymap makes of it.
    Key { code: u8, down: bool, repeat: bool, text: Option<char> },
    /// 0 is the left button, 1 the right one, 2 the middle one.
    Button { button: u8, down: bool, x: i16, y: i16 },
    Mouse { x: i16, y: i16 },
    /// How far the mouse went, in place of `Mouse` after [`Display::mouse_steps`].
    MouseStep { x: i16, y: i16 },
    /// The mouse wheel: 1 is up, -1 is down.
    Wheel(i8),
    /// The window has become the active one, or is it no longer.
    Active(bool),
}

/// Codes of keys, the same on every keyboard. Letters lie where they lie on a US one.
#[allow(missing_docs)]
pub mod key {
    pub const ESCAPE: u8 = 0x45;
    pub const SPACE: u8 = 0x40;
    pub const BACKSPACE: u8 = 0x41;
    pub const TAB: u8 = 0x42;
    pub const ENTER: u8 = 0x43;
    pub const RETURN: u8 = 0x44;
    pub const DELETE: u8 = 0x46;
    pub const UP: u8 = 0x4C;
    pub const DOWN: u8 = 0x4D;
    pub const RIGHT: u8 = 0x4E;
    pub const LEFT: u8 = 0x4F;
    /// F1; the others up to F10 follow.
    pub const F1: u8 = 0x50;
    pub const HELP: u8 = 0x5F;
    pub const LEFT_SHIFT: u8 = 0x60;
    pub const RIGHT_SHIFT: u8 = 0x61;
    pub const CAPS_LOCK: u8 = 0x62;
    pub const CONTROL: u8 = 0x63;
    pub const LEFT_ALT: u8 = 0x64;
    pub const RIGHT_ALT: u8 = 0x65;
    pub const LEFT_AMIGA: u8 = 0x66;
    pub const RIGHT_AMIGA: u8 = 0x67;
    pub const NUMBER_1: u8 = 0x01;
    pub const Q: u8 = 0x10;
    pub const W: u8 = 0x11;
    pub const E: u8 = 0x12;
    pub const R: u8 = 0x13;
    pub const A: u8 = 0x20;
    pub const S: u8 = 0x21;
    pub const D: u8 = 0x22;
    pub const F: u8 = 0x23;
    pub const Z: u8 = 0x31;
    pub const X: u8 = 0x32;
    pub const C: u8 = 0x33;
}

/// What a joystick or CD32 pad reports; to be tested with `&`.
#[allow(missing_docs)]
pub mod pad {
    pub const RIGHT: u32 = 1;
    pub const LEFT: u32 = 2;
    pub const DOWN: u32 = 4;
    pub const UP: u32 = 8;
    pub const PLAY: u32 = 1 << 17;
    pub const REVERSE: u32 = 1 << 18;
    pub const FORWARD: u32 = 1 << 19;
    pub const GREEN: u32 = 1 << 20;
    pub const YELLOW: u32 = 1 << 21;
    /// The first button of a joystick.
    pub const RED: u32 = 1 << 22;
    pub const BLUE: u32 = 1 << 23;
}

/// How a pixel lies in the memory of the graphics card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum PixelFormat {
    /// One byte: the number of a colour.
    Indexed,
    /// Two bytes, `rrrrrggg gggbbbbb`.
    Rgb16,
    /// The same with the bytes swapped.
    Rgb16Swapped,
    Rgb15,
    Rgb15Swapped,
    /// Four bytes: nothing, red, green, blue.
    Argb32,
    /// Four bytes: blue, green, red, nothing.
    Bgra32,
    Rgba32,
    /// Another one, as cybergraphics.library numbers it.
    Other(u32),
}

/// Open libraries. All of them are closed when this goes.
struct Libraries(Vec<*mut c_void>);
impl Libraries {
    fn open(&mut self, base: &Base, name: &CStr, version: u32) -> bool {
        let library = unsafe { OpenLibrary(name.as_ptr(), version) };
        base.set(library);
        if !library.is_null() {
            self.0.push(library);
        }
        !library.is_null()
    }
}
impl Drop for Libraries {
    fn drop(&mut self) {
        for l in self.0.drain(..).rev() {
            unsafe { CloseLibrary(l) }
        }
    }
}

/// Everything that is open. `Drop` closes it in the right order.
struct Open {
    window: *mut Window,
    screen: *mut Screen,
    buffered: Option<Buffered>,
    /// Where the pens were obtained, and which.
    color_map: *mut c_void,
    pens: Vec<u8>,
    pointer: *mut u8,
    title: Vec<u8>,
    #[allow(dead_code)] // for its Drop, after the rest
    libraries: Libraries,
}
impl Drop for Open {
    fn drop(&mut self) {
        drop(self.buffered.take());
        unsafe {
            for pen in self.pens.drain(..) {
                ReleasePen(self.color_map, pen as u32);
            }
            if !self.window.is_null() {
                if !self.pointer.is_null() {
                    ClearPointer(self.window);
                }
                CloseWindow(self.window);
            }
            if !self.pointer.is_null() {
                FreeMem(self.pointer, POINTER_SIZE);
            }
            // Fails while someone else's window stands on it.
            if !self.screen.is_null() && CloseScreen(self.screen) == 0 {
                core::mem::forget(core::mem::take(&mut self.title));
            }
        }
    }
}
const POINTER_SIZE: u32 = 12;

unsafe extern "C" fn close(open: usize) {
    drop(Box::from_raw(open as *mut Open));
}

/// Tables to turn a colour into the number of a pen: for each place in a pattern of 4 x 4 pixels
/// and each value of red, green and blue what it adds to the number.
struct Dither {
    add: Vec<[[u8; 256]; 3]>,
    /// From that number to the pen; `None` if they are the same.
    pens: Option<[u8; 256]>,
    line: Vec<u8>,
}

/// Order in which the pixels of the pattern change to the brighter colour.
const PATTERN: [u8; 16] = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];

impl Dither {
    /// Number of levels of red, green and blue for this many colours.
    fn levels(colors: usize) -> [usize; 3] {
        match colors {
            216.. => [6, 6, 6],
            64.. => [4, 4, 4],
            27.. => [3, 3, 3],
            12.. => [2, 3, 2],
            _ => [2, 2, 2],
        }
    }
    fn new(levels: [usize; 3], width: usize) -> Self {
        let step = [levels[1] * levels[2], levels[2], 1];
        let add = PATTERN.map(|p| {
            let threshold = p as usize * 16 + 8;
            core::array::from_fn(|c| core::array::from_fn(|v| ((v * (levels[c] - 1) + threshold) / 255 * step[c]) as u8))
        });
        Dither { add: add.into(), pens: None, line: alloc::vec![0; width.next_multiple_of(16)] }
    }
    /// The colours, in the order of their numbers.
    fn colors(levels: [usize; 3]) -> impl Iterator<Item = [u32; 3]> {
        let value = |i: usize, n: usize| (i * 255 / (n - 1)) as u32 * 0x0101_0101;
        let [r, g, b] = levels;
        (0..r * g * b).map(move |i| [value(i / (g * b), r), value(i / b % g, g), value(i % b, b)])
    }
    fn convert(&mut self, y: usize, pixels: &[u32]) {
        let rows: &[[[u8; 256]; 3]] = &self.add[(y & 3) * 4..][..4];
        for (x, (out, p)) in self.line.iter_mut().zip(pixels).enumerate() {
            let t = &rows[x & 3];
            *out = t[0][(p >> 16 & 255) as usize] + t[1][(p >> 8 & 255) as usize] + t[2][(p & 255) as usize];
        }
        if let Some(pens) = &self.pens {
            for out in &mut self.line {
                *out = pens[*out as usize];
            }
        }
    }
}

fn color_table(count: usize, colors: impl Iterator<Item = [u32; 3]>) -> Vec<u32> {
    [(count as u32) << 16].into_iter().chain(colors.flatten()).chain([0]).collect()
}

fn load_colors(screen: &mut Screen, count: usize, colors: impl Iterator<Item = [u32; 3]>) {
    let table = color_table(count, colors);
    unsafe { LoadRGB32(&mut screen.view_port as *mut _ as _, table.as_ptr()) }
}

/// The graphics card's true colour modes (or those of 256 colours) of at least this size, the best
/// one first: how good its colours are (0 is best), its pixels, its number, its depth. `BestCModeIDTagList` is meant for
/// this, but in some systems it finds nothing, in others modes that are too small.
unsafe fn card_modes(width: u32, height: u32, indexed: bool) -> Vec<(u32, u32, u32, u32)> {
    let mut modes = Vec::new();
    let mut mode = INVALID_ID;
    loop {
        mode = NextDisplayInfo(mode);
        if mode == INVALID_ID {
            break;
        }
        if IsCyberModeID(mode) == 0 {
            continue;
        }
        let [w, h, depth] = [CYBRIDATTR_WIDTH, CYBRIDATTR_HEIGHT, CYBRIDATTR_DEPTH].map(|what| GetCyberIDAttr(what, mode));
        // 32 bits for each pixel are named 32 or 24.
        let class = match depth {
            8 if indexed => 0,
            _ if indexed => continue,
            24.. => 0,
            16 => 1,
            15 => 2,
            _ => continue,
        };
        if w >= width && h >= height {
            modes.push((class, w * h, mode, depth));
        }
    }
    modes.sort_unstable();
    modes
}

/// An open window, or a screen of the program's own.
pub struct Display {
    open: *mut Open,
    note: *mut c_void,
    width: usize,
    height: usize,
    left: i16,
    top: i16,
    depth: u32,
    card: bool,
    /// `None` if the screen has more than 256 colours.
    dither: Option<Dither>,
    /// The 256 colours the screen has now, if `show_indexed` has set them.
    palette: Vec<u8>,
    /// A picture of `show_indexed` in true colour.
    true_color: Vec<u32>,
    steps: bool,
}

fn tag(tag: u32, data: u32) -> Tag {
    Tag { tag, data }
}
fn address<T>(p: *const T) -> u32 {
    p as usize as u32
}

impl Display {
    /// Opens a window on the Workbench screen with room for a picture of this size.
    pub fn window(title: &str, width: usize, height: usize) -> Result<Display, Error> {
        let mut open = Self::prepare(title)?;
        unsafe {
            let public = LockPubScreen(null());
            if public.is_null() {
                return Err(Error::Screen);
            }
            let flags = WFLG_DRAGBAR | WFLG_DEPTHGADGET | WFLG_CLOSEGADGET;
            let place = [tag(WA_PubScreen, address(public)), tag(WA_Title, address(open.title.as_ptr()))];
            open.window = Self::open_window(flags, width, height, place);
            open.color_map = (*public).view_port.color_map;
            UnlockPubScreen(null(), public);
        }
        Self::finish(open, width, height, false)
    }

    /// Opens a screen of the program's own, on a graphics card if there is one. It may be larger
    /// than asked for; the picture is then in its middle.
    pub fn screen(title: &str, width: usize, height: usize) -> Result<Display, Error> {
        Self::any_screen(title, width, height, false)
    }

    /// The same for pictures of one byte for each pixel, see [`show_indexed`](Display::show_indexed):
    /// a screen of 256 colours if there is one, as that is the fastest.
    pub fn screen_indexed(title: &str, width: usize, height: usize) -> Result<Display, Error> {
        Self::any_screen(title, width, height, true)
    }

    fn any_screen(title: &str, width: usize, height: usize, indexed: bool) -> Result<Display, Error> {
        let mut open = Self::prepare(title)?;
        let (w, h) = (width as u32, height as u32);
        unsafe {
            if !CYBERGRAPHICS.get().is_null() {
                let first = if indexed { card_modes(w, h, true) } else { Vec::new() };
                for (_, _, mode, depth) in first.into_iter().chain(card_modes(w, h, false)) {
                    open.open_screen(mode, depth, w, h);
                    if !open.screen.is_null() {
                        break;
                    }
                }
            }
            for depth in [8, 6, 5, 4, 3] {
                if !open.screen.is_null() {
                    break;
                }
                let wish = [tag(BIDTAG_NominalWidth, w), tag(BIDTAG_NominalHeight, h), tag(BIDTAG_Depth, depth), TAG_END];
                let mode = BestModeIDA(wish.as_ptr());
                if mode != INVALID_ID {
                    open.open_screen(mode, depth, w, h);
                }
            }
            if open.screen.is_null() {
                return Err(Error::Screen);
            }
            let screen = &*open.screen;
            open.window = Self::open_window(
                WFLG_BACKDROP | WFLG_BORDERLESS,
                screen.width as usize,
                screen.height as usize,
                [tag(WA_CustomScreen, address(open.screen)), tag(WA_Title, 0)],
            );
        }
        Self::finish(open, width, height, indexed)
    }

    fn prepare(title: &str) -> Result<Box<Open>, Error> {
        // AmigaOS writes Latin-1, whose characters have the same numbers in Unicode.
        let latin = |c: char| u8::try_from(c as u32).ok().filter(|c| *c != 0).unwrap_or(b'?');
        let mut open = Box::new(Open {
            window: null_mut(),
            screen: null_mut(),
            buffered: None,
            color_map: null_mut(),
            pens: Vec::new(),
            pointer: null_mut(),
            title: title.chars().map(latin).chain([0]).collect(),
            libraries: Libraries(Vec::new()),
        });
        let l = &mut open.libraries;
        if !l.open(&INTUITION, c"intuition.library", 39) {
            return Err(Error::Library("intuition.library"));
        }
        if !l.open(&GRAPHICS, c"graphics.library", 40) {
            return Err(Error::Library("graphics.library"));
        }
        // It is a pity but no fault if these are missing.
        l.open(&CYBERGRAPHICS, c"cybergraphics.library", 40);
        l.open(&KEYMAP, c"keymap.library", 37);
        l.open(&LOWLEVEL, c"lowlevel.library", 40);
        Ok(open)
    }

    unsafe fn open_window(flags: u32, width: usize, height: usize, place: [Tag; 2]) -> *mut Window {
        let events = IDCMP_CLOSEWINDOW | IDCMP_RAWKEY | IDCMP_MOUSEBUTTONS | IDCMP_MOUSEMOVE | IDCMP_ACTIVEWINDOW | IDCMP_INACTIVEWINDOW;
        let tags = [
            place[0],
            place[1],
            tag(WA_InnerWidth, width as u32),
            tag(WA_InnerHeight, height as u32),
            tag(WA_IDCMP, events),
            tag(WA_Flags, flags | WFLG_ACTIVATE | WFLG_RMBTRAP | WFLG_REPORTMOUSE | WFLG_NOCAREREFRESH),
            TAG_END,
        ];
        OpenWindowTagList(null_mut(), tags.as_ptr())
    }

    fn finish(mut open: Box<Open>, width: usize, height: usize, indexed: bool) -> Result<Display, Error> {
        unsafe {
            let Some(window) = open.window.as_ref() else { return Err(Error::Window) };
            let screen = &mut *window.screen;
            let map = screen.raster.bitmap;
            let card = !CYBERGRAPHICS.get().is_null() && GetCyberMapAttr(map, CYBRMATTR_ISCYBERGFX) != 0;
            let depth = if card { GetCyberMapAttr(map, CYBRMATTR_DEPTH) } else { GetBitMapAttr(map, BMA_DEPTH) };
            let mut dither = None;
            if depth <= 8 {
                let colors = 1usize << depth;
                if open.screen.is_null() {
                    // The colours of the Workbench belong to the user: take the best there are.
                    let levels = if colors >= 64 { [4, 4, 4] } else { [3, 3, 3] };
                    let mut d = Dither::new(levels, width);
                    let mut pens = [0; 256];
                    for (i, [r, g, b]) in Dither::colors(levels).enumerate() {
                        let pen = ObtainBestPenA(open.color_map, r, g, b, [TAG_END].as_ptr());
                        if pen >= 0 {
                            pens[i] = pen as u8;
                            open.pens.push(pen as u8);
                        }
                    }
                    d.pens = Some(pens);
                    dither = Some(d);
                } else {
                    let levels = Dither::levels(colors);
                    let count = levels.iter().product::<usize>();
                    load_colors(screen, count, Dither::colors(levels));
                    dither = Some(Dither::new(levels, width));
                }
            }
            let (mut left, mut top) = (window.border_left as i16, window.border_top as i16);
            if !open.screen.is_null() {
                left = (window.width - width as i16).max(0) / 2;
                top = (window.height - height as i16).max(0) / 2;
            }
            if indexed && !card && depth == 8 && left >= 0 && top >= 0 {
                open.buffered = Buffered::new(open.screen, left as usize, top as usize, width, height);
            }
            let open = Box::into_raw(open);
            let note = amiga_own(close, open as usize);
            if note.is_null() {
                close(open as usize);
                return Err(Error::Memory);
            }
            Ok(Display { open, note, width, height, left, top, depth, card, dither, palette: Vec::new(), true_color: Vec::new(), steps: false })
        }
    }

    pub fn width(&self) -> usize {
        self.width
    }
    pub fn height(&self) -> usize {
        self.height
    }
    /// Whether the picture goes to a graphics card and not to the machine's own graphics.
    pub fn on_card(&self) -> bool {
        self.card
    }
    /// Bits of colour for each pixel; up to 8 the picture is dithered.
    pub fn depth(&self) -> u32 {
        self.depth
    }

    fn raster(&self) -> *mut c_void {
        unsafe { (*(*self.open).window).raster as _ }
    }

    /// Shows a picture: one number 0x00RRGGBB for each pixel, line by line.
    ///
    /// # Panics
    /// If there are fewer than `width() * height()` of them.
    pub fn show(&mut self, picture: &[u32]) {
        self.show_lines(picture, 0, self.height)
    }

    /// Shows only `count` lines of the picture from line `first` on, to save time.
    ///
    /// # Panics
    /// If the picture is too small or does not have these lines.
    pub fn show_lines(&mut self, picture: &[u32], first: usize, count: usize) {
        assert!(first + count <= self.height && picture.len() >= self.width * self.height, "picture too small");
        if let Some(buffered) = unsafe { &mut (*self.open).buffered } {
            buffered.wait();
            buffered.invalidate();
        }
        if !self.palette.is_empty() {
            // Back to the colours for dithering; only a screen of 256 colours comes here.
            self.palette.clear();
            let levels = Dither::levels(256);
            load_colors(unsafe { &mut *(*self.open).screen }, levels.iter().product(), Dither::colors(levels));
        }
        let port = self.raster();
        let (w, left, top) = (self.width, self.left as i32, self.top as i32);
        match &mut self.dither {
            None => unsafe {
                let p = picture.as_ptr() as _;
                WritePixelArray(p, 0, first as u32, w as u32 * 4, port, left as u32, top as u32 + first as u32, w as u32, count as u32, RECTFMT_ARGB);
            },
            Some(d) => {
                for (y, line) in picture.chunks_exact(w).enumerate().skip(first).take(count) {
                    d.convert(y, line);
                    let (y, row) = (top + y as i32, d.line.len() as i32);
                    unsafe { WriteChunkyPixels(port, left, y, left + w as i32 - 1, y, d.line.as_ptr(), row) }
                }
            }
        }
    }

    /// Shows a picture of one byte for each pixel; `palette` has red, green and blue for each of the
    /// 256 numbers. On a screen of the program's own with 256 colours it is shown as it is,
    /// elsewhere it is turned into what [`show`](Display::show) takes.
    ///
    /// # Panics
    /// If there are fewer than `width() * height()` pixels or fewer than 768 bytes of palette.
    pub fn show_indexed(&mut self, picture: &[u8], palette: &[u8]) {
        self.show_indexed_inner(picture, palette, None);
    }

    /// Marks rows whose pixels will arrive in identical horizontal pairs.
    /// Clear the range before presenting any frame without those pairs.
    pub fn indexed_doubled_rows(&mut self, rows: core::ops::Range<usize>) {
        if let Some(buffered) = unsafe { &mut (*self.open).buffered } {
            buffered.doubled_rows = rows;
        }
    }

    /// Marks rows that will arrive two by two the same, from the first of the range on. They are
    /// converted once. Clear the range before presenting any frame without those pairs.
    pub fn indexed_paired_rows(&mut self, rows: core::ops::Range<usize>) {
        if let Some(buffered) = unsafe { &mut (*self.open).buffered } {
            buffered.paired_rows = rows;
        }
    }

    /// Break down a buffered AGA presentation using a caller-supplied clock.
    /// Conversion and writing are one step, reported together as `convert`.
    pub fn measure_indexed(&mut self, picture: &[u8], palette: &[u8], clock: fn() -> u32) -> Option<IndexedTiming> {
        self.show_indexed_inner(picture, palette, Some(clock))
    }

    fn show_indexed_inner(&mut self, picture: &[u8], palette: &[u8], clock: Option<fn() -> u32>) -> Option<IndexedTiming> {
        let (w, h) = (self.width, self.height);
        let (picture, palette) = (&picture[..w * h], &palette[..768]);
        let open = unsafe { &mut *self.open };
        let screen = open.screen;
        if self.depth == 8 && self.dither.is_some() && !screen.is_null() {
            let colors = (self.palette != palette).then(|| {
                let color = |c: &[u8]| [c[0], c[1], c[2]].map(|v| v as u32 * 0x0101_0101);
                color_table(256, palette.chunks_exact(3).map(color))
            });
            if let Some(buffered) = &mut open.buffered {
                let (shown, timing) = buffered.show(picture, w, colors.as_deref(), clock);
                if shown && colors.is_some() {
                    self.palette.clear();
                    self.palette.extend_from_slice(palette);
                }
                return timing;
            }
            if let Some(colors) = &colors {
                self.palette.clear();
                self.palette.extend_from_slice(palette);
                unsafe { LoadRGB32((&raw mut (*screen).view_port).cast(), colors.as_ptr()) };
            }
            let (left, top) = (self.left as i32, self.top as i32);
            unsafe { WriteChunkyPixels(self.raster(), left, top, left + w as i32 - 1, top + h as i32 - 1, picture.as_ptr(), w as i32) }
            return None;
        }
        let colors: [u32; 256] =
            core::array::from_fn(|i| (palette[i * 3] as u32) << 16 | (palette[i * 3 + 1] as u32) << 8 | palette[i * 3 + 2] as u32);
        let mut all = core::mem::take(&mut self.true_color);
        all.clear();
        all.extend(picture.iter().map(|p| colors[*p as usize]));
        self.show(&all);
        self.true_color = all;
        None
    }

    /// Lets `draw` write straight into the memory of the graphics card, the fastest way there is:
    /// it gets the lines from the picture's upper left corner on, the number of bytes from one
    /// line to the next, and the format of the pixels. Works only on a screen of the program's
    /// own; `false` if it did not. `draw` must be short and must not print or open anything, as
    /// AmigaOS stands still meanwhile.
    pub fn direct(&mut self, draw: impl FnOnce(&mut [u8], usize, PixelFormat)) -> bool {
        unsafe {
            let screen = (*self.open).screen;
            if screen.is_null() || !self.card {
                return false;
            }
            let (mut base, mut row, mut format, mut height) = (0u32, 0u32, 0u32, 0u32);
            let tags = [
                tag(LBMI_BASEADDRESS, address(&raw mut base)),
                tag(LBMI_BYTESPERROW, address(&raw mut row)),
                tag(LBMI_PIXFMT, address(&raw mut format)),
                tag(LBMI_HEIGHT, address(&raw mut height)),
                TAG_END,
            ];
            let lock = LockBitMapTagList((*screen).raster.bitmap, tags.as_ptr());
            if lock.is_null() {
                return false;
            }
            let (format, bytes) = match format {
                0 => (PixelFormat::Indexed, 1),
                1 => (PixelFormat::Rgb15, 2),
                3 => (PixelFormat::Rgb15Swapped, 2),
                5 => (PixelFormat::Rgb16, 2),
                7 => (PixelFormat::Rgb16Swapped, 2),
                11 => (PixelFormat::Argb32, 4),
                12 => (PixelFormat::Bgra32, 4),
                13 => (PixelFormat::Rgba32, 4),
                n @ (9 | 10) => (PixelFormat::Other(n), 3),
                n => (PixelFormat::Other(n), 2),
            };
            let row = row as usize;
            let start = self.top as usize * row + self.left as usize * bytes;
            let size = (self.height - 1) * row + self.width * bytes;
            let fits = base != 0 && self.top as usize + self.height <= height as usize;
            if fits {
                draw(core::slice::from_raw_parts_mut((base as usize + start) as *mut u8, size), row, format);
            }
            UnLockBitMap(lock);
            fits
        }
    }

    /// Waits until the monitor has finished a picture.
    pub fn wait_frame(&self) {
        unsafe { WaitTOF() }
    }

    pub fn set_title(&mut self, title: &str) {
        let latin = |c: char| u8::try_from(c as u32).ok().filter(|c| *c != 0).unwrap_or(b'?');
        let new: Vec<u8> = title.chars().map(latin).chain([0]).collect();
        unsafe {
            let open = &mut *self.open;
            if open.screen.is_null() {
                SetWindowTitles(open.window, new.as_ptr() as _, usize::MAX as _);
                open.title = new;
            }
        }
    }

    /// Hides the mouse pointer while the window is active, or shows it again.
    pub fn hide_pointer(&mut self, hide: bool) {
        unsafe {
            let open = &mut *self.open;
            if hide && open.pointer.is_null() {
                // An empty image one line high; only chip memory can hold it.
                open.pointer = AllocMem(POINTER_SIZE, MEMF_CHIP | MEMF_CLEAR);
            }
            match hide {
                true if !open.pointer.is_null() => SetPointer(open.window, open.pointer as _, 1, 16, 0, 0),
                _ => ClearPointer(open.window),
            }
        }
    }

    /// Chooses between `Event::Mouse` (places) and `Event::MouseStep` (how far the mouse went,
    /// even if the pointer is at the edge of the screen).
    pub fn mouse_steps(&mut self, steps: bool) {
        self.steps = steps;
        unsafe {
            let window = (*self.open).window;
            let flags = (*window).idcmp & !IDCMP_DELTAMOVE;
            ModifyIDCMP(window, if steps { flags | IDCMP_DELTAMOVE } else { flags });
        }
    }

    /// The next thing the user did, if there is one.
    pub fn event(&mut self) -> Option<Event> {
        unsafe {
            if SetSignal(0, SIGBREAKF_CTRL_C) & SIGBREAKF_CTRL_C != 0 {
                return Some(Event::Close);
            }
            let port = (*(*self.open).window).user_port;
            loop {
                let m = GetMsg(port) as *mut IntuiMessage;
                if m.is_null() {
                    return None;
                }
                let event = self.translate(&*m);
                ReplyMsg(m as _);
                if event.is_some() {
                    return event;
                }
            }
        }
    }

    /// Lets the machine do other things until the user does something.
    pub fn wait_event(&mut self) -> Event {
        loop {
            if let Some(e) = self.event() {
                return e;
            }
            unsafe {
                let port = &*(*(*self.open).window).user_port;
                let break_too = Wait(1 << port.sig_bit | SIGBREAKF_CTRL_C) & SIGBREAKF_CTRL_C;
                if break_too != 0 {
                    return Event::Close;
                }
            }
        }
    }

    unsafe fn translate(&self, m: &IntuiMessage) -> Option<Event> {
        let (x, y) = (m.mouse_x.wrapping_sub(self.left), m.mouse_y.wrapping_sub(self.top));
        let (code, down) = (m.code as u8 & 0x7F, m.code & 0x80 == 0);
        Some(match m.class {
            IDCMP_CLOSEWINDOW => Event::Close,
            IDCMP_ACTIVEWINDOW => Event::Active(true),
            IDCMP_INACTIVEWINDOW => Event::Active(false),
            IDCMP_MOUSEMOVE if self.steps => Event::MouseStep { x: m.mouse_x, y: m.mouse_y },
            IDCMP_MOUSEMOVE => Event::Mouse { x, y },
            IDCMP_MOUSEBUTTONS => match code {
                0x68..=0x6A => Event::Button { button: code - 0x68, down, x, y },
                _ => return None,
            },
            IDCMP_RAWKEY => match (code, down) {
                (0x7A, true) => Event::Wheel(1),
                (0x7B, true) => Event::Wheel(-1),
                (0x78.., _) => return None,
                _ => Event::Key { code, down, repeat: m.qualifier & 0x200 != 0, text: if down { Self::text(m) } else { None } },
            },
            _ => return None,
        })
    }

    unsafe fn text(m: &IntuiMessage) -> Option<char> {
        if KEYMAP.get().is_null() {
            return None;
        }
        // The keys pressed before, for accents that need two.
        let before = if m.address.is_null() { 0 } else { *(m.address as *const u32) };
        let event = InputEvent {
            next: null_mut(),
            class: IECLASS_RAWKEY,
            sub_class: 0,
            code: m.code,
            qualifier: m.qualifier,
            address: before,
            seconds: 0,
            micros: 0,
        };
        let mut text = [0u8; 8];
        let n = MapRawKey(&event, text.as_mut_ptr(), text.len() as i32, null_mut());
        (n == 1).then(|| text[0] as char)
    }
}

impl Drop for Display {
    fn drop(&mut self) {
        unsafe {
            amiga_disown(self.note);
            close(self.open as usize);
        }
    }
}

impl Open {
    unsafe fn open_screen(&mut self, mode: u32, depth: u32, width: u32, height: u32) {
        let tags = [
            tag(SA_DisplayID, mode),
            tag(SA_Width, width),
            tag(SA_Height, height),
            tag(SA_Depth, depth),
            tag(SA_Type, CUSTOMSCREEN),
            tag(SA_Title, address(self.title.as_ptr())),
            tag(SA_ShowTitle, 0),
            tag(SA_Quiet, 1),
            TAG_END,
        ];
        self.screen = OpenScreenTagList(null_mut(), tags.as_ptr());
    }
}

/// State of the joystick or CD32 pad in port 0 (where the mouse usually is) or 1, see [`pad`];
/// 0 if there is none. Needs an open [`Display`].
pub fn joypad(port: u32) -> u32 {
    if LOWLEVEL.get().is_null() {
        return 0;
    }
    let state = unsafe { ReadJoyPort(port) };
    // Of a mouse only the kind and its buttons are of interest.
    match state >> 28 {
        1 | 3 => state & 0x00FF_FFFF,
        _ => 0,
    }
}
