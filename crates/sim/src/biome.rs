//! Which kind of land the highway runs through, and how one turns into the
//! next. Like all of the land, it follows from the map number and the distance
//! along the road alone.
//!
//! To add a biome: name it here, say what it may lie next to and what its
//! ground is like, and give it colours in the game's `highway.rs`.

use crate::course::smoothstep;
use crate::land::World;
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Biome {
    Desert,
    Farm,
    Mountain,
    Coast,
}

/// All of them, in the order of their numbers.
pub const BIOMES: [Biome; 4] = [Biome::Desert, Biome::Farm, Biome::Mountain, Biome::Coast];

/// Roughly how long the road stays in one of them, and how much of that it
/// spends turning into the next.
const REGION: f64 = 3600.0;
const BLEND: f64 = 1400.0;

impl Biome {
    /// What it may lie next to.
    fn next(self) -> &'static [Biome] {
        match self {
            Biome::Desert => &[Biome::Farm, Biome::Coast],
            Biome::Farm => &[Biome::Mountain, Biome::Coast, Biome::Desert],
            Biome::Mountain => &[Biome::Farm, Biome::Coast],
            Biome::Coast => &[Biome::Farm, Biome::Mountain, Biome::Desert],
        }
    }

    /// How high the hills are that the roads run over, compared to the desert.
    pub(crate) fn hills(self) -> f32 {
        match self {
            Biome::Desert => 1.0,
            Biome::Farm => 0.8,
            Biome::Mountain => 1.45,
            Biome::Coast => 0.22,
        }
    }

    /// How far the highway winds to either side.
    pub(crate) fn winding(self) -> f32 {
        match self {
            Biome::Desert => 22.0,
            Biome::Farm => 14.0,
            Biome::Mountain => 34.0,
            Biome::Coast => 20.0,
        }
    }

    /// The ground is as rough as it gets this far from a road.
    pub(crate) fn room(self) -> f32 {
        match self {
            Biome::Desert => 52.0,
            Biome::Farm => 46.0,
            Biome::Mountain => 28.0,
            Biome::Coast => 22.0,
        }
    }

    /// How many plants there may be on a tile.
    pub(crate) fn plants(self) -> i32 {
        match self {
            Biome::Desert => 64,
            Biome::Farm => 30,
            Biome::Mountain => 140,
            Biome::Coast => 60,
        }
    }

    /// The same for tufts of grass.
    pub(crate) fn grass(self) -> i32 {
        match self {
            Biome::Desert => 0,
            Biome::Farm => 300,
            Biome::Mountain => 300,
            Biome::Coast => 300,
        }
    }
}

/// Every way to visit all of them once that starts at the farm and can lead
/// back to it. The road strings such tours together, so what is where is known
/// without working through everything before it.
static TOURS: LazyLock<Vec<Vec<Biome>>> = LazyLock::new(|| {
    fn go(tour: &mut Vec<Biome>, out: &mut Vec<Vec<Biome>>) {
        let last = tour[tour.len() - 1];
        if tour.len() == BIOMES.len() {
            if last.next().contains(&tour[0]) {
                out.push(tour.clone());
            }
            return;
        }
        for next in last.next() {
            if !tour.contains(next) {
                tour.push(*next);
                go(tour, out);
                tour.pop();
            }
        }
    }
    let mut out = Vec::new();
    go(&mut vec![Biome::Farm], &mut out);
    out
});

/// One biome, or two while one turns into the next.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blend {
    pub from: Biome,
    pub to: Biome,
    /// How much of it is the second one, from 0 to 1.
    pub t: f32,
}

impl Blend {
    /// How much of it is this one.
    pub fn share(&self, biome: Biome) -> f32 {
        let of = |b: Biome, share: f32| if b == biome { share } else { 0.0 };
        of(self.from, 1.0 - self.t) + of(self.to, self.t)
    }

    /// Something that every biome has a number for, in between.
    pub fn blend(&self, of: impl Fn(Biome) -> f32) -> f32 {
        match self.t {
            0.0 => of(self.from),
            1.0 => of(self.to),
            t => of(self.from) * (1.0 - t) + of(self.to) * t,
        }
    }

    pub fn most(&self) -> Biome {
        if self.t > 0.5 { self.to } else { self.from }
    }

