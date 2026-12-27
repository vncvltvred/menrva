//! Immutable material metadata references. The body is shared in memory
//! and stored once per digest by the native history carrier, never repeated
//! in each serialized step. This is an opaque integrity envelope, not
//! a parser or authorization for spectral/curing contents: core must perform
//! its exact typed canonical validation before admission/restoration.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, sync::Arc};

pub const PALETTE_MAX: usize = 544 * 1024;
pub const COHORTS_MAX: usize = 2 * 1024 * 1024; // independently typed cohort v1/v2 stay below this envelope
/// Current + actual retained undo/redo/crop metadata total. The writer also
/// charges this against its existing bounded durable history budget.
pub const HISTORY_METADATA_MAX: usize = 16 * 1024 * 1024;
pub const HISTORY_METADATA_REFS_MAX: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum BlobKind {
    Palette,
    Cohorts,
}
impl BlobKind {
    fn bound(self) -> usize {
        match self {
            Self::Palette => PALETTE_MAX,
            Self::Cohorts => COHORTS_MAX,
        }
    }
    fn magic(self) -> &'static [u8; 8] {
        match self {
            Self::Palette => b"PCSPAL1\0",
            Self::Cohorts => b"PCOILCH1",
        }
    }
    fn admits(self, bytes: &[u8]) -> bool {
        bytes.len() >= self.magic().len()
            && bytes.len() <= self.bound()
            && (bytes.starts_with(self.magic()) || self == Self::Cohorts && bytes.starts_with(b"PCOILCH2"))
    }
}
pub type BlobId = [u8; 32];
fn digest(bytes: &[u8]) -> BlobId {
    Sha256::digest(bytes).into()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Malformed,
    Digest,
    Absent,
    Conflict,
    Capacity,
    Revision,
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Invalid material binding: {self:?}")
    }
}
impl std::error::Error for Error {}

/// On disk a reference contains only SHA256 of its *entire* canonical body,
/// not the body's internal PaletteId. Deserialization is unresolved; only
/// the validated bounded table/PCSTORE reader may hydrate it. Never treat
/// an unresolved reference as a valid/live recipe.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlobRef {
    id: BlobId,
    #[serde(skip)]
    body: Option<Arc<[u8]>>,
}
impl BlobRef {
    pub fn from_body(kind: BlobKind, body: Arc<[u8]>) -> Result<Self, Error> {
        if !kind.admits(&body) {
            return Err(Error::Malformed);
        }
        Ok(Self { id: digest(&body), body: Some(body) })
    }
    pub fn id(&self) -> BlobId {
        self.id
    }
    pub fn bytes(&self) -> Option<&[u8]> {
        self.body.as_deref()
    }
    pub fn body(&self) -> Option<Arc<[u8]>> {
        self.body.clone()
    }
    /// Hydrates exactly the body named by the reference, not a new identity.
    pub fn hydrate(&mut self, kind: BlobKind, body: Arc<[u8]>) -> Result<(), Error> {
        if !kind.admits(&body) {
            return Err(Error::Malformed);
        }
        if digest(&body) != self.id {
            return Err(Error::Digest);
        }
        if self.body.as_ref().is_some_and(|old| old.as_ref() != body.as_ref()) {
            return Err(Error::Conflict);
        }
        self.body = Some(body);
        Ok(())
    }
    pub fn validate(&self, kind: BlobKind) -> Result<(), Error> {
        let body = self.body.as_ref().ok_or(Error::Absent)?;
        if !kind.admits(body) {
            return Err(Error::Malformed);
        }
        if digest(body) != self.id {
            return Err(Error::Digest);
        }
        Ok(())
    }
}

