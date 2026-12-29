//! Detached exact population bookkeeping of like-size cluster merger and
//! equal binary split. Deliberately no kinetic or optical constitutive law.
use std::fmt;

pub const CLASSES: [u32; 5] = [1, 2, 4, 8, 16];
pub const STOCK_LIMIT: u32 = 4096;
pub const ONE: u32 = 1024;
pub const PULSE_LIMIT: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Stock,
    Quotas,
    PulseLimit,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Stock => "Virtual primary-particle stock must be between 1 and 4096", // i18n: literal — core diagnostic; UI separately localizes.
            Self::Quotas => "Each quota must be in 0..1024 and their sum must not exceed 1024", // i18n: literal — core diagnostic; UI separately localizes.
            Self::PulseLimit => "Virtual pulse limit reached", // i18n: literal — core diagnostic; UI separately localizes.
        })
    }
}
impl std::error::Error for Error {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Population {
    counts: [u32; 5],
}
impl Population {
    pub fn new(counts: [u32; 5]) -> Result<Self, Error> {
        let stock: u64 = CLASSES.iter().zip(counts).map(|(&size, count)| u64::from(size) * u64::from(count)).sum();
        if !(1..=u64::from(STOCK_LIMIT)).contains(&stock) {
            return Err(Error::Stock);
        }
        Ok(Self { counts })
    }
    pub fn counts(self) -> [u32; 5] {
        self.counts
    }
    pub fn stock_by_class(self) -> [u32; 5] {
        let [s1, s2, s4, s8, s16] = CLASSES;
        let [n1, n2, n4, n8, n16] = self.counts;
        [s1 * n1, s2 * n2, s4 * n4, s8 * n8, s16 * n16]
    }
    pub fn stock(self) -> u32 {
        self.stock_by_class().into_iter().sum()
    }
    pub fn objects(self) -> u32 {
        self.counts.into_iter().sum()
    }
    /// Exact mean-primary-particles-per-object numerator and denominator.
    /// Neither actual diameter nor a scattering size.
    pub fn mean_ratio(self) -> (u32, u32) {
        (self.stock(), self.objects())
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Quotas {
    /// Q10 fraction of original objects allocated to pair merger; each
    /// completed event consumes exactly two. Largest class cannot merge.
    pub merge: u32,
    /// Q10 fraction of original objects allocated to equal binary split;
    /// each completed event consumes exactly one. Singles cannot split.
    pub split: u32,
}
impl Quotas {
    fn validate(self) -> Result<(), Error> {
        if self.merge > ONE || self.split > ONE || self.merge + self.split > ONE {
            return Err(Error::Quotas);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub quotas: Quotas,
    pub before: Population,
    pub after: Population,
    /// Number of admitted events, indexed by original donor size. The
    /// symmetric restrictions at the end classes are exact zeros.
    pub merged_pairs: [u32; 5],
    pub split_objects: [u32; 5],
}

/// Directly authored, finite class event ledger. The quotas are not rates,
/// physical probabilities, collision frequencies or a shear conversion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Study {
    initial: Population,
    current: Population,
    receipts: Vec<Receipt>,
}
impl Study {
    pub fn new(counts: [u32; 5]) -> Result<Self, Error> {
        let initial = Population::new(counts)?;
        Ok(Self { initial, current: initial, receipts: Vec::new() })
    }
    pub fn initial(&self) -> Population {
        self.initial
    }
    pub fn current(&self) -> Population {
        self.current
    }
    pub fn receipts(&self) -> &[Receipt] {
        &self.receipts
    }
    pub fn advance(&mut self, quotas: Quotas) -> Result<Receipt, Error> {
        quotas.validate()?;
        if self.receipts.len() == PULSE_LIMIT {
            return Err(Error::PulseLimit);
        }
        let before = self.current;
        let [n1, n2, n4, n8, n16] = before.counts;
        let merge = |count| count * quotas.merge / (2 * ONE);
        let split = |count| count * quotas.split / ONE;
        let merged_pairs = [merge(n1), merge(n2), merge(n4), merge(n8), 0];
        let split_objects = [0, split(n2), split(n4), split(n8), split(n16)];
        // Both event offers come from the same original counts. Since the
        // total authored quota is <= 1, 2*merged + split <= old count;
        // newly formed recipients are never donors in this pulse. Every
        // product and total is bounded by the admitted primary stock.
        let [m1, m2, m4, m8, _] = merged_pairs;
        let [_, s2, s4, s8, s16] = split_objects;
        let after = Population {
            counts: [
                n1 - 2 * m1 + 2 * s2,
                n2 - 2 * m2 - s2 + m1 + 2 * s4,
                n4 - 2 * m4 - s4 + m2 + 2 * s8,
                n8 - 2 * m8 - s8 + m4 + 2 * s16,
                n16 - s16 + m8,
            ],
        };
        debug_assert_eq!(after.stock(), before.stock());
        debug_assert_eq!(
            after.objects() + merged_pairs.iter().sum::<u32>(),
            before.objects() + split_objects.iter().sum::<u32>()
        );
        let receipt = Receipt { quotas, before, after, merged_pairs, split_objects };
        self.receipts.push(receipt);
        self.current = after;
        Ok(receipt)
    }
    /// Return to the exact previous ledger, not an inverse physical process.
    pub fn undo(&mut self) {
        if let Some(r) = self.receipts.pop() {
            self.current = r.before;
        }
    }
    pub fn reset(&mut self) {
        self.current = self.initial;
        self.receipts.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn flocculation_equal_size_merger_and_split_keep_exact_stock_and_snapshot() {
        let mut s = Study::new([16, 0, 0, 0, 0]).unwrap();
        let join = Quotas { merge: ONE, split: 0 };
        let break_up = Quotas { merge: 0, split: ONE };
        for i in 1..=4 {
            let r = s.advance(join).unwrap();
            let mut expected = [0; 5];
            expected[i] = 16 >> i;
            assert_eq!(r.after.counts(), expected);
            assert_eq!(r.merged_pairs[i - 1], expected[i]);
            assert_eq!(r.merged_pairs.iter().sum::<u32>(), expected[i]);
            assert_eq!(r.after.stock(), 16);
        }
        let capped = s.advance(join).unwrap();
        assert_eq!(capped.merged_pairs, [0; 5]);
        assert_eq!(capped.before, capped.after);
        for i in (0..4).rev() {
            let r = s.advance(break_up).unwrap();
            let mut expected = [0; 5];
            expected[i] = 16 >> i;
            assert_eq!(r.after.counts(), expected);
            assert_eq!(r.split_objects[i + 1] * 2, expected[i]);
            assert_eq!(r.after.stock(), 16);
        }
        assert_eq!(s.current(), s.initial());
        assert_eq!(s.receipts().len(), 9);
        s.undo();
        assert_eq!(s.current().counts(), [0, 8, 0, 0, 0]);
        s.reset();
        assert_eq!(s.current(), s.initial());
        assert!(s.receipts().is_empty());
    }
    #[test]
    fn flocculation_simultaneous_quota_uses_distinct_donors_and_refuses_atomically() {
        let mut s = Study::new([9, 5, 3, 2, 1]).unwrap();
        let r = s.advance(Quotas { merge: 512, split: 512 }).unwrap();
        assert_eq!(r.merged_pairs, [2, 1, 0, 0, 0]);
        assert_eq!(r.split_objects, [0, 2, 1, 1, 0]);
        assert_eq!(r.after.counts(), [9, 5, 5, 1, 1]);
        assert_eq!(r.after.stock_by_class(), [9, 10, 20, 8, 16]);
        assert_eq!(r.before.mean_ratio(), (63, 20));
        assert_eq!(r.after.mean_ratio(), (63, 21));
        let prior = s.clone();
        assert_eq!(s.advance(Quotas { merge: 513, split: 512 }), Err(Error::Quotas));
        assert_eq!(s.advance(Quotas { merge: u32::MAX, split: u32::MAX }), Err(Error::Quotas));
        assert_eq!(s, prior);
        assert_eq!(Study::new([0; 5]), Err(Error::Stock));
        assert_eq!(Study::new([u32::MAX; 5]), Err(Error::Stock));
        assert_eq!(Study::new([0, 0, 0, 0, 257]), Err(Error::Stock));
        assert_eq!(Study::new([0, 0, 0, 0, 256]).unwrap().current().stock(), STOCK_LIMIT);
        while s.receipts().len() < PULSE_LIMIT {
            assert_eq!(s.advance(Quotas::default()).unwrap().after, prior.current());
        }
        let full = s.clone();
        assert_eq!(s.advance(Quotas::default()), Err(Error::PulseLimit));
        assert_eq!(s, full);
    }
    #[test]
    fn flocculation_odd_donors_and_top_and_bottom_rules_never_create_stock() {
        for n in 0..=17 {
            let initial = [n, 17 - n, 9, 7, 3];
            for q in [0, 1, 127, 256, 511, 512, 769, 1023, ONE] {
                let mut s = Study::new(initial).unwrap();
                let r = s.advance(Quotas { merge: q, split: ONE - q }).unwrap();
                assert_eq!(r.split_objects[0], 0);
                assert_eq!(r.merged_pairs[4], 0);
                for (i, n) in initial.iter().enumerate() {
                    assert!(2 * r.merged_pairs[i] + r.split_objects[i] <= *n);
                }
                assert_eq!(r.before.stock(), r.after.stock());
                assert_eq!(
                    r.before.objects() + r.split_objects.iter().sum::<u32>(),
                    r.after.objects() + r.merged_pairs.iter().sum::<u32>()
                );
            }
        }
    }
}
