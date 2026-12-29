//! Detached quasistatic binary displacement in three independent families
//! of ideal cylindrical pores. No capillary flow solver or physical paper.
use std::{cmp::Ordering, fmt};

pub const Q: i32 = 1024;
pub const MIN_RADIUS: u32 = Q as u32 / 4;
pub const MAX_RADIUS: u32 = 4 * Q as u32;
pub const MIN_TENSION: u32 = Q as u32 / 4;
pub const MAX_TENSION: u32 = 2 * Q as u32;
pub const MAX_COUNT: u32 = 64;
// Deliberately exclude complete wetting/nonwetting endpoints; this model
// has no microscopic wetting film or vapour treatment.
pub const MAX_COS: i32 = 1000;
pub const MAX_PRESSURE: i32 = 8 * Q;
pub const FAMILIES: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ratio {
    n: i64,
    d: i64,
}
impl Ratio {
    fn new(n: i64, d: i64) -> Self {
        debug_assert!(d > 0);
        let (mut a, mut b) = (n.abs(), d);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        Self { n: n / a, d: d / a }
    }
    pub fn value(self) -> f64 {
        self.n as f64 / self.d as f64
    }
    fn cmp(self, other: Self) -> Ordering {
        (i128::from(self.n) * i128::from(other.d)).cmp(&(i128::from(other.n) * i128::from(self.d)))
    }
}
impl fmt::Display for Ratio {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.n, self.d)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Family {
    /// All tubes have equal unassigned length; radius Q10.
    pub radius: u32,
    pub count: u32,
    /// Contact angle cosines, through the displaced/invading liquid,
    /// in signed Q10. Advancing angle >= receding angle.
    pub advancing_cos: i32,
    pub receding_cos: i32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Input {
    pub families: [Family; FAMILIES],
    /// Surface tension Q10 of one positive reference interfacial tension.
    pub tension: u32,
    /// p=(P_other−P_liquid)/(2 gamma_ref/radius_ref), signed Q10.
    pub target: i32,
    /// Wet start drains to this pressure, then returns to target.
    pub reversal: i32,
}
impl Default for Input {
    fn default() -> Self {
        Self {
            families: [
                Family { radius: Q as u32, count: 4, advancing_cos: Q / 8, receding_cos: 3 * Q / 4 },
                Family { radius: 2 * Q as u32, count: 2, advancing_cos: Q / 4, receding_cos: Q / 2 },
                Family { radius: Q as u32 / 2, count: 4, advancing_cos: -Q / 2, receding_cos: 0 },
            ],
            tension: Q as u32,
            target: 3 * Q / 16,
            reversal: 5 * Q / 8,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Geometry,
    Angles,
    Tension,
    Pressure,
    Order,
    Ledger,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self{
            Self::Geometry=>"Pore radius must be 1/4..4 and family count 1..64", // i18n: literal — localized by the view.
            Self::Angles=>"Both contact angle cosines must be within declared range with advancing cosine no greater than receding", // i18n: literal — localized by the view.
            Self::Tension=>"Virtual interfacial tension must be 1/4..2", // i18n: literal — localized by the view.
            Self::Pressure=>"Signed virtual pressure must be in -8..8", // i18n: literal — localized by the view.
            Self::Order=>"Drainage reversal pressure must be at least target pressure", // i18n: literal — localized by the view.
            Self::Ledger=>"Virtual displacement volume or threshold custody failed", // i18n: literal — localized by the view.
        })
    }
}
impl std::error::Error for Error {}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Position {
    Below,
    AtAdvance,
    Between,
    AtRecede,
    Above,
    AtBoth,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Thresholds {
    /// Liquid advances strictly below this pressure.
    pub advance: Ratio,
    /// Liquid recedes strictly above this pressure.
    pub recede: Ratio,
    /// Proportional full cylindrical tube volume, count*radius_q².
    pub volume: u64,
    pub target_position: Position,
    pub reversal_position: Position,
}
fn position(pressure: Ratio, a: Ratio, r: Ratio) -> Position {
    match (pressure.cmp(a), pressure.cmp(r)) {
        (Ordering::Less, _) => Position::Below,
        (Ordering::Greater, Ordering::Greater) => Position::Above,
        (Ordering::Equal, Ordering::Equal) => Position::AtBoth,
        (Ordering::Equal, _) => Position::AtAdvance,
        (_, Ordering::Equal) => Position::AtRecede,
        _ => Position::Between,
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State {
    pub filled: [bool; FAMILIES],
    pub liquid_volume: u64,
    pub other_volume: u64,
    pub occupied_fraction: Ratio,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Comparison {
    pub input: Input,
    pub thresholds: [Thresholds; FAMILIES],
    pub total_volume: u64,
    /// Wet start to target, dry start to target, wet start at reversal,
    /// and that same reversed history returned to target.
    pub histories: [State; 4],
}
fn pressure(p: i32) -> Ratio {
    Ratio::new(i64::from(p), i64::from(Q))
}
fn state(filled: [bool; FAMILIES], thresholds: [Thresholds; FAMILIES], total: u64) -> State {
    let liquid = filled.into_iter().zip(thresholds).filter_map(|(on, t)| on.then_some(t.volume)).sum::<u64>();
    State {
        filled,
        liquid_volume: liquid,
        other_volume: total - liquid,
        occupied_fraction: Ratio::new(liquid as i64, total as i64),
    }
}
pub fn compare(input: Input) -> Result<Comparison, Error> {
    for f in input.families {
        if !(MIN_RADIUS..=MAX_RADIUS).contains(&f.radius) || !(1..=MAX_COUNT).contains(&f.count) {
            return Err(Error::Geometry);
        }
        if !(-MAX_COS..=MAX_COS).contains(&f.advancing_cos)
            || !(-MAX_COS..=MAX_COS).contains(&f.receding_cos)
            || f.advancing_cos > f.receding_cos
        {
            return Err(Error::Angles);
        }
    }
    if !(MIN_TENSION..=MAX_TENSION).contains(&input.tension) {
        return Err(Error::Tension);
    }
    if !(-MAX_PRESSURE..=MAX_PRESSURE).contains(&input.target)
        || !(-MAX_PRESSURE..=MAX_PRESSURE).contains(&input.reversal)
    {
        return Err(Error::Pressure);
    }
    if input.reversal < input.target {
        return Err(Error::Order);
    }
    let p = pressure(input.target);
    let pr = pressure(input.reversal);
    let thresholds = input.families.map(|f| {
        let den = i64::from(Q) * i64::from(f.radius);
        let a = Ratio::new(i64::from(input.tension) * i64::from(f.advancing_cos), den);
        let r = Ratio::new(i64::from(input.tension) * i64::from(f.receding_cos), den);
        Thresholds {
            advance: a,
            recede: r,
            volume: u64::from(f.count) * u64::from(f.radius).pow(2),
            target_position: position(p, a, r),
            reversal_position: position(pr, a, r),
        }
    });
    // All three families communicate independently with two ideal
    // pressure-controlled reservoirs. Start at the strict extremes,
    // beyond every finite threshold in the admitted domain.
    if thresholds.iter().any(|t| {
        t.advance.cmp(t.recede) == Ordering::Greater
            || pressure(-MAX_PRESSURE).cmp(t.advance) != Ordering::Less
            || pressure(MAX_PRESSURE).cmp(t.recede) != Ordering::Greater
    }) {
        return Err(Error::Ledger);
    }
    let total = thresholds.iter().map(|t| t.volume).sum::<u64>();
    let wet = thresholds.map(|t| p.cmp(t.recede) != Ordering::Greater);
    let dry = thresholds.map(|t| p.cmp(t.advance) == Ordering::Less);
    let at_reversal = thresholds.map(|t| pr.cmp(t.recede) != Ordering::Greater);
    // A returned pressure strictly below advance can refill a
    // previously displaced tube. At equality the previous binary endpoint
    // is deliberately retained; actual interface position is not determined.
    let mut returned = at_reversal;
    for (slot, d) in returned.iter_mut().zip(dry) {
        *slot |= d;
    }
    let histories = [
        state(wet, thresholds, total),
        state(dry, thresholds, total),
        state(at_reversal, thresholds, total),
        state(returned, thresholds, total),
    ];
    if total == 0
        || histories.iter().any(|s| s.liquid_volume + s.other_volume != total)
        || histories[1].liquid_volume > histories[3].liquid_volume
        || histories[3].liquid_volume > histories[0].liquid_volume
        || histories[2].liquid_volume > histories[3].liquid_volume
    {
        return Err(Error::Ledger);
    }
    Ok(Comparison { input, thresholds, total_volume: total, histories })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signed_thresholds_count_weighted_volume_and_reversal() {
        let c = compare(Input::default()).unwrap();
        assert_eq!(
            c.thresholds.map(|t| (t.advance, t.recede)),
            [
                (Ratio::new(1, 8), Ratio::new(3, 4)),
                (Ratio::new(1, 8), Ratio::new(1, 4)),
                (Ratio::new(-1, 1), Ratio::new(0, 1)),
            ]
        );
        assert_eq!(c.thresholds.map(|t| t.volume), [4, 8, 1].map(|v| v * u64::from(Q as u32).pow(2)));
        assert_eq!(c.thresholds.map(|t| t.target_position), [Position::Between, Position::Between, Position::Above]);
        assert_eq!(
            c.histories.map(|s| s.filled),
            [[true, true, false], [false; 3], [true, false, false], [true, false, false]]
        );
        assert_eq!(
            c.histories.map(|s| s.occupied_fraction),
            [Ratio::new(12, 13), Ratio::new(0, 1), Ratio::new(4, 13), Ratio::new(4, 13)]
        );
        for s in c.histories {
            assert_eq!(s.liquid_volume + s.other_volume, c.total_volume);
        }
        // Exact receding threshold retains the wet endpoint by convention;
        // crossing one pressure quantum above it displaces family B.
        let at = compare(Input { target: Q / 4, ..c.input }).unwrap();
        let above = compare(Input { target: Q / 4 + 1, ..c.input }).unwrap();
        assert_eq!(at.thresholds[1].target_position, Position::AtRecede);
        assert_eq!(at.histories[0].occupied_fraction, Ratio::new(12, 13));
        assert_eq!(above.histories[0].occupied_fraction, Ratio::new(4, 13));
        let at = compare(Input { target: Q / 8, ..c.input }).unwrap();
        let below = compare(Input { target: Q / 8 - 1, ..c.input }).unwrap();
        assert_eq!(at.thresholds[0].target_position, Position::AtAdvance);
        assert_eq!(at.histories[1].occupied_fraction, Ratio::new(0, 1));
        assert_eq!(below.histories[1].occupied_fraction, Ratio::new(12, 13));
        let at = compare(Input { target: -Q, ..c.input }).unwrap();
        let below = compare(Input { target: -Q - 1, ..c.input }).unwrap();
        assert_eq!(at.thresholds[2].target_position, Position::AtAdvance);
        assert_eq!(at.histories[1].occupied_fraction, Ratio::new(12, 13));
        assert_eq!(below.histories[1].occupied_fraction, Ratio::new(1, 1));
    }
    #[test]
    fn zero_hysteresis_marginal_equality_and_extreme_reservoirs() {
        let base = Input::default();
        let family = Family { radius: Q as u32, count: 1, advancing_cos: Q / 2, receding_cos: Q / 2 };
        let neutral = Input { families: [family; FAMILIES], target: Q / 2, reversal: Q / 2, ..base };
        let c = compare(neutral).unwrap();
        assert!(c.thresholds.iter().all(|t| t.target_position == Position::AtBoth));
        // Equality does not prove physical hysteresis. This explicit binary
        // endpoint convention avoids inventing any meniscus motion.
        assert_eq!(c.histories[0].occupied_fraction, Ratio::new(1, 1));
        assert_eq!(c.histories[1].occupied_fraction, Ratio::new(0, 1));
        let low = compare(Input { target: Q / 2 - 1, ..neutral }).unwrap();
        assert_eq!(low.histories[0].occupied_fraction, low.histories[1].occupied_fraction);
        let high = compare(Input { target: Q / 2 + 1, reversal: Q / 2 + 1, ..neutral }).unwrap();
        assert_eq!(high.histories[0].occupied_fraction, high.histories[1].occupied_fraction);
        let extremes = Input {
            families: [
                Family { radius: MIN_RADIUS, count: MAX_COUNT, advancing_cos: -MAX_COS, receding_cos: MAX_COS },
                Family { radius: MAX_RADIUS, count: MAX_COUNT, advancing_cos: -MAX_COS, receding_cos: -MAX_COS },
                family,
            ],
            tension: MAX_TENSION,
            target: -MAX_PRESSURE,
            reversal: MAX_PRESSURE,
        };
        let all = compare(extremes).unwrap();
        assert_eq!(all.histories[0].occupied_fraction, Ratio::new(1, 1));
        assert_eq!(all.histories[1].occupied_fraction, Ratio::new(1, 1));
        assert_eq!(all.histories[2].occupied_fraction, Ratio::new(0, 1));
        assert_eq!(all.histories[3].occupied_fraction, Ratio::new(1, 1));
        assert_eq!(compare(Input { target: MAX_PRESSURE, reversal: 0, ..base }), Err(Error::Order));
        assert_eq!(compare(Input { tension: MIN_TENSION - 1, ..base }), Err(Error::Tension));
        let bad = Input { families: [Family { advancing_cos: MAX_COS, receding_cos: -MAX_COS, ..family }; 3], ..base };
        assert_eq!(compare(bad), Err(Error::Angles));
        assert_eq!(compare(Input { families: [Family { count: 0, ..family }; 3], ..base }), Err(Error::Geometry));
    }
}