/// Palette is invariant for one kind4 store identity. The optional cohorts
/// body is a complete revision-bound book, not a sample or ambient clock.
/// Revision starts at one on the first actual committed edit. A new material
/// revision, even when rendered bytes are identical, can be undoable.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialBinding {
    revision: u64,
    palette: BlobRef,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cohorts: Option<BlobRef>,
}
impl MaterialBinding {
    pub fn new(revision: u64, palette: BlobRef, cohorts: Option<BlobRef>) -> Result<Self, Error> {
        let b = Self { revision, palette, cohorts };
        b.validate()?;
        Ok(b)
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    /// Exact domain-separated descriptor identity; blob IDs cover full bodies.
    pub fn receipt_id(&self) -> BlobId {
        let mut h = Sha256::new();
        h.update(b"PC-MATERIAL-BINDING-1\\0");
        h.update(self.revision.to_le_bytes());
        h.update(self.palette.id());
        if let Some(c) = &self.cohorts {
            h.update([1]);
            h.update(c.id());
        } else {
            h.update([0]);
        }
        h.finalize().into()
    }
    pub fn palette(&self) -> &BlobRef {
        &self.palette
    }
    pub fn cohorts(&self) -> Option<&BlobRef> {
        self.cohorts.as_ref()
    }
    pub fn validate(&self) -> Result<(), Error> {
        if self.revision == 0 {
            return Err(Error::Revision);
        }
        self.palette.validate(BlobKind::Palette)?;
        if let Some(c) = &self.cohorts {
            c.validate(BlobKind::Cohorts)?;
        }
        Ok(())
    }
    /// Same identity, exactly next durable material edit. An existing
    /// palette can never be overwritten by a new draft or recipe. A cohort
    /// book, once present, cannot be silently discarded; admission of its
    /// first complete state is additionally gated by core actual raw owner.
    pub fn successor_of(&self, prior: &Self) -> Result<(), Error> {
        prior.validate()?;
        self.validate()?;
        if prior.palette != self.palette || prior.cohorts.is_some() && self.cohorts.is_none() {
            return Err(Error::Conflict);
        }
        if prior.revision.checked_add(1) != Some(self.revision) {
            return Err(Error::Revision);
        }
        Ok(())
    }
    pub fn refs(&self) -> impl Iterator<Item = (BlobKind, &BlobRef)> {
        std::iter::once((BlobKind::Palette, &self.palette)).chain(self.cohorts.iter().map(|c| (BlobKind::Cohorts, c)))
    }
    pub fn hydrate(&mut self, table: &BlobTable) -> Result<(), Error> {
        // Stage both references so a missing cohort cannot leave a partially
        // resolved live binding. Publish only when every body is valid.
        let mut next = self.clone();
        table.hydrate_ref(BlobKind::Palette, &mut next.palette)?;
        if let Some(c) = &mut next.cohorts {
            table.hydrate_ref(BlobKind::Cohorts, c)?;
        }
        next.validate()?;
        *self = next;
        Ok(())
    }
}

/// Content table for one native history capture/read. Bytes and count are
/// bounded across *distinct* blobs; identical palette data is shared by Arc.
/// BTreeMap guarantees deterministic descriptor/part order.
#[derive(Default)]
pub struct BlobTable {
    entries: BTreeMap<(BlobKind, BlobId), Arc<[u8]>>,
    bytes: usize,
}
impl BlobTable {
    pub fn bytes(&self) -> usize {
        self.bytes
    }
    pub fn len(&self) -> usize {
        self.entries.len()
    }
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
    pub fn entries(&self) -> impl Iterator<Item = (BlobKind, BlobId, &[u8])> {
        self.entries.iter().map(|(&(kind, id), body)| (kind, id, body.as_ref()))
    }
    /// Accepts unique entries, or idempotent exact duplicate from a live
    /// repeated history reference. The on-disk decoder separately refuses
    /// duplicate descriptors (one record per digest is canonical).
    pub fn insert(&mut self, kind: BlobKind, id: BlobId, body: Arc<[u8]>) -> Result<(), Error> {
        if !kind.admits(&body) {
            return Err(Error::Malformed);
        }
        if digest(&body) != id {
            return Err(Error::Digest);
        }
        if let Some(old) = self.entries.get(&(kind, id)) {
            return if old.as_ref() == body.as_ref() { Ok(()) } else { Err(Error::Conflict) };
        }
        let bytes = self.bytes.checked_add(body.len()).filter(|&n| n <= HISTORY_METADATA_MAX).ok_or(Error::Capacity)?;
        if self.entries.len() >= HISTORY_METADATA_REFS_MAX {
            return Err(Error::Capacity);
        }
        self.entries.insert((kind, id), body);
        self.bytes = bytes;
        Ok(())
    }
    pub fn add_binding(&mut self, binding: &MaterialBinding) -> Result<(), Error> {
        binding.validate()?;
        // Preflight all distinct additions before mutating the table.
        let mut bytes = self.bytes;
        let mut count = self.entries.len();
        for (kind, r) in binding.refs() {
            let body = r.body().ok_or(Error::Absent)?;
            if let Some(prior) = self.entries.get(&(kind, r.id())) {
                if prior.as_ref() != body.as_ref() {
                    return Err(Error::Conflict);
                }
            } else {
                bytes = bytes.checked_add(body.len()).filter(|&n| n <= HISTORY_METADATA_MAX).ok_or(Error::Capacity)?;
                count += 1;
                if count > HISTORY_METADATA_REFS_MAX {
                    return Err(Error::Capacity);
                }
            }
        }
        for (kind, r) in binding.refs() {
            self.insert(kind, r.id(), r.body().ok_or(Error::Absent)?)?;
        }
        Ok(())
    }
    fn hydrate_ref(&self, kind: BlobKind, r: &mut BlobRef) -> Result<(), Error> {
        let body = self.entries.get(&(kind, r.id())).ok_or(Error::Absent)?.clone();
        r.hydrate(kind, body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // Minimal opaque envelope bytes only, not a physical palette/age record.
    fn blob(kind: BlobKind, n: u8) -> BlobRef {
        let mut b = kind.magic().to_vec();
        b.push(n);
        BlobRef::from_body(kind, b.into()).unwrap()
    }
    #[test]
    fn material_binding_digest_reference_roundtrip_and_shared_table() {
        let p = blob(BlobKind::Palette, 1);
        let c = blob(BlobKind::Cohorts, 2);
        let a = MaterialBinding::new(1, p.clone(), None).unwrap();
        let b = MaterialBinding::new(2, p, Some(c)).unwrap();
        b.successor_of(&a).unwrap();
        let json = serde_json::to_vec(&b).unwrap();
        assert!(!json.windows(8).any(|w| w == BlobKind::Palette.magic()), "serialized store only has references");
        let mut decoded: MaterialBinding = serde_json::from_slice(&json).unwrap();
        assert_eq!(decoded.validate(), Err(Error::Absent));
        let mut table = BlobTable::default();
        table.add_binding(&a).unwrap();
        assert_eq!(decoded.hydrate(&table), Err(Error::Absent));
        assert!(decoded.palette().bytes().is_none(), "failed hydration is atomic");
        table.add_binding(&b).unwrap();
        table.add_binding(&b).unwrap();
        assert_eq!(table.len(), 2);
        assert_eq!(table.bytes(), 18);
        decoded.hydrate(&table).unwrap();
        assert_eq!(decoded, b);
        assert!(Arc::ptr_eq(&decoded.palette().body().unwrap(), &a.palette().body().unwrap()));
    }
    #[test]
    fn material_binding_wrong_identity_revision_and_size_refused() {
        let a = MaterialBinding::new(7, blob(BlobKind::Palette, 1), Some(blob(BlobKind::Cohorts, 2))).unwrap();
        let wrong = MaterialBinding::new(8, blob(BlobKind::Palette, 3), a.cohorts().cloned()).unwrap();
        assert_eq!(wrong.successor_of(&a), Err(Error::Conflict));
        let lost = MaterialBinding::new(8, a.palette().clone(), None).unwrap();
        assert_eq!(lost.successor_of(&a), Err(Error::Conflict));
        let skip = MaterialBinding::new(9, a.palette().clone(), a.cohorts().cloned()).unwrap();
        assert_eq!(skip.successor_of(&a), Err(Error::Revision));
        let mut table = BlobTable::default();
        assert_eq!(
            table.insert(BlobKind::Palette, a.palette().id(), blob(BlobKind::Palette, 4).body().unwrap()),
            Err(Error::Digest)
        );
        assert!(table.is_empty());
        assert!(BlobRef::from_body(BlobKind::Palette, vec![0; PALETTE_MAX + 1].into()).is_err());
    }
}