    /// 1 where the sea lies open. Before that the hills have become low, so
    /// that the water never reaches a road.
    pub(crate) fn sea(&self) -> f32 {
        smoothstep(0.5, 1.0, self.share(Biome::Coast))
    }

    /// 0 with no coast around, and 1 a while before there is any sea.
    pub(crate) fn shore(&self) -> f32 {
        smoothstep(0.0, 0.35, self.share(Biome::Coast))
    }
}

impl World {
    fn region(&self, n: i32) -> Biome {
        let all = BIOMES.len() as i32;
        let n = n + (self.r(0, 0, 70) * all as f32) as i32;
        let tour = self.r(n.div_euclid(all), 0, 71) * TOURS.len() as f32;
        TOURS[tour as usize % TOURS.len()][n.rem_euclid(all) as usize]
    }

    /// Where region `n` begins.
    fn border_of(&self, n: i32) -> f64 {
        (f64::from(n) - 0.2 + 0.3 * (f64::from(self.r(n, 0, 72)) - 0.5)) * REGION
    }

    /// The biomes at a distance along the road.
    pub fn mix(&self, along: f64) -> Blend {
        let mut n = (along / REGION + 0.2).floor() as i32 - 1;
        while self.border_of(n + 1) <= along {
            n += 1;
        }
        let end = self.border_of(n + 1);
        let t = ((along - (end - BLEND)) / BLEND).clamp(0.0, 1.0) as f32;
        let from = self.region(n);
        Blend {
            from,
            to: if t > 0.0 { self.region(n + 1) } else { from },
            t: smoothstep(0.0, 1.0, t),
        }
    }

    /// The same at one spot. There the change is patchy: tongues of the next
    /// biome reach into this one, and islands of this one are left behind.
    pub fn mix_at(&self, along: f64, z: f32) -> Blend {
        self.patchy(self.mix(along), along, z)
    }

    pub(crate) fn patchy(&self, mix: Blend, along: f64, z: f32) -> Blend {
        if mix.t == 0.0 || mix.t == 1.0 {
            return mix;
        }
        let lumps =
            0.5 + 0.4 * self.noise(along, z, 130.0, 73) + 0.14 * self.noise(along, z, 34.0, 74);
        let over = mix.t * 1.3 - 0.15 - lumps.clamp(0.02, 0.98);
        Blend {
            t: smoothstep(-0.13, 0.13, over),
            ..mix
        }
    }

    /// Which side of the highway the sea is on, all along it.
    pub fn sea_side(&self) -> f32 {
        if self.r(0, 0, 75) < 0.5 { -1.0 } else { 1.0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drive_passes_through_every_biome_and_only_over_allowed_borders() {
        assert!(!TOURS.is_empty());
        for seed in [1, 7, 4242, 9999] {
            let world = World::new(seed);
            for group in -30..30 {
                let of = |n: i32| world.region(n);
                // Any eight in a row hold a whole tour.
                let eight: Vec<_> = (0..8).map(|i| of(group * 4 + i)).collect();
                assert!(BIOMES.iter().all(|b| eight.contains(b)), "{eight:?}");
                for pair in eight.windows(2) {
                    assert!(pair[0].next().contains(&pair[1]), "{pair:?}");
                }
            }
        }
    }

    /// No sudden change, also very far away, and never the same twice in a row.
    #[test]
    fn biomes_change_slowly() {
        for seed in [1, 7, 4242] {
            let world = World::new(seed);
            for base in [-30_000.0, 0.0, 90_000_000.0] {
                let mut before = world.mix(base);
                for i in 1..6000 {
                    let mix = world.mix(base + f64::from(i) * 8.0);
                    for biome in BIOMES {
                        let step = (mix.share(biome) - before.share(biome)).abs();
                        assert!(step < 0.01, "{before:?} to {mix:?}");
                    }
                    before = mix;
                }
            }
        }
    }

    #[test]
    fn every_biome_is_next_to_some_others_both_ways() {
        for (i, biome) in BIOMES.into_iter().enumerate() {
            assert_eq!(biome as usize, i);
            assert!(biome.next().len() > 1);
            for next in biome.next() {
                assert!(next.next().contains(&biome), "{biome:?} and {next:?}");
            }
        }
    }
}
