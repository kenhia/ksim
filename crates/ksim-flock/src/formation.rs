//! Starting arrangements for a fleet.

use crate::rng::Rng;
use crate::MIN_SPEED;
use std::f32::consts::TAU;

/// How a fleet is laid out when a battle starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Formation {
    /// A broad mass on the fleet's own edge.
    Block,
    /// A thin line the full height of the field.
    Wall,
    /// A triangle with its point toward the enemy.
    Wedge,
    /// A narrow file reaching deep into the field.
    Column,
    /// Two groups, top and bottom, matching the two flanking wings.
    Wings,
    /// Five separate clusters.
    Squadrons,
    /// Spread thinly over the fleet's whole half.
    Scatter,
    /// Around the outside of the field, flying inward.
    Ring,
    /// A disc in the centre, bursting outward.
    Core,
}

impl Formation {
    pub const ALL: [Formation; 9] = [
        Formation::Block,
        Formation::Wall,
        Formation::Wedge,
        Formation::Column,
        Formation::Wings,
        Formation::Squadrons,
        Formation::Scatter,
        Formation::Ring,
        Formation::Core,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Formation::Block => "Block",
            Formation::Wall => "Wall",
            Formation::Wedge => "Wedge",
            Formation::Column => "Column",
            Formation::Wings => "Wings",
            Formation::Squadrons => "Squadrons",
            Formation::Scatter => "Scatter",
            Formation::Ring => "Ring",
            Formation::Core => "Core",
        }
    }

    pub fn from_name(name: &str) -> Option<Formation> {
        Self::ALL
            .into_iter()
            .find(|f| f.name().eq_ignore_ascii_case(name))
    }

    /// How deep into the field the formation reaches from its own edge, as
    /// a fraction of the width. `None` for the two that are centred on the
    /// field and belong to no side of it.
    pub(crate) fn depth(self) -> Option<f32> {
        match self {
            Formation::Block | Formation::Wall => Some(0.20),
            Formation::Wedge => Some(0.32),
            Formation::Column => Some(0.42),
            Formation::Wings => Some(0.27),
            Formation::Squadrons => Some(0.26),
            Formation::Scatter => Some(0.45),
            Formation::Ring | Formation::Core => None,
        }
    }

    /// Position and velocity for drone number `k` of `team` (0 = left, 1 = right).
    ///
    /// Most formations are described by `u`, the depth from the fleet's own
    /// edge toward the enemy as a fraction of the width, and `v`, the fraction
    /// of the way down the field. Team 1 is the mirror image of team 0.
    pub(crate) fn place(
        self,
        team: u8,
        k: usize,
        width: f32,
        height: f32,
        rng: &mut Rng,
    ) -> [f32; 4] {
        let mut r = || rng.f32();
        let (u, v) = match self {
            Formation::Block => (0.03 + 0.17 * r(), 0.08 + 0.84 * r()),
            Formation::Wall => (0.15 + 0.05 * r(), 0.03 + 0.94 * r()),
            Formation::Column => (0.02 + 0.40 * r(), 0.43 + 0.14 * r()),
            Formation::Wedge => {
                let d = r().sqrt();
                (0.32 - 0.28 * d, 0.5 + (r() - 0.5) * d * 0.9)
            }
            Formation::Wings => {
                // Each drone starts on the side its flanking wing will take,
                // so a flanking doctrine does not make the wings cross over.
                let low = (k % 2 == 1) != (team == 1);
                (
                    0.05 + 0.22 * r(),
                    if low { 0.78 } else { 0.04 } + 0.18 * r(),
                )
            }
            Formation::Squadrons => {
                let j = k % 5;
                (
                    0.08 + (j % 2) as f32 * 0.13 + (r() - 0.5) * 0.09,
                    (j as f32 + 0.5) / 5.0 + (r() - 0.5) * 0.13,
                )
            }
            Formation::Scatter => (0.02 + 0.43 * r(), 0.03 + 0.94 * r()),
            Formation::Ring | Formation::Core => {
                let (sin, cos) = (r() * TAU).sin_cos();
                let (m, dir) = if self == Formation::Ring {
                    (0.42 + 0.05 * r(), -1.0)
                } else {
                    (r().sqrt() * 0.15, 1.0)
                };
                return [
                    width / 2.0 + cos * m * width,
                    height / 2.0 + sin * m * height,
                    cos * dir * MIN_SPEED,
                    sin * dir * MIN_SPEED,
                ];
            }
        };
        let facing = if team == 1 { -1.0 } else { 1.0 };
        let x = if team == 1 { 1.0 - u } else { u } * width;
        [x, v * height, facing * MIN_SPEED, (r() - 0.5) * 20.0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_formation_starts_inside_the_field() {
        let (w, h) = (1000.0, 700.0);
        for f in Formation::ALL {
            let mut rng = Rng::new(3);
            for team in 0..2u8 {
                for k in 0..500 {
                    let [x, y, vx, vy] = f.place(team, k, w, h, &mut rng);
                    assert!((0.0..=w).contains(&x) && (0.0..=h).contains(&y), "{f:?}");
                    assert!(vx.is_finite() && vy.is_finite());
                }
            }
        }
    }

    #[test]
    fn names_round_trip() {
        for f in Formation::ALL {
            assert_eq!(Formation::from_name(&f.name().to_lowercase()), Some(f));
        }
        assert_eq!(Formation::from_name("nope"), None);
    }
}
