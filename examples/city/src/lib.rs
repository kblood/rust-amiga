//! A flight through the city of OpenCityBevy, drawn by the processor with whole numbers only: the options, the
//! camera's path, the test with checksums and the loop for a window. What moves in the city comes from the program.
pub use oc_amiga_render::{city::*, fixed::*, front::*, models, soft::*};
use std::error::Error;
use std::sync::OnceLock;
use std::time::Instant;

/// Text for the options every program with this flight has.
pub const HELP: &str = "  screen      a screen of its own instead of a window
  test        shows nothing, prints a checksum for each picture
  low         sees half as far, for slow machines
  pictures=N  ends after N pictures (test: 12)
  160x120     size of the picture (320x240)
  FILE.oca    the city's file; it is looked for next to the program: city.oca";

pub struct Options {
    pub screen: bool,
    pub test: bool,
    pub low: bool,
    pub pictures: Option<u32>,
    pub size: (i32, i32),
    pub file: String,
}

/// A file that lies next to the program.
pub fn beside(name: &str) -> String {
    if cfg!(target_os = "amigaos") { format!("PROGDIR:{name}") } else { name.into() }
}

/// Reads the arguments. `more` gets those it does not know and says whether they are right.
pub fn options(help: &str, mut more: impl FnMut(&str) -> bool) -> Options {
    let file = beside("city.oca");
    let mut o = Options { screen: false, test: false, low: false, pictures: None, size: (320, 240), file };
    for a in std::env::args().skip(1) {
        let size = a.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)));
        match (&a[..], a.strip_prefix("pictures=").and_then(|n| n.parse().ok()), size) {
            ("screen", ..) => o.screen = true,
            ("test", ..) => o.test = true,
            ("low", ..) => o.low = true,
            (_, Some(n), _) => o.pictures = Some(n),
            (_, _, Some((w, h))) if (64..=1024).contains(&w) && (64..=768).contains(&h) => o.size = (w, h),
            (name, ..) if name.ends_with(".oca") => o.file = a,
            (name, ..) if name != "help" && more(name) => {}
            _ => {
                println!("{help}{HELP}");
                std::process::exit(if a == "help" || a == "?" { 0 } else { 5 });
            }
        }
    }
    o
}

/// The camera's path: x, height, z in centimetres, yaw and pitch in tenths of a degree, night.
pub type Path = &'static [([i32; 5], bool)];
/// Steps from one place of a path to the next.
pub const PARTS: u32 = 64;

/// Down a street, up over the roofs, and along another street at night.
pub const FLIGHT: Path = &[
    ([12000, 320, 25100, 840, 20], false),
    ([21000, 420, 25700, 780, 40], false),
    ([30000, 550, 26200, 480, 80], false),
    ([32200, 900, 25200, -540, -100], false),
    ([20000, 9600, 14000, 420, 220], false),
    ([33600, 1400, 24600, -580, 0], true),
    ([33600, 900, 24600, -580, -60], true),
];

fn eye(path: Path, place: u32) -> Eye {
    let (i, part) = ((place / PARTS) as usize, (place % PARTS) as i32);
    let ((a, night), (b, then)) = (path[i], path[(i + 1).min(path.len() - 1)]);
    let v: [i32; 5] = std::array::from_fn(|k| a[k] * PARTS as i32 + (b[k] - a[k]) * part);
    let fixed = |v: i32| (v as i64 * 65536 / (100 * PARTS as i64)) as i32;
    let turn = |v: i32| (v as i64 * 65536 / (3600 * PARTS as i64)) as i32 as u16;
    // Day turns into night half-way.
    Eye { at: V3 { x: fixed(v[0]), y: fixed(v[1]), z: fixed(v[2]) }, yaw: turn(v[3]), pitch: turn(v[4]), night: if part * 2 < PARTS as i32 { night } else { then } }
}

pub struct Flight {
    /// The program puts what moves into `city.movers`.
    pub city: City,
    path: Path,
    sines: Sines,
    r: Reciprocals,
    front: Front,
    size: (i32, i32),
    detail: Detail,
}
impl Flight {
    pub fn new(o: &Options, path: Path) -> Result<Flight, Box<dyn Error>> {
        let bytes = std::fs::read(&o.file).map_err(|e| format!("{}: {e}", o.file))?;
        let city = City::read(&bytes).map_err(|e| format!("{}: {e:?}", o.file))?;
        let detail = if o.low { Detail::LOW } else { Detail::FULL };
        Ok(Flight { city, path, sines: Sines::default(), r: Reciprocals::default(), front: Front::default(), size: o.size, detail })
    }
    pub fn eye(&self, place: u32) -> Eye {
        eye(self.path, place)
    }
    /// Number of places on the path.
    pub fn length(&self) -> u32 {
        (self.path.len() as u32 - 1) * PARTS
    }
    fn look(&mut self, place: u32) -> (View, Work) {
        let mut view = View::new(self.eye(place), self.size.0, self.size.1, &self.sines, &self.r);
        view.detail = self.detail;
        let mut work = Work::default();
        self.front.look(&self.city, &view, &mut work);
        (view, work)
    }
    pub fn draw(&mut self, soft: &mut Soft, place: u32) -> &Look {
        let (view, work) = self.look(place);
        soft.work = work;
        soft.draw(&self.city, &view, &self.front, &self.r, &self.sines);
        &self.city.looks[view.eye.night as usize]
    }
}

