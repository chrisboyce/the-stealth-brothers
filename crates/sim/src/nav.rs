//! How guards find their way around the depot: a grid of square metres.

use crate::depot::{self, Kind};
use bevy::prelude::*;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

const FROM: IVec2 = IVec2::new(2, 58);
const SIZE: IVec2 = IVec2::new(150, 122);
/// Half a guard, and a little.
const ROOM: f32 = 0.45;

#[derive(Resource)]
pub struct Nav {
    free: Vec<bool>,
}

impl Default for Nav {
    fn default() -> Self {
        let solids = depot::solids();
        let walls: Vec<Rect> = solids
            .iter()
            // The guards open the gate for each other.
            .filter(|s| s.kind != Kind::Gate && s.kind != Kind::Asphalt)
            .filter(|s| s.at.y - s.size.y / 2.0 < 1.5 && s.at.y + s.size.y / 2.0 > 0.4)
            .map(|s| {
                let half = s.size.xz() / 2.0 + ROOM;
                Rect::from_center_half_size(Vec2::new(s.at.x, -s.at.z), half)
            })
            .chain([Rect::new(107.5, 113.0, 121.5, 125.0)])
            .collect();
        let free = (0..SIZE.x * SIZE.y)
            .map(|n| {
                let at = middle(IVec2::new(n % SIZE.x, n / SIZE.x));
                let bridge = (66.0..82.0).contains(&at.y);
                !walls.iter().any(|w| w.contains(at)) && (bridge || depot::in_gully(at) < 0.05)
            })
            .collect();
        Self { free }
    }
}

fn middle(cell: IVec2) -> Vec2 {
    (FROM + cell).as_vec2() + 0.5
}

fn cell(at: Vec2) -> IVec2 {
    (at.floor().as_ivec2() - FROM).clamp(IVec2::ZERO, SIZE - 1)
}

fn index(cell: IVec2) -> usize {
    (cell.y * SIZE.x + cell.x) as usize
}

impl Nav {
    fn is_free(&self, cell: IVec2) -> bool {
        cell.cmpge(IVec2::ZERO).all() && cell.cmplt(SIZE).all() && self.free[index(cell)]
    }

    pub fn can_stand(&self, at: Vec2) -> bool {
        self.is_free(at.floor().as_ivec2() - FROM)
    }

    /// The free cell closest to here.
    fn nearest(&self, at: Vec2) -> Option<IVec2> {
        let c = cell(at);
        (0..40).find_map(|r: i32| {
            (-r..=r)
                .flat_map(|x| (-r..=r).map(move |y| IVec2::new(x, y)))
                .filter(|d| d.abs().max_element() == r)
                .map(|d| c + d)
                .filter(|c| self.is_free(*c))
                .min_by(|a, b| {
                    let far = |c: &IVec2| middle(*c).distance_squared(at);
                    far(a).total_cmp(&far(b))
                })
        })
    }

    /// Nothing in the way on a straight line.
    fn clear(&self, from: Vec2, to: Vec2) -> bool {
        let steps = (from.distance(to) * 4.0).ceil().max(1.0);
        (0..=steps as u32).all(|i| self.can_stand(from.lerp(to, i as f32 / steps)))
    }

