//! Read-only mobile/desktop material custody status and an independent typed
//! restore notice. No GPU read, no painting, conversion, metadata admission,
//! time or file action. The existing wet_notice is NOT cleared by this API.
use crate::{CanvasSession, State};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum MaterialOwnerKind {
    Waiting,
    Ordinary,
    Relief,
    VirtualWet,
    BoundSpectral,
    BoundAged,
    InvalidBinding,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct MaterialCustodyStatus {
    pub layer: u64,
    pub kind: MaterialOwnerKind,
    pub revision: Option<u64>,
    /// Saved material for this layer failed to restore during this session.
    /// It is historical information, distinct from any later current store.
    pub current_material_refused: bool,
    pub unavailable_layers: u32,
    pub history_refused: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct MaterialRecoveryNotice {
    pub unavailable_layers: u32,
    pub history_refused: bool,
}

/// Exact actual recovery facts, retained for read-only status even after the
/// native UI has delivered a transient one-shot warning. Distinct actual
/// layer IDs only; stored with this artwork's existing session, not saved.
#[derive(Default)]
pub(crate) struct Recovery {
    unavailable: BTreeSet<u64>,
    history_refused: bool,
    pending: bool,
}
impl Recovery {
    pub(crate) fn layer_refused(&mut self, id: menrva_engine::document::LayerId) {
        self.pending |= self.unavailable.insert(id.0);
    }
    pub(crate) fn reject_history(&mut self) {
        self.pending |= !self.history_refused;
        self.history_refused = true;
    }
    fn count(&self) -> u32 {
        u32::try_from(self.unavailable.len()).unwrap_or(u32::MAX)
    }
    fn notice(&mut self) -> Option<MaterialRecoveryNotice> {
        if !self.pending {
            return None;
        }
        self.pending = false;
        Some(MaterialRecoveryNotice { unavailable_layers: self.count(), history_refused: self.history_refused })
    }
}
fn status(st: &State) -> MaterialCustodyStatus {
    let layer = st.doc.current();
    let (kind, revision) = match st.canvas.as_ref() {
        None => (MaterialOwnerKind::Waiting, None),
        Some(c) => match c.store(layer) {
            Some(s) if s.kind == menrva_gpu::STORE_OIL_RELIEF => (MaterialOwnerKind::Relief, None),
            Some(s) if s.kind == menrva_gpu::STORE_OIL_MATERIAL => {
                if s.material.is_some() {
                    (MaterialOwnerKind::InvalidBinding, None)
                } else {
                    (MaterialOwnerKind::VirtualWet, None)
                }
            }
            Some(s) if s.kind == menrva_gpu::STORE_OIL_BOUND => match s.material.as_ref() {
                Some(b)
                    if b.palette().bytes().is_some()
                        && b.revision() > 0
                        && b.cohorts().is_none_or(|c| c.bytes().is_some()) =>
                {
                    (
                        if b.cohorts().is_some() {
                            MaterialOwnerKind::BoundAged
                        } else {
                            MaterialOwnerKind::BoundSpectral
                        },
                        Some(b.revision()),
                    )
                }
                _ => (MaterialOwnerKind::InvalidBinding, None),
            },
            _ => (MaterialOwnerKind::Ordinary, None),
        },
    };
    MaterialCustodyStatus {
        layer: layer.0,
        kind,
        revision,
        current_material_refused: st.material_recovery.unavailable.contains(&layer.0),
        unavailable_layers: st.material_recovery.count(),
        history_refused: st.material_recovery.history_refused,
    }
}

#[uniffi::export]
impl CanvasSession {
    /// Read current admitted store kind/revision from the native owner.
    /// Does not read or revalidate raw planes/chemistry on each UI frame.
    pub fn material_custody_status(&self) -> MaterialCustodyStatus {
        status(&self.shared.lock())
    }
    /// Typed actual restore failure/recovery event, once when facts change.
    /// Current status still contains the same facts after this is read, and
    /// the pre-existing desktop wet-material notice remains untouched.
    pub fn take_material_recovery_notice(&self) -> Option<MaterialRecoveryNotice> {
        self.shared.lock().material_recovery.notice()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use menrva_engine::document::LayerId;
    #[test]
    fn material_recovery_one_shot_status_facts_not_consumed() {
        let mut r = Recovery::default();
        assert!(r.notice().is_none());
        r.layer_refused(LayerId(9));
        r.layer_refused(LayerId(9));
        assert_eq!(r.notice(), Some(MaterialRecoveryNotice { unavailable_layers: 1, history_refused: false }));
        assert_eq!(r.count(), 1);
        r.layer_refused(LayerId(9));
        assert!(r.notice().is_none());
        r.reject_history();
        assert_eq!(r.notice(), Some(MaterialRecoveryNotice { unavailable_layers: 1, history_refused: true }));
        r.reject_history();
        assert!(r.notice().is_none());
        r.layer_refused(LayerId(10));
        assert_eq!(r.notice(), Some(MaterialRecoveryNotice { unavailable_layers: 2, history_refused: true }));
    }
}
