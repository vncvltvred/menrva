//! One in-flight operation per owner, including worker processing and UI delivery.
use std::sync::{
    Arc, Weak,
    atomic::{AtomicBool, Ordering},
};

use super::paths::PathError;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Busy,
    NoCanvas,
    WrongWindow,
    Cancelled,
    Disconnected,
    Platform(String),
    Path(PathError),
    Unsupported,
    OtherWindows,
    Core(String),
    Storage(String),
    NoImage,
    InsertionFailed,
    Stale,
}

impl From<PathError> for Error {
    fn from(value: PathError) -> Self {
        Self::Path(value)
    }
}

impl From<Stale> for Error {
    fn from(_: Stale) -> Self {
        Self::Stale
    }
}

pub fn selected<T, C, E: std::fmt::Display>(reply: Result<Result<Option<T>, E>, C>) -> Result<T, Error> {
    reply.map_err(|_| Error::Disconnected)?.map_err(|e| Error::Platform(e.to_string()))?.ok_or(Error::Cancelled)
}

/// The caller supplies a new gallery generation on every return to the gallery.
/// For a canvas, saved is the known successful revision for this document.
/// Neither a failed save nor a staged export advances it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Revision<K> {
    Gallery(u64),
    Canvas { session: K, edits: u64, saved: Option<u64> },
}

impl<K> Revision<K> {
    pub fn has_canvas(&self) -> bool {
        matches!(self, Self::Canvas { .. })
    }

    pub fn dirty(&self) -> bool {
        match self {
            Self::Gallery(_) => false,
            Self::Canvas { edits, saved, .. } => *saved != Some(*edits),
        }
    }
}

pub struct Gate<K> {
    active: Weak<AtomicBool>,
    key: std::marker::PhantomData<K>,
}

impl<K> Default for Gate<K> {
    fn default() -> Self {
        Self { active: Weak::new(), key: std::marker::PhantomData }
    }
}

impl<K> Drop for Gate<K> {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl<K> Gate<K> {
    pub fn begin(&mut self, revision: Revision<K>) -> Option<Held<K, ()>> {
        if self.busy() {
            return None;
        }
        let cancelled = Arc::new(AtomicBool::new(false));
        self.active = Arc::downgrade(&cancelled);
        Some(Held { revision, cancelled, value: () })
    }

    pub fn busy(&self) -> bool {
        self.active.upgrade().is_some()
    }

    /// A revoked task must still drain or drop before admitting another.
    pub fn cancel(&self) {
        if let Some(active) = self.active.upgrade() {
            active.store(true, Ordering::Release);
        }
    }

