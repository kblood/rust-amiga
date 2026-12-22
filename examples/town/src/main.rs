//! A step of a real game: Bevy's entities and systems, the traffic rules and the renderer of OpenCityBevy in one
//! program. Cars drive by the rules of the road through the drawn city, while the camera flies along its path.
//!
//! `town` in a window, `town screen` on a screen of its own; `town test` prints checksums, the same on every machine.
//! Needs `city.oca` and `lanes.json` beside it; `cut-lanes.py` made the latter from the game's own file.
use bevy_ecs::prelude::*;
use city_flight::*;
use glam::Vec2;
use oc_traffic::fleet::{MODELS, PAINTS};
use oc_traffic::graph::Graph;
use oc_traffic::street::Street;
#[cfg(not(target_os = "amigaos"))]
use same_maths as _;
use std::error::Error;
use std::f32::consts::TAU;
use std::time::Instant;

/// Seconds in a step of the game.
const STEP: f32 = 0.1;

/// Behind the cars along a street, then round the junction at its end, at last by night.
const ROUND: Path = &[
    ([13000, 700, 25270, 900, 100], false),
    ([19500, 700, 25270, 900, 100], false),
    ([26500, 900, 25270, 900, 180], false),
    ([28300, 1600, 23500, 480, 300], false),
    ([28300, 1600, 27000, 1300, 300], false),
    ([32300, 1600, 27000, 2300, 300], true),
    ([32300, 1100, 23600, 3100, 200], true),
];

#[derive(Component)]
struct Place {
    at: Vec2,
    forward: Vec2,
}
/// The number the traffic rules know this car by.
#[derive(Component)]
struct Driver(u32);
/// Walks up and down between two places, this fast.
#[derive(Component)]
struct Walker {
    ends: [Vec2; 2],
    speed: f32,
}
#[derive(Component, Clone, Copy)]
struct Shown {
    kind: u8,
    material: u8,
}

#[derive(Resource)]
struct Town {
    street: Street,
    /// Cars there should be round the camera.
    want: usize,
    new: Vec<u32>,
}
#[derive(Resource)]
struct Camera {
    at: Vec2,
    ahead: Vec2,
}
#[derive(Resource)]
struct Paints(Vec<u8>);
#[derive(Resource, Default)]
struct Steps(u32);
#[derive(Resource, Default)]
struct Movers(Vec<Mover>);

/// Cars come and go where nobody looks.
fn come_and_go(mut town: ResMut<Town>, camera: Res<Camera>, steps: Res<Steps>) {
    let Town { street, want, new } = &mut *town;
    new.clear();
    let hidden = |p: Vec2| steps.0 == 0 || (p - camera.at).dot(camera.ahead) < 0.0;
    if steps.0 % 10 == 0 {
        for id in street.surplus(camera.at, &hidden) {
            street.take(id);
        }
    }
    if street.cars.len() < *want && steps.0 % 5 == 0 {
        // The first step fills the streets, the others add a few cars.
        let most = if steps.0 == 0 { *want } else { 3 };
        *new = street.populate(camera.at, *want, most, &hidden);
    }
}
fn drive(mut town: ResMut<Town>, mut steps: ResMut<Steps>) {
    town.street.step(STEP, &[], &[]);
    steps.0 += 1;
}
fn follow(mut commands: Commands, town: Res<Town>, paints: Res<Paints>, mut cars: Query<(Entity, &Driver, &mut Place)>) {
    for (entity, driver, mut place) in &mut cars {
        match town.street.car(driver.0) {
            Some(c) => *place = Place { at: c.at, forward: c.forward },
            None => commands.entity(entity).despawn(),
        }
    }
    for c in town.new.iter().filter_map(|id| town.street.car(*id)) {
        let kind = match MODELS[c.model].id {
            "halden_suv" => models::VAN,
            "tolvan_box" => models::TRUCK,
            _ => models::CAR,
        };
        let material = paints.0[c.id as usize % paints.0.len()];
        commands.spawn((Driver(c.id), Place { at: c.at, forward: c.forward }, Shown { kind, material }));
    }
}
fn walk(mut people: Query<(&mut Place, &mut Walker)>) {
    for (mut place, mut w) in &mut people {
        if (w.ends[1] - place.at).dot(place.forward) <= 0.0 {
            w.ends.reverse();
            place.forward = (w.ends[1] - w.ends[0]).normalize();
        }
        let way = place.forward * w.speed * STEP;
        place.at += way;
    }
}
/// The only place where a float becomes a whole number.
fn gather(mut movers: ResMut<Movers>, all: Query<(Entity, &Place, &Shown, Has<Walker>)>, steps: Res<Steps>) {
    let fixed = |v: f32| (v * 65536.0) as i32;
    movers.0.clear();
    for (entity, p, shown, walks) in &all {
        let stride = walks && (steps.0 / 4 + entity.index_u32()) % 2 == 0;
        let yaw = (p.forward.x.atan2(p.forward.y) * (65536.0 / TAU)) as i32 as u16;
        let kind = if stride { models::STRIDE } else { shown.kind };
        movers.0.push(Mover { x: fixed(p.at.x), z: fixed(p.at.y), y: 0, yaw, kind, material: shown.material, size: [0; 3] });
    }
}