    /// Where to walk, one corner after the other, ending at `to` or as close
    /// as it gets. Empty if there is no way.
    pub fn path(&self, from: Vec2, to: Vec2) -> Vec<Vec2> {
        let (Some(start), Some(goal)) = (self.nearest(from), self.nearest(to)) else {
            return Vec::new();
        };
        let end = if self.can_stand(to) { to } else { middle(goal) };
        let far = |c: IVec2| {
            let d = (c - goal).abs();
            (d.max_element() * 10 + d.min_element() * 4) as u32
        };
        let mut cost = vec![u32::MAX; self.free.len()];
        let mut came = vec![usize::MAX; self.free.len()];
        let mut open = BinaryHeap::from([Reverse((far(start), 0, start.to_array()))]);
        cost[index(start)] = 0;
        while let Some(Reverse((_, so_far, here))) = open.pop() {
            let here = IVec2::from(here);
            if here == goal {
                break;
            }
            if so_far > cost[index(here)] {
                continue;
            }
            for d in (0..9)
                .filter(|n| *n != 4)
                .map(|n| IVec2::new(n % 3 - 1, n / 3 - 1))
            {
                let next = here + d;
                // Not across a corner.
                let sides = [here + d.with_x(0), here + d.with_y(0), next];
                if !sides.into_iter().all(|c| self.is_free(c)) {
                    continue;
                }
                let new = so_far + if d.x != 0 && d.y != 0 { 14 } else { 10 };
                if new < cost[index(next)] {
                    cost[index(next)] = new;
                    came[index(next)] = index(here);
                    open.push(Reverse((new + far(next), new, next.to_array())));
                }
            }
        }
        if cost[index(goal)] == u32::MAX {
            return Vec::new();
        }
        let mut cells = vec![end];
        let mut at = index(goal);
        while at != index(start) {
            cells.push(middle(IVec2::new(at as i32 % SIZE.x, at as i32 / SIZE.x)));
            at = came[at];
        }
        cells.push(middle(start));
        cells.reverse();
        // Only the corners.
        let (mut out, mut here, mut i) = (Vec::new(), from, 0);
        while i < cells.len() {
            let next = (i..cells.len())
                .rev()
                .find(|j| self.clear(here, cells[*j]))
                .unwrap_or(i);
            here = cells[next];
            out.push(here);
            i = next + 1;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guards_get_everywhere_and_never_through_a_wall() {
        let nav = Nav::default();
        let road = Vec2::new(85.0, 73.0);
        let mut places = vec![
            road,
            depot::ALARM,
            Vec2::new(66.0, 130.0),
            Vec2::new(63.0, 135.0),
        ];
        places.extend(depot::STASHES);
        for from in &places {
            for to in &places {
                let path = nav.path(*from, *to);
                let end = path
                    .last()
                    .unwrap_or_else(|| panic!("no way from {from} to {to}"));
                assert!(end.distance(*to) < 1.2, "{from} to {to} ends at {end}");
                let mut here = *from;
                for next in path {
                    assert!(nav.clear(here, next) || here == *from, "{here} to {next}");
                    here = next;
                }
            }
        }
    }

    /// No two things in one place, except where a building's parts meet, and
    /// nothing on the guards' rounds.
    #[test]
    fn things_stand_apart_and_out_of_the_way() {
        let solids = depot::solids();
        let props: Vec<_> = solids.iter().filter(|s| is_prop(s.kind)).collect();
        assert!(props.len() > 25);
        let foot = |s: &depot::Solid| {
            Rect::from_center_size(Vec2::new(s.at.x, -s.at.z), s.size.xz() - 0.01)
        };
        for prop in &props {
            for other in &solids {
                let same = other.at == prop.at || other.at.y - other.size.y / 2.0 > 2.9;
                let both = foot(prop).intersect(foot(other));
                assert!(
                    same || both.is_empty(),
                    "{:?} at {} and {:?}",
                    prop.kind,
                    foot(prop).center(),
                    other.kind
                );
            }
        }
        let nav = Nav::default();
        for (round, _) in crate::guards::POSTS {
            for (i, from) in round.iter().enumerate() {
                let to = round[(i + 1) % round.len()];
                assert!(nav.clear(*from, to), "{from} to {to}");
            }
        }
    }

    fn is_prop(kind: Kind) -> bool {
        matches!(
            kind,
            Kind::White
                | Kind::Crate
                | Kind::Pallet
                | Kind::Barrels
                | Kind::Pipes
                | Kind::Tyres
                | Kind::Sandbags
                | Kind::Lorry
                | Kind::Tanker
                | Kind::Desk
                | Kind::Shelf
                | Kind::Concrete
        )
    }
}
