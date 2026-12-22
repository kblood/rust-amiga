//! A flight through the city of OpenCityBevy, drawn by the processor with whole numbers only.
//!
//! `city` flies in a window, `city screen` on a screen of its own, until Escape or the close gadget.
//! `city test` draws a few pictures of the same flight without showing them and prints a checksum of
//! each, which is the same on every machine.
use city_flight::*;
use std::error::Error;
use std::time::Instant;

/// Cars that drive along the street of the first half, and people beside it.
fn movers(all: &mut Vec<Mover>, place: u32, paint: &[u8; 4]) {
    all.clear();
    for n in 0..24 {
        let (east, step) = (n % 2 == 0, (n * 1370 + place as i32 * 40) % 30000);
        let x = if east { 10000 + step } else { 40000 - step };
        let kind = [models::CAR, models::CAR, models::VAN, models::TRUCK][n as usize / 2 % 4];
        let yaw = if east { 16384 } else { 49152 };
        all.push(Mover { x: x * 655, z: if east { 25400 } else { 26200 } * 655, y: 0, yaw, kind, material: paint[n as usize % 4], size: [0; 3] });
    }
    for n in 0..16 {
        let kind = if (place as i32 / 4 + n) % 2 == 0 { models::STRIDE } else { models::PERSON };
        all.push(Mover { x: (12000 + n * 1500 + place as i32 * 4) * 655, z: 24700 * 655, y: 0, yaw: 16384, kind, material: paint[n as usize % 4], size: [0; 3] });
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let o = options("options: [screen | test] [low] [pictures=N] [WIDTHxHEIGHT] [CITY FILE]\n", |_| false);
    let t = Instant::now();
    let mut flight = Flight::new(&o, FLIGHT)?;
    println!("city read in {} ms", t.elapsed().as_millis());
    let paint = [[170, 30, 30], [225, 225, 220], [30, 60, 140], [60, 60, 60]].map(|c| flight.city.nearest(c));
    let step = |flight: &mut Flight, _, place| movers(&mut flight.city.movers, place, &paint);
    if o.test {
        test(&mut flight, o.pictures.unwrap_or(12), step);
        return Ok(());
    }
    fly(&mut flight, &o, "City", step)
}
