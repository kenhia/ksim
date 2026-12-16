//! Scoring a battle between sides of unequal size.
//!
//! Counting wins is unfair to a small fleet: ten drones that take twenty of
//! a hundred enemies with them have lost, and fought far better than the
//! winner. A score should say how well a side fought *for its numbers*.
//!
//! Both scores here come from Lanchester's laws, which model two forces
//! wearing each other down. Each law keeps a quantity in balance when the two
//! sides fight equally well per drone, so the imbalance actually seen
//! measures how much better one side fought.
//!
//! - The **linear** law suits a string of one-on-one duels: a side's losses
//!   do not depend on how outnumbered it is. Equal fighters trade one for
//!   one, so the measure is kills made against losses taken.
//! - The **square** law suits ranged fire where everyone can shoot at anyone:
//!   being outnumbered two to one means taking twice the fire while dealing
//!   half. Equal fighters keep `start² − left²` equal on both sides.
//!
//! A real battle sits somewhere between the two; [`Tally::exponent`] says
//! where.

/// How a battle went, in numbers only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tally {
    /// Drones each side started with.
    pub start: [usize; 2],
    /// Drones each side has left.
    pub left: [usize; 2],
}

impl Tally {
    pub fn losses(&self, team: usize) -> usize {
        self.start[team] - self.left[team]
    }

    /// Enemy drones destroyed by `team`.
    pub fn kills(&self, team: usize) -> usize {
        self.losses(1 - team)
    }

    /// What `team` achieved under a law with the given exponent: the enemy
    /// strength it removed. Exponent 1 is the linear law, 2 the square law.
    fn removed(&self, team: usize, exponent: f64) -> f64 {
        let enemy = 1 - team;
        (self.start[enemy] as f64).powf(exponent) - (self.left[enemy] as f64).powf(exponent)
    }

    /// `team`'s share of the fighting, from 0 to 1, under a law with the
    /// given exponent. Two sides that fought equally well per drone score 0.5
    /// each, whatever their sizes, if that law describes the battle. The two
    /// sides' shares sum to 1.
    pub fn share(&self, team: usize, exponent: f64) -> f64 {
        let (mine, theirs) = (
            self.removed(team, exponent),
            self.removed(1 - team, exponent),
        );
        if mine + theirs <= 0.0 {
            0.5
        } else {
            mine / (mine + theirs)
        }
    }

    /// Share under the linear law: kills made against losses taken.
    pub fn linear_share(&self, team: usize) -> f64 {
        self.share(team, 1.0)
    }

    /// Share under the square law.
    pub fn square_share(&self, team: usize) -> f64 {
        self.share(team, 2.0)
    }

    /// Survivors the larger side would have under the square law if both
    /// sides fought equally well: `sqrt(big² − small²)`.
    pub fn square_law_survivors(&self) -> f64 {
        let (a, b) = (self.start[0] as f64, self.start[1] as f64);
        (a * a - b * b).abs().sqrt()
    }

    /// The exponent at which this battle looks even: the `p` for which both
    /// sides removed the same `start^p − left^p`. Near 1 the battle behaved
    /// like duels, near 2 like massed fire. `None` when there is no answer
    /// between 0.05 and 8, as when the smaller side wins outright or one side
    /// lost nothing.
    pub fn exponent(&self) -> Option<f64> {
        if self.losses(0) == 0 || self.losses(1) == 0 || self.start[0] == self.start[1] {
            return None;
        }
        let gap = |p: f64| self.removed(0, p) - self.removed(1, p);
        let (mut lo, mut hi) = (0.05, 8.0);
        if gap(lo).signum() == gap(hi).signum() {
            return None;
        }
        for _ in 0..60 {
            let mid = (lo + hi) / 2.0;
            if gap(mid).signum() == gap(lo).signum() {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        Some((lo + hi) / 2.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ten against a hundred; the hundred win and lose twenty.
    const EXAMPLE: Tally = Tally {
        start: [10, 100],
        left: [0, 80],
    };

    #[test]
    fn the_underdog_outscores_the_winner() {
        assert_eq!(EXAMPLE.kills(0), 20);
        assert_eq!(EXAMPLE.losses(0), 10);
        // Linear: 20 kills for 10 losses.
        assert!((EXAMPLE.linear_share(0) - 20.0 / 30.0).abs() < 1e-9);
        // Square: 100² − 80² = 3600 removed, against 10² = 100.
        assert!((EXAMPLE.square_share(0) - 3600.0 / 3700.0).abs() < 1e-9);
        assert!((EXAMPLE.square_share(0) + EXAMPLE.square_share(1) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn a_square_law_battle_scores_even() {
        // 100 against 60 with equal fighters leaves sqrt(100² − 60²) = 80.
        let tally = Tally {
            start: [100, 60],
            left: [80, 0],
        };
        assert_eq!(tally.square_law_survivors(), 80.0);
        assert!((tally.square_share(0) - 0.5).abs() < 1e-9);
        assert!((tally.exponent().unwrap() - 2.0).abs() < 1e-6);
        // The linear law would call the same battle a rout for the big side.
        assert!(tally.linear_share(0) > 0.7);
    }

    #[test]
    fn a_duel_like_battle_has_exponent_one() {
        let tally = Tally {
            start: [100, 60],
            left: [40, 0],
        };
        assert!((tally.exponent().unwrap() - 1.0).abs() < 1e-6);
        assert!((tally.linear_share(0) - 0.5).abs() < 1e-9);
    }

    #[test]
    fn odd_battles_have_no_exponent_and_still_score() {
        // Nothing happened.
        let quiet = Tally {
            start: [50, 80],
            left: [50, 80],
        };
        assert_eq!(quiet.exponent(), None);
        assert_eq!(quiet.square_share(0), 0.5);
        // The smaller side won outright.
        let upset = Tally {
            start: [50, 80],
            left: [10, 0],
        };
        assert_eq!(upset.exponent(), None);
        assert!(upset.square_share(0) > 0.7);
        // Equal sides: every exponent agrees on who did better.
        let even = Tally {
            start: [80, 80],
            left: [20, 0],
        };
        assert_eq!(even.exponent(), None);
    }
}