struct Game {
    world: World,
    schedule: Schedule,
}
impl Game {
    fn new(graph: Graph, city: &City, want: usize) -> Game {
        let mut world = World::new();
        world.insert_resource(Town { street: Street::new(graph, &[], 5), want, new: vec![] });
        world.insert_resource(Camera { at: Vec2::ZERO, ahead: Vec2::Y });
        let paints: Vec<u8> = PAINTS.iter().map(|c| city.nearest([(c >> 16) as u8, (c >> 8) as u8, *c as u8])).collect();
        for n in 0..16 {
            let (from, to) = (Vec2::new(115.0 + 13.0 * n as f32, 246.0), Vec2::new(150.0 + 13.0 * n as f32, 246.0));
            let shown = Shown { kind: models::PERSON, material: paints[n % paints.len()] };
            let walker = Walker { ends: [from, to], speed: 1.1 + 0.05 * n as f32 };
            world.spawn((Place { at: from, forward: Vec2::X }, walker, shown));
        }
        world.insert_resource(Paints(paints));
        world.init_resource::<Steps>();
        world.init_resource::<Movers>();
        let mut schedule = Schedule::default();
        schedule.add_systems((come_and_go, drive, follow, walk, gather).chain());
        Game { world, schedule }
    }
    /// Lets the game go `steps` steps on and gives the renderer what moves. The camera is already at `place`.
    fn step(&mut self, steps: u32, flight: &mut Flight, place: u32) {
        let eye = flight.eye(place);
        let turn = eye.yaw as f32 * (TAU / 65536.0);
        let metres = |v: i32| v as f32 / 65536.0;
        *self.world.resource_mut::<Camera>() =
            Camera { at: Vec2::new(metres(eye.at.x), metres(eye.at.z)), ahead: Vec2::new(turn.sin(), turn.cos()) };
        for _ in 0..steps {
            self.schedule.run(&mut self.world);
        }
        flight.city.movers.clone_from(&self.world.resource::<Movers>().0);
    }
    /// Over the exact places of all cars: with an FPU that does not round, this one is wrong first.
    fn checksum(&self) -> u32 {
        let mix = |sum: u32, bits: u32| (sum.rotate_left(5) ^ bits).wrapping_mul(0x9E37_79B1);
        let cars = &self.world.resource::<Town>().street.cars;
        cars.iter().flat_map(|c| [c.at.x, c.at.y, c.speed]).fold(0, |s, x| mix(s, x.to_bits()))
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let (mut cars, mut lanes) = (32, beside("lanes.json"));
    let o = options("options: [screen | test] [cars=N] [low] [pictures=N] [WIDTHxHEIGHT] [CITY FILE] [LANES FILE]\n", |a| {
        if let Some(n) = a.strip_prefix("cars=").and_then(|n| n.parse().ok()) {
            cars = n;
        } else if a.ends_with(".json") {
            lanes = a.into();
        } else {
            return false;
        }
        true
    });
    let t = Instant::now();
    let mut flight = Flight::new(&o, ROUND)?;
    println!("city read in {} ms", t.elapsed().as_millis());
    let t = Instant::now();
    let graph = Graph::read(&std::fs::read_to_string(&lanes).map_err(|e| format!("{lanes}: {e}"))?)?;
    println!("{} lanes read in {} ms", graph.edges.len(), t.elapsed().as_millis());
    let mut game = Game::new(graph, &flight.city, cars);
    if o.test {
        // A second between two pictures.
        test(&mut flight, o.pictures.unwrap_or(12), |flight, _, place| game.step(10, flight, place));
        println!("{} cars, checksum {:08x}", game.world.resource::<Town>().street.cars.len(), game.checksum());
        return Ok(());
    }
    let (start, mut done) = (Instant::now(), 0);
    fly(&mut flight, &o, "Town", |flight, _, place| {
        // As much time as has passed; a slow machine slows the game down instead of falling behind for ever.
        let steps = match o.pictures {
            Some(_) => 1,
            None => ((start.elapsed().as_millis() / 100) as u32 + 1).saturating_sub(done),
        };
        done += steps;
        game.step(steps.min(3), flight, place)
    })
}
