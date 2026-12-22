//! Bevy's entities, components and systems alone, with a small schedule on one thread.
//! Prints times and a checksum, which is the same on every machine.
use bevy_ecs::prelude::*;
use std::time::Instant;

#[derive(Component)]
struct Place([f32; 3]);
#[derive(Component)]
struct Speed([f32; 3]);
#[derive(Component)]
struct Life(u32);
/// Lies in a table of its own kind, not in the columns.
#[derive(Component)]
#[component(storage = "SparseSet")]
struct Marked;
#[derive(Message)]
struct Died(Entity, u32);
#[derive(Resource, Default)]
struct Count {
    steps: u32,
    dead: u32,
    sum: u64,
}

fn go(mut all: Query<(&mut Place, &Speed)>) {
    for (mut p, s) in &mut all {
        for i in 0..3 {
            p.0[i] += s.0[i] * 0.25;
        }
    }
}
fn age(mut all: Query<(Entity, &mut Life)>, mut died: MessageWriter<Died>) {
    for (e, mut l) in &mut all {
        l.0 -= 1;
        if l.0 == 0 {
            died.write(Died(e, e.index_u32()));
        }
    }
}
/// Takes away what has died and puts new ones in their place.
fn renew(mut died: MessageReader<Died>, mut commands: Commands, mut count: ResMut<Count>) {
    for d in died.read() {
        commands.entity(d.0).despawn();
        spawn(&mut commands, d.1.wrapping_mul(2654435761));
        count.dead += 1;
    }
}
fn mark(mut commands: Commands, far: Query<(Entity, &Place), Without<Marked>>, near: Query<Entity, With<Marked>>, count: Res<Count>) {
    if count.steps % 8 == 0 {
        near.iter().for_each(|e| _ = commands.entity(e).remove::<Marked>());
    } else {
        far.iter().filter(|(_, p)| p.0[0] > 60.0).for_each(|(e, _)| _ = commands.entity(e).insert(Marked));
    }
}
fn sum(mut count: ResMut<Count>, all: Query<(&Place, Has<Marked>)>) {
    count.steps += 1;
    // Adds up, so that the order does not matter.
    let s: u64 = all.iter().map(|(p, m)| p.0.iter().fold(m as u64, |s, x| s * 31 + x.to_bits() as u64)).fold(0, u64::wrapping_add);
    count.sum = count.sum.rotate_left(5) ^ s;
}

fn spawn(commands: &mut Commands, seed: u32) {
    let part = |shift: u32| (seed >> shift & 0xFF) as f32;
    let e = (Place([part(0), part(8), part(16)]), Speed([part(4) - 128.0, part(12), part(20)]), Life(5 + (seed >> 24) % 40));
    if seed & 1 == 0 { drop(commands.spawn(e)) } else { drop(commands.spawn((e, Marked))) }
}

fn main() {
    let start = Instant::now();
    let mut world = World::new();
    world.init_resource::<Count>();
    world.init_resource::<Messages<Died>>();
    let mut schedule = Schedule::default();
    schedule.add_systems((go, age, renew, mark, sum).chain());
    let mut commands = world.commands();
    (0..1000u32).for_each(|i| spawn(&mut commands, (i + 1).wrapping_mul(2654435761)));
    world.flush();
    let ready = start.elapsed();
    schedule.run(&mut world);
    let first = start.elapsed() - ready;
    for _ in 1..50 {
        world.resource_mut::<Messages<Died>>().update();
        schedule.run(&mut world);
    }
    let rest = (start.elapsed() - ready - first).as_secs_f32() * 1000.0 / 49.0;
    let c = world.resource::<Count>();
    println!("1000 entities in {} ms, first step {} ms, then {rest:.2} ms each", ready.as_millis(), first.as_millis());
    println!("{} steps, {} renewed, checksum {:016x}", c.steps, c.dead, c.sum);
}
