//! The traffic rules of OpenCityBevy without the rest of the game: cars, lanes, lights and queues.
//! `traffic [graph.json] [cars=N] [steps=N] [list]`; without a file a small built-in town.
//! `list` prints each car before and after the first step, to find where two machines differ.
#[cfg(not(target_os = "amigaos"))]
use same_maths as _;
mod town;

use glam::Vec2;
use oc_traffic::graph::Graph;
use oc_traffic::street::Street;
use std::time::Instant;

fn mix(sum: &mut u32, bits: u32) {
    *sum = (sum.rotate_left(5) ^ bits).wrapping_mul(0x9E37_79B1);
}

fn print(street: &Street) {
    for c in &street.cars {
        let bits = [c.at.x, c.at.y, c.forward.x, c.forward.y, c.speed, c.s].map(|x| format!("{:08x}", x.to_bits())).join(" ");
        println!("car {:3} model {} lane {:4}  {bits}  {:.3} {:.3} {:.3} {:.3}", c.id, c.model, c.edge, c.at.x, c.at.y, c.speed, c.s);
    }
}

fn main() -> Result<(), String> {
    let (mut cars, mut steps, mut file, mut list) = (24, 100, None, false);
    for a in std::env::args().skip(1) {
        let number = |t: &str| t.parse::<usize>().map_err(|e| format!("{a}: {e}"));
        match a.split_once('=') {
            Some(("cars", n)) => cars = number(n)?,
            Some(("steps", n)) => steps = number(n)?,
            None if a == "list" => list = true,
            _ => file = Some(a),
        }
    }
    let t = Instant::now();
    let graph = match &file {
        Some(f) => Graph::read(&std::fs::read_to_string(f).map_err(|e| format!("{f}: {e}"))?)?,
        None => town::grid(),
    };
    let mut street = Street::new(graph, &[], 5);
    let centre = if file.is_some() { Vec2::new(-100.0, 60.0) } else { Vec2::ZERO };
    println!("{} lanes, {} lights, read in {} ms", street.graph.edges.len(), street.lights.shown.junctions.len(), t.elapsed().as_millis());
    let t = Instant::now();
    for _ in 0..20 {
        street.populate(centre, cars, cars, &|_| true);
    }
    println!("{} cars placed in {} ms", street.cars.len(), t.elapsed().as_millis());

    if list {
        print(&street);
    }
    let (mut sum, mut driven) = (0, 0.0);
    let (mut all, mut longest) = (0.0, 0.0f64);
    for step in 1..=steps {
        let t = Instant::now();
        street.step(0.1, &[], &[]);
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        (all, longest) = (all + ms, longest.max(ms));
        for c in &street.cars {
            driven += c.speed * 0.1;
            for x in [c.at.x, c.at.y, c.speed, c.s] {
                mix(&mut sum, x.to_bits());
            }
        }
        if list && step == 1 {
            print(&street);
        }
        if step == 1 || step == 10 || step == steps {
            println!("step {step}: driven {driven:.2} m, checksum {sum:08x}");
        }
    }
    println!("{:.1} ms per step, longest {longest:.1} ms", all / steps.max(1) as f64);
    Ok(())
}