/// FNV-1a over the pixels, one after the other.
fn checksum(pixels: impl Iterator<Item = u32>) -> u32 {
    pixels.fold(0x811C_9DC5, |s, p| (s ^ p).wrapping_mul(0x0100_0193))
}

fn micros() -> u32 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_micros() as u32
}

/// Draws `count` places of the flight without showing them. `step` gets the flight, the picture's number and the place,
/// and does what the program does before each picture.
pub fn test(flight: &mut Flight, count: u32, mut step: impl FnMut(&mut Flight, u32, u32)) {
    let (w, h) = flight.size;
    let mut soft = Soft::new(w, h);
    soft.clock = Some(micros);
    let (mut sum, mut all) = (0u32, 0);
    println!("picture  checksum  triangles  step ms     ms  turning  filling");
    for n in 0..count {
        let place = n * flight.length() / count;
        let t = micros();
        step(flight, n, place);
        let step = micros().wrapping_sub(t) / 1000;
        let t = micros();
        flight.draw(&mut soft, place);
        let ms = micros().wrapping_sub(t) / 1000;
        let this = checksum(soft.pixels.iter().map(|p| *p as u32));
        sum = sum.rotate_left(1) ^ this;
        all += ms;
        println!("{n:7}  {this:08x}  {:9}  {step:7}  {ms:5}  {:7}  {:7}", soft.work.triangles, soft.spent[0] / 1000, soft.spent[1] / 1000);
        #[cfg(not(target_os = "amigaos"))]
        picture::save(n, flight, &soft, place);
    }
    // One in 16 bits, day.
    let mut soft = Soft::new_16(w, h);
    let paint = Paint::new(&flight.city.looks[0], Format::Rgb565);
    let place = flight.length() / 3;
    step(flight, count, place);
    let (view, _) = flight.look(place);
    soft.draw_16(&paint, &flight.city, &view, &flight.front, &flight.r, &flight.sines);
    let wide = checksum(soft.pixels.iter().map(|p| *p as u32));
    println!("16 bits  {wide:08x}");
    println!("{count} pictures {w}x{h}, {} ms each, checksum {:08x}", all / count.max(1), sum.rotate_left(1) ^ wide);
}

/// With `CITY_PICTURES=folder` a PC writes each picture as a PPM file.
#[cfg(not(target_os = "amigaos"))]
mod picture {
    use super::*;
    pub fn save(n: u32, flight: &Flight, soft: &Soft, place: u32) {
        let Ok(folder) = std::env::var("CITY_PICTURES") else { return };
        let palette = &flight.city.looks[flight.eye(place).night as usize].palette;
        let mut out = format!("P6 {} {} 255\n", soft.width, soft.height).into_bytes();
        out.extend(soft.pixels.iter().flat_map(|p| &palette[*p as usize * 3..][..3]));
        std::fs::write(format!("{folder}/{n:02}.ppm"), out).unwrap();
    }
}

/// Shows the flight in a window or on a screen, until Escape or the close gadget. `step` as in [`test`].
#[cfg(target_os = "amigaos")]
pub fn fly(flight: &mut Flight, o: &Options, title: &str, mut step: impl FnMut(&mut Flight, u32, u32)) -> Result<(), Box<dyn Error>> {
    use amiga::display::{Display, Event, key};
    let (w, h) = (o.size.0 as usize, o.size.1 as usize);
    let mut d = if o.screen { Display::screen(title, w, h)? } else { Display::window(title, w, h)? };
    if o.screen {
        d.hide_pointer(true);
    }
    let mut soft = Soft::new(o.size.0, o.size.1);
    let (start, mut n) = (Instant::now(), 0);
    'fly: while o.pictures.is_none_or(|p| n < p) {
        while let Some(e) = d.event() {
            if matches!(e, Event::Close | Event::Key { code: key::ESCAPE, down: true, .. }) {
                break 'fly;
            }
        }
        // A place takes a tenth of a second however fast the machine is; with a number of pictures it is even.
        let place = match o.pictures {
            Some(p) => (n as u64 * flight.length() as u64 / p as u64) as u32,
            None => (start.elapsed().as_millis() / 100) as u32 % flight.length(),
        };
        step(flight, n, place);
        let look = flight.draw(&mut soft, place);
        d.show_indexed(&soft.pixels, &look.palette);
        n += 1;
    }
    let t = start.elapsed().as_secs_f32();
    let depth = d.depth();
    drop(d);
    println!("{n} pictures {w}x{h} at {depth} bits in {t:.1} s, {:.1} each second", n as f32 / t.max(0.001));
    Ok(())
}
#[cfg(not(target_os = "amigaos"))]
pub fn fly(_: &mut Flight, _: &Options, _: &str, _: impl FnMut(&mut Flight, u32, u32)) -> Result<(), Box<dyn Error>> {
    Err("there is a window only on an Amiga; try the option `test`".into())
}