    pub fn owns<T>(&self, item: &Held<K, T>) -> bool {
        self.active.ptr_eq(&Arc::downgrade(&item.cancelled))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stale;

/// A non-cloneable, one-shot completion. Moving it through a worker retains
/// admission. Dropping the owning window revokes even queued completions.
#[must_use]
pub struct Held<K, T> {
    // Rust drops fields in declaration order. Keep the reservation alive
    // throughout payload cleanup, including rejected or cancelled stages.
    value: T,
    revision: Revision<K>,
    cancelled: Arc<AtomicBool>,
}

impl<K, T> Held<K, T> {
    pub(super) fn with<U>(self, value: U) -> Held<K, U> {
        Held { revision: self.revision, cancelled: self.cancelled, value }
    }
}

impl<K: Eq, T> Held<K, T> {
    /// Check immediately before an effect on the serialized owner. Revocation
    /// is not rollback of an effect that has already started.
    pub fn check(&self, current: &Revision<K>) -> Result<(), Stale> {
        if self.cancelled.load(Ordering::Acquire) || &self.revision != current { Err(Stale) } else { Ok(()) }
    }

    /// Process without releasing admission. A late callback must still pass
    /// the final ownership and revision check before installation.
    pub fn process<U, E: From<Stale>>(
        self,
        current: &Revision<K>,
        work: impl FnOnce(T) -> Result<U, E>,
    ) -> Result<Held<K, U>, E> {
        self.check(current)?;
        let value = work(self.value)?;
        Ok(Held { revision: self.revision, cancelled: self.cancelled, value })
    }

    /// Commit a serialized worker mutation after validation. Report its actual
    /// outcome even when cancellation races an already-started side effect.
    pub fn commit<R, E: From<Stale>>(
        self,
        current: &Revision<K>,
        apply: impl FnOnce(T) -> Result<R, E>,
    ) -> Result<R, E> {
        self.check(current)?;
        apply(self.value)
    }

    /// The receipt stays live through the callback to block synchronous
    /// re-entry. Return any actual side-effect result, including failure.
    pub fn finish<R>(self, owner: &Gate<K>, current: &Revision<K>, apply: impl FnOnce(T) -> R) -> Result<R, Stale> {
        if !owner.owns(&self) {
            return Err(Stale);
        }
        self.check(current)?;
        Ok(apply(self.value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn canvas(session: u64, edits: u64) -> Revision<u64> {
        Revision::Canvas { session, edits, saved: Some(1) }
    }

    #[test]
    fn cancel_is_not_permission_for_an_overlapping_modal() -> Result<(), Stale> {
        let mut gate = Gate::default();
        let doc = canvas(4, 2);
        let task = gate.begin(doc).ok_or(Stale)?;
        assert!(gate.begin(doc).is_none());
        gate.cancel();
        assert!(gate.begin(doc).is_none());
        assert_eq!(task.finish(&gate, &doc, |()| 42), Err(Stale));
        let fresh = gate.begin(doc).ok_or(Stale)?;
        assert!(fresh.finish(&gate, &doc, |()| gate.busy())?);
        assert!(!gate.busy());
        Ok(())
    }

    #[test]
    fn drop_and_disconnection_release_while_window_teardown_revokes() -> Result<(), Stale> {
        let mut gate = Gate::default();
        let doc = canvas(3, 1);
        drop(gate.begin(doc).ok_or(Stale)?);
        let task = gate.begin(doc).ok_or(Stale)?;
        drop(gate);
        assert_eq!(task.check(&doc), Err(Stale));
        Ok(())
    }

    #[test]
    fn stale_or_foreign_receipts_cannot_deliver_even_after_work() -> Result<(), Stale> {
        let mut gate = Gate::default();
        let foreign = Gate::default();
        let doc = canvas(7, 1);
        let mut delivered = Vec::new();
        for now in
            [canvas(8, 1), canvas(7, 2), Revision::Gallery(1), Revision::Canvas { session: 7, edits: 1, saved: None }]
        {
            let task = gate.begin(doc).ok_or(Stale)?.process(&doc, |()| Ok::<_, Stale>(9))?;
            assert_eq!(task.finish(&gate, &now, |v| delivered.push(v)), Err(Stale));
        }
        let task = gate.begin(doc).ok_or(Stale)?;
        assert_eq!(task.finish(&foreign, &doc, |()| delivered.push(0)), Err(Stale));
        let task = gate.begin(Revision::Gallery(5)).ok_or(Stale)?;
        let result = task.process(&Revision::Gallery(6), |()| {
            delivered.push(1);
            Ok::<_, Stale>(())
        });
        assert!(matches!(result, Err(Stale)));
        assert!(delivered.is_empty());
        Ok(())
    }

    #[test]
    fn chooser_cancel_backend_error_and_lost_sender_are_distinct() {
        let pick = selected::<u8, (), &str>;
        assert_eq!(pick(Ok(Ok(None))), Err(Error::Cancelled));
        assert_eq!(pick(Ok(Err("missing portal"))), Err(Error::Platform("missing portal".to_owned())));
        assert_eq!(pick(Err(())), Err(Error::Disconnected));
        assert_eq!(pick(Ok(Ok(Some(7)))), Ok(7));
    }

    #[test]
    fn cancellation_before_mutation_blocks_but_inflight_success_is_reported() -> Result<(), Error> {
        let mut gate = Gate::default();
        let doc = canvas(1, 1);
        let request = gate.begin(doc).ok_or(Error::Busy)?;
        let mut inserted = 0;
        gate.cancel();
        assert_eq!(
            request.commit(&doc, |()| {
                inserted += 1;
                Ok::<_, Error>(())
            }),
            Err(Error::Stale)
        );
        let next = gate.begin(doc).ok_or(Error::Busy)?;
        next.commit(&doc, |()| {
            gate.cancel();
            inserted += 1;
            Ok::<_, Error>(())
        })?;
        assert_eq!(inserted, 1);
        Ok(())
    }
}
