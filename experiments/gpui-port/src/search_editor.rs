//! Single-line query and layer-name editing with native GPUI text input.
//! The shell owns focus and the editor's exact owner/permit. Layer-name edits
//! are local drafts; only the layer controller may admit an explicit rename.

use crate::focus_accessibility::FocusId;
use std::{cell::Cell, collections::VecDeque, ops::Range, rc::Rc};
use unicode_segmentation::UnicodeSegmentation;

/// The existing command palette accepts at most 100 Unicode scalar values.
/// Never exceed that ceiling or truncate a grapheme to meet it.
pub const MAX_QUERY_SCALARS: usize = 100;
/// The existing layer-property checked_name contract permits 256 scalars.
/// A layer-name editor preserves the original bytes or refuses to open.
pub const MAX_LAYER_NAME_SCALARS: usize = 256;
const HISTORY: usize = 32;

/// A one-way admission token shared with the owning shell. Retire it before
/// closing/replacing/disabling a modal; a new owner must construct a new editor.
#[derive(Clone, Debug)]
pub struct EditorPermit {
    id: FocusId,
    live: Rc<Cell<bool>>,
}

impl EditorPermit {
    pub fn new(id: FocusId) -> Self {
        Self { id, live: Rc::new(Cell::new(true)) }
    }

    pub fn id(&self) -> FocusId {
        self.id
    }

    pub fn is_live(&self) -> bool {
        self.live.get()
    }

    /// Exact instance identity, not merely equality of semantic FocusId.
    /// The caller must separately check that this instance is live.
    pub fn same_instance(&self, other: &Self) -> bool {
        self.id == other.id && Rc::ptr_eq(&self.live, &other.live)
    }

    pub fn revoke(&self) {
        self.live.set(false);
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QueryEdit {
    pub owner: FocusId,
    pub revision: u64,
    pub query: String,
}

/// A committed change to the LOCAL layer-name draft. This is never a
/// worker request, and it carries no document or rename authorization.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LayerNameEdit {
    pub owner: FocusId,
    pub revision: u64,
    pub name: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EditorInitError {
    Revoked,
    TooLong,
    UnsupportedText,
}

impl std::fmt::Display for EditorInitError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Revoked => "The editor is no longer available.",
            Self::TooLong => "The layer name exceeds 256 characters.",
            Self::UnsupportedText => "The original name cannot be represented by a single-line editor.",
        })
    }
}

impl std::error::Error for EditorInitError {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Purpose {
    Query,
    LayerName,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum LocalDraftEdit {
    Query(QueryEdit),
    LayerName(LayerNameEdit),
}

/// Validate before entering GPUI's infallible Entity constructor. This
/// single-owner prepared buffer has the exact original name and no native
/// focus handle or layer mutation authority.
#[derive(Debug)]
pub struct LayerNameDraft {
    buffer: QueryBuffer,
}

impl LayerNameDraft {
    pub fn prepare(permit: EditorPermit, initial: &str) -> Result<Self, EditorInitError> {
        Ok(Self { buffer: QueryBuffer::new_layer_name(permit, initial)? })
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Selection {
    /// UTF-8 byte indices: grapheme-aligned when committed, scalar-aligned
    /// inside the native IME draft (where the platform owns its caret).
    pub anchor: usize,
    pub head: usize,
}

impl Selection {
    pub fn caret(at: usize) -> Self {
        Self { anchor: at, head: at }
    }

    pub fn range(self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }

    pub fn reversed(self) -> bool {
        self.head < self.anchor
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Motion {
    Left,
    Right,
    Home,
    End,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Effect {
    Rejected,
    Unchanged,
    Preview,
    Committed,
}

#[derive(Clone, Debug)]
struct Snapshot {
    text: String,
    selection: Selection,
}

#[derive(Clone, Debug)]
struct Composition {
    draft: String,
    marked: Range<usize>,
    selection: Selection,
}

#[derive(Debug)]
pub struct QueryBuffer {
    permit: EditorPermit,
    purpose: Purpose,
    committed: Snapshot,
    composition: Option<Composition>,
    revision: u64,
    undo: VecDeque<Snapshot>,
    redo: VecDeque<Snapshot>,
}

fn single_line(text: &str) -> String {
    let mut out = String::new();
    let mut previous_cr = false;
    // Bound temporary allocation even for arbitrarily large clipboard strings.
    // Stop only at grapheme boundaries (the final cap is applied separately).
    for cluster in text.graphemes(true) {
        let mut normalized = String::new();
        for ch in cluster.chars() {
            if ch == '\n' && previous_cr {
                previous_cr = false;
                continue;
            }
            previous_cr = ch == '\r';
            if matches!(ch, '\r' | '\n' | '\t' | '\u{85}' | '\u{2028}' | '\u{2029}') {
                normalized.push(' ');
            } else if !ch.is_control() {
                normalized.push(ch);
            }
            // A single hostile combining cluster cannot make the temporary draft unbounded.
            if normalized.chars().count() > MAX_QUERY_SCALARS {
                break;
            }
        }
        let count = normalized.chars().count();
        if count > MAX_QUERY_SCALARS || out.chars().count().saturating_add(count) > MAX_QUERY_SCALARS {
            break;
        }
        out.push_str(&normalized);
    }
    out
}

fn boundaries(text: &str) -> impl Iterator<Item = usize> + '_ {
    text.grapheme_indices(true).map(|(at, _)| at).chain(std::iter::once(text.len()))
}

fn floor(text: &str, at: usize) -> usize {
    boundaries(text).take_while(|&b| b <= at).last().unwrap_or(0)
}

fn ceil(text: &str, at: usize) -> usize {
    boundaries(text).find(|&b| b >= at).unwrap_or(text.len())
}

fn previous(text: &str, at: usize) -> usize {
    boundaries(text).take_while(|&b| b < at).last().unwrap_or(0)
}

fn next(text: &str, at: usize) -> usize {
    boundaries(text).find(|&b| b > at).unwrap_or(text.len())
}

fn byte_to_utf16(text: &str, byte: usize) -> Option<usize> {
    Some(text.get(..byte)?.encode_utf16().count())
}

/// Convert a UTF-16 offset without splitting a surrogate pair. For an offset
/// inside a pair, floor/ceil return the enclosing scalar's byte boundary.
fn utf16_to_byte(text: &str, offset: usize, up: bool) -> Option<usize> {
    let mut count = 0;
    for (at, ch) in text.char_indices() {
        if count == offset {
            return Some(at);
        }
        count += ch.len_utf16();
        if count > offset {
            return Some(if up { at + ch.len_utf8() } else { at });
        }
    }
    (count == offset).then_some(text.len())
}

fn scalar_range(text: &str, units: Range<usize>) -> Option<Range<usize>> {
    if units.start > units.end {
        return None;
    }
    let start = utf16_to_byte(text, units.start, false)?;
    let end = if units.is_empty() { start } else { utf16_to_byte(text, units.end, true)? };
    Some(start..end)
}

fn grapheme_range(text: &str, units: Range<usize>) -> Option<Range<usize>> {
    let bytes = scalar_range(text, units)?;
    let start = floor(text, bytes.start);
    let end = if bytes.is_empty() { start } else { ceil(text, bytes.end) };
    Some(start..end)
}

fn utf16_range(text: &str, bytes: Range<usize>) -> Option<Range<usize>> {
    Some(byte_to_utf16(text, bytes.start)?..byte_to_utf16(text, bytes.end)?)
}

fn replacement(text: &str, range: Range<usize>, input: &str) -> Option<(String, Range<usize>)> {
    let start = text.get(..range.start)?;
    let end = text.get(range.end..)?;
    let remaining = MAX_QUERY_SCALARS.checked_sub(start.chars().count() + end.chars().count())?;
    let normalized = single_line(input);
    let mut inserted = String::new();
    let mut used = 0;
    for cluster in normalized.graphemes(true) {
        let count = cluster.chars().count();
        if used + count > remaining {
            break;
        }
        inserted.push_str(cluster);
        used += count;
    }
    // A rejected paste/IME string must not silently delete the selection.
    if !input.is_empty() && inserted.is_empty() {
        return None;
    }
    let marked = start.len()..start.len() + inserted.len();
    let mut result = String::with_capacity(start.len() + inserted.len() + end.len());
    result.push_str(start);
    result.push_str(&inserted);
    result.push_str(end);
    Some((result, marked))
}

/// Reject any text that the query normalizer would change, and stop at
/// the role-specific scalar ceiling without copying an unbounded input.
fn exact_layer_name_len(text: &str) -> Result<usize, EditorInitError> {
    let mut count = 0;
    for ch in text.chars() {
        if ch.is_control() || matches!(ch, '\u{2028}' | '\u{2029}') {
            return Err(EditorInitError::UnsupportedText);
        }
        count += 1;
        if count > MAX_LAYER_NAME_SCALARS {
            return Err(EditorInitError::TooLong);
        }
    }
    Ok(count)
}

fn layer_name_replacement(text: &str, range: Range<usize>, input: &str) -> Option<(String, Range<usize>)> {
    let start = text.get(..range.start)?;
    let end = text.get(range.end..)?;
    let remaining = MAX_LAYER_NAME_SCALARS.checked_sub(start.chars().count() + end.chars().count())?;
    // Never silently normalize or accept a prefix of a layer name offered
    // by the platform/clipboard. Refuse the entire edit, keeping selection,
    // current preedit and the original draft intact.
    if exact_layer_name_len(input).ok()? > remaining {
        return None;
    }
    let marked = start.len()..start.len() + input.len();
    let mut result = String::with_capacity(start.len() + input.len() + end.len());
    result.push_str(start);
    result.push_str(input);
    result.push_str(end);
    Some((result, marked))
}

fn push_history(history: &mut VecDeque<Snapshot>, snapshot: Snapshot) {
    if history.len() == HISTORY {
        history.pop_front();
    }
    history.push_back(snapshot);
}

impl QueryBuffer {
    pub fn new(permit: EditorPermit, initial: &str) -> Self {
        Self::from_text(permit, Purpose::Query, single_line(initial))
    }

    // Only the dedicated native constructor can create this role. Keep the
    // public QueryBuffer::new and change() query-only compatibility path.
    fn new_layer_name(permit: EditorPermit, initial: &str) -> Result<Self, EditorInitError> {
        if !permit.is_live() {
            return Err(EditorInitError::Revoked);
        }
        exact_layer_name_len(initial)?;
        Ok(Self::from_text(permit, Purpose::LayerName, initial.to_owned()))
    }

    fn from_text(permit: EditorPermit, purpose: Purpose, text: String) -> Self {
        let selection = Selection::caret(text.len());
        Self {
            permit,
            purpose,
            committed: Snapshot { text, selection },
            composition: None,
            revision: 0,
            undo: VecDeque::new(),
            redo: VecDeque::new(),
        }
    }

    pub fn permit(&self) -> &EditorPermit {
        &self.permit
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn committed_text(&self) -> &str {
        &self.committed.text
    }

    // The shell can revoke its permit while a native blur is still queued.
    // Stop exposing the draft immediately, including its selection and mark.
    fn live_composition(&self) -> Option<&Composition> {
        self.composition.as_ref().filter(|_| self.permit.is_live())
    }

    pub fn visible_text(&self) -> &str {
        self.live_composition().map_or(&self.committed.text, |c| &c.draft)
    }

    pub fn selection(&self) -> Selection {
        self.live_composition().map_or(self.committed.selection, |c| c.selection)
    }

    pub fn composing(&self) -> bool {
        self.live_composition().is_some()
    }

    pub fn marked_bytes(&self) -> Option<Range<usize>> {
        self.live_composition().map(|c| c.marked.clone())
    }

    pub fn marked_utf16(&self) -> Option<Range<usize>> {
        utf16_range(self.visible_text(), self.marked_bytes()?)
    }

    pub fn selected_utf16(&self) -> Option<Range<usize>> {
        utf16_range(self.visible_text(), self.selection().range())
    }

    pub fn text_for_range(&self, units: Range<usize>) -> Option<(String, Range<usize>)> {
        if !self.permit.is_live() {
            return None;
        }
        let text = self.visible_text();
        let bytes = scalar_range(text, units)?;
        let adjusted = utf16_range(text, bytes.clone())?;
        Some((text.get(bytes)?.to_owned(), adjusted))
    }

    pub fn utf16_len(&self) -> usize {
        self.visible_text().encode_utf16().count()
    }

    pub fn change(&self) -> QueryEdit {
        QueryEdit { owner: self.permit.id(), revision: self.revision, query: self.committed.text.clone() }
    }

    fn local_edit(&self, effect: Effect) -> Option<LocalDraftEdit> {
        if effect != Effect::Committed || !self.permit.is_live() {
            return None;
        }
        match self.purpose {
            Purpose::Query => Some(LocalDraftEdit::Query(self.change())),
            Purpose::LayerName => {
                let name = self.committed_name()?;
                Some(LocalDraftEdit::LayerName(LayerNameEdit {
                    owner: self.permit.id(),
                    revision: self.revision,
                    name: name.to_owned(),
                }))
            }
        }
    }

    fn committed_name(&self) -> Option<&str> {
        (self.purpose == Purpose::LayerName && self.permit.is_live() && !self.composing())
            .then(|| self.committed_text())
    }

    fn replace_current(&self, range: Range<usize>, input: &str) -> Option<(String, Range<usize>)> {
        match self.purpose {
            Purpose::Query => replacement(self.visible_text(), range, input),
            Purpose::LayerName => layer_name_replacement(self.visible_text(), range, input),
        }
    }

    pub fn cancel_preedit(&mut self) -> Effect {
        if self.composition.take().is_some() { Effect::Preview } else { Effect::Unchanged }
    }

    pub fn revoke(&mut self) {
        self.permit.revoke();
        self.cancel_preedit();
        self.undo.clear();
        self.redo.clear();
    }

    /// Host readback/authority reconciliation is never a user edit event.
    /// Replacing externally changed committed text discards local draft/history.
    pub fn reconcile(&mut self, value: &str) -> Effect {
        // A rename lease is tied to its original snapshot; unrelated query
        // synchronization must not replace the draft under that lease.
        if self.purpose != Purpose::Query || !self.permit.is_live() {
            return Effect::Rejected;
        }
        let text = single_line(value);
        if text == self.committed.text {
            return Effect::Unchanged;
        }
        let Some(revision) = self.revision.checked_add(1) else {
            return Effect::Rejected;
        };
        self.revision = revision;
        self.composition = None;
        self.undo.clear();
        self.redo.clear();
        self.committed = Snapshot { selection: Selection::caret(text.len()), text };
        Effect::Preview
    }

    fn current_replacement(&self, units: Option<Range<usize>>) -> Option<Range<usize>> {
        // Native IME updates replace the exact marked bytes, even if a newly
        // inserted combining mark merged visually with an adjacent grapheme.
        if let Some(marked) = self.marked_bytes() {
            if units.is_none() || units == self.marked_utf16() {
                return Some(marked);
            }
            if let Some(range) = units.as_ref().and_then(|r| scalar_range(self.visible_text(), r.clone()))
                && range.start >= marked.start
                && range.end <= marked.end
            {
                return Some(range);
            }
        }
        match units {
            Some(range) => grapheme_range(self.visible_text(), range),
            None => Some(self.selection().range()),
        }
    }

    /// Native preedit is a draft, not query publication or a history entry.
    pub fn preedit(
        &mut self,
        units: Option<Range<usize>>,
        text: &str,
        relative_selection: Option<Range<usize>>,
    ) -> Effect {
        if !self.permit.is_live() {
            return Effect::Rejected;
        }
        if text.is_empty() {
            return self.cancel_preedit();
        }
        let Some(range) = self.current_replacement(units) else { return Effect::Rejected };
        let Some((draft, marked)) = self.replace_current(range, text) else { return Effect::Rejected };
        let relative = relative_selection.and_then(|r| draft.get(marked.clone()).and_then(|s| scalar_range(s, r)));
        let selected = relative.map_or(marked.end..marked.end, |r| marked.start + r.start..marked.start + r.end);
        // The IME owns its draft's scalar-aligned selection, even within an
        // extended grapheme. Only committed/local editing snaps to graphemes.
        let selection = Selection { anchor: selected.start, head: selected.end };
        self.composition = Some(Composition { draft, marked, selection });
        Effect::Preview
    }

    /// Explicit native committed text. On the pinned Linux/Windows paths an
    /// empty replacement of marked text also signals composition cancellation.
    pub fn replace(&mut self, units: Option<Range<usize>>, text: &str) -> Effect {
        if !self.permit.is_live() {
            return Effect::Rejected;
        }
        if self.composing() && text.is_empty() && (units.is_none() || units == self.marked_utf16()) {
            return self.cancel_preedit();
        }
        let Some(range) = self.current_replacement(units) else { return Effect::Rejected };
        let Some((text, inserted)) = self.replace_current(range, text) else { return Effect::Rejected };
        let selection = Selection::caret(ceil(&text, inserted.end));
        self.commit(Snapshot { text, selection })
    }

    fn commit(&mut self, next: Snapshot) -> Effect {
        if next.text == self.committed.text {
            let changed = self.composition.take().is_some() || self.committed.selection != next.selection;
            self.committed.selection = next.selection;
            return if changed { Effect::Preview } else { Effect::Unchanged };
        }
        let Some(revision) = self.revision.checked_add(1) else {
            return Effect::Rejected;
        };
        self.revision = revision;
        self.composition = None;
        let previous = std::mem::replace(&mut self.committed, next);
        push_history(&mut self.undo, previous);
        self.redo.clear();
        Effect::Committed
    }

    fn set_selection(&mut self, selection: Selection) -> Effect {
        if !self.permit.is_live() {
            return Effect::Rejected;
        }
        let current = if let Some(composition) = &mut self.composition {
            &mut composition.selection
        } else {
            &mut self.committed.selection
        };
        if *current == selection {
            Effect::Unchanged
        } else {
            *current = selection;
            Effect::Preview
        }
    }

    pub fn select_utf16(&mut self, units: Range<usize>) -> Effect {
        let range = if self.composing() {
            scalar_range(self.visible_text(), units)
        } else {
            grapheme_range(self.visible_text(), units)
        };
        let Some(range) = range else { return Effect::Rejected };
        self.set_selection(Selection { anchor: range.start, head: range.end })
    }

    pub fn select_byte(&mut self, byte: usize, extend: bool) -> Effect {
        let at = floor(self.visible_text(), byte);
        let anchor = if extend { self.selection().anchor } else { at };
        self.set_selection(Selection { anchor, head: at })
    }

    pub fn select_all(&mut self) -> Effect {
        self.set_selection(Selection { anchor: 0, head: self.visible_text().len() })
    }

    pub fn move_caret(&mut self, motion: Motion, extend: bool) -> Effect {
        if self.composing() {
            return Effect::Rejected;
        }
        let selection = self.selection();
        let range = selection.range();
        let text = self.visible_text();
        let head = match motion {
            Motion::Left if !extend && !range.is_empty() => range.start,
            Motion::Right if !extend && !range.is_empty() => range.end,
            Motion::Left => previous(text, selection.head),
            Motion::Right => next(text, selection.head),
            Motion::Home => 0,
            Motion::End => text.len(),
        };
        self.set_selection(Selection { anchor: if extend { selection.anchor } else { head }, head })
    }

    pub fn erase(&mut self, backwards: bool) -> Effect {
        if !self.permit.is_live() || self.composing() {
            return Effect::Rejected;
        }
        let selection = self.selection();
        let text = self.visible_text();
        let mut range = selection.range();
        if range.is_empty() {
            if backwards { range.start = previous(text, range.start) } else { range.end = next(text, range.end) }
        }
        let Some(units) = utf16_range(text, range) else { return Effect::Rejected };
        self.replace(Some(units), "")
    }

    pub fn selected_text(&self) -> Option<String> {
        if !self.permit.is_live() || self.composing() || self.selection().range().is_empty() {
            return None;
        }
        self.visible_text().get(self.selection().range()).map(str::to_owned)
    }

    pub fn undo(&mut self, redo: bool) -> Effect {
        if !self.permit.is_live() || self.composing() {
            return Effect::Rejected;
        }
        let Some(revision) = self.revision.checked_add(1) else {
            return Effect::Rejected;
        };
        let source = if redo { &mut self.redo } else { &mut self.undo };
        let Some(snapshot) = source.pop_back() else { return Effect::Unchanged };
        let displaced = std::mem::replace(&mut self.committed, snapshot);
        let destination = if redo { &mut self.undo } else { &mut self.redo };
        push_history(destination, displaced);
        self.revision = revision;
        Effect::Committed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::focus_accessibility::OwnerEpoch;
    use std::num::NonZeroU64;

    const OWNER: FocusId = FocusId { owner: OwnerEpoch(NonZeroU64::MIN), control: 1 };
    const NEXT_OWNER: FocusId = FocusId { owner: OwnerEpoch(NonZeroU64::MIN.saturating_add(1)), control: 1 };

    fn buffer(initial: &str) -> QueryBuffer {
        QueryBuffer::new(EditorPermit::new(OWNER), initial)
    }

    #[test]
    fn backspace_is_extended_grapheme_safe_for_emojis_combining_and_indic() {
        let text = "a\u{301}👩‍👩‍👧‍👦🇯🇵क्ष";
        let mut model = buffer(text);
        for expected in ["a\u{301}👩‍👩‍👧‍👦🇯🇵", "a\u{301}👩‍👩‍👧‍👦", "a\u{301}", ""]
        {
            assert_eq!(model.erase(true), Effect::Committed);
            assert_eq!(model.committed_text(), expected);
            assert_eq!(model.selection(), Selection::caret(expected.len()));
        }
        assert_eq!(model.erase(true), Effect::Unchanged);
        assert_eq!(model.revision(), 4);
    }

    #[test]
    fn delete_and_shift_motion_never_split_zwj_flag_or_decomposed_grapheme() {
        let mut model = buffer("x👩‍🚀e\u{301}🇺🇸y");
        assert_eq!(model.move_caret(Motion::Home, false), Effect::Preview);
        assert_eq!(model.move_caret(Motion::Right, false), Effect::Preview);
        assert_eq!(model.move_caret(Motion::Right, true), Effect::Preview);
        assert_eq!(model.selected_text().as_deref(), Some("👩‍🚀"));
        assert_eq!(model.erase(false), Effect::Committed);
        assert_eq!(model.committed_text(), "xe\u{301}🇺🇸y");
        assert_eq!(model.erase(false), Effect::Committed);
        assert_eq!(model.committed_text(), "x🇺🇸y");
        assert_eq!(model.erase(false), Effect::Committed);
        assert_eq!(model.committed_text(), "xy");
    }

    #[test]
    fn reversed_selection_and_collapse_preserve_grapheme_boundaries() {
        let mut model = buffer("abc👩‍🚀");
        assert_eq!(model.move_caret(Motion::Left, true), Effect::Preview);
        assert!(model.selection().reversed());
        assert_eq!(model.selected_text().as_deref(), Some("👩‍🚀"));
        assert_eq!(model.selected_utf16(), Some(3..8));
        assert_eq!(model.move_caret(Motion::Left, false), Effect::Preview);
        assert_eq!(model.selection(), Selection::caret(3));
        assert_eq!(model.move_caret(Motion::Right, true), Effect::Preview);
        assert_eq!(model.move_caret(Motion::Right, false), Effect::Preview);
        assert_eq!(model.selection(), Selection::caret("abc👩‍🚀".len()));
        assert_eq!(model.revision(), 0);
    }

    #[test]
    fn utf16_substring_adjustment_handles_surrogate_pair_without_panics() {
        let model = buffer("a😀b");
        assert_eq!(model.utf16_len(), 4);
        assert_eq!(model.text_for_range(2..3), Some(("😀".into(), 1..3)));
        assert_eq!(model.text_for_range(2..2), Some((String::new(), 1..1)));
        assert_eq!(model.text_for_range(5..6), None);
        assert_eq!(model.text_for_range(Range { start: 3, end: 1 }), None);
    }

    #[test]
    fn native_range_replacement_expands_to_grapheme_not_scalar_fragment() {
        let mut model = buffer("Ae\u{301}👩‍🚀B");
        assert_eq!(model.select_utf16(2..3), Effect::Preview);
        assert_eq!(model.selected_text().as_deref(), Some("e\u{301}"));
        assert_eq!(model.replace(Some(4..5), "C"), Effect::Committed);
        assert_eq!(model.committed_text(), "Ae\u{301}CB");
        assert_eq!(model.replace(Some(100..101), "bad"), Effect::Rejected);
        assert_eq!(model.committed_text(), "Ae\u{301}CB");
    }

    #[test]
    fn preedit_replacing_selection_is_not_a_committed_query() {
        let mut model = buffer("red blue");
        assert_eq!(model.select_utf16(4..8), Effect::Preview);
        assert_eq!(model.preedit(None, "青", Some(0..1)), Effect::Preview);
        assert_eq!(model.visible_text(), "red 青");
        assert_eq!(model.committed_text(), "red blue");
        assert_eq!(model.marked_utf16(), Some(4..5));
        assert_eq!(model.selected_utf16(), Some(4..5));
        assert_eq!(model.revision(), 0);
        assert_eq!(model.preedit(None, "青色", Some(2..2)), Effect::Preview);
        assert_eq!(model.visible_text(), "red 青色");
        assert_eq!(model.committed_text(), "red blue");
        assert_eq!(model.selected_utf16(), Some(6..6));
        assert_eq!(model.replace(None, "青色"), Effect::Committed);
        assert_eq!(model.committed_text(), "red 青色");
        assert!(!model.composing());
        assert_eq!(model.revision(), 1);
        assert_eq!(model.undo(false), Effect::Committed);
        assert_eq!(model.committed_text(), "red blue");
        assert_eq!(model.selection().range(), 4..8);
    }

    #[test]
    fn unmark_empty_commit_and_empty_preedit_cancel_restore_original_selection() {
        for method in 0..3 {
            let mut model = buffer("sample");
            assert_eq!(model.select_utf16(1..4), Effect::Preview);
            assert_eq!(model.preedit(None, "日本語", None), Effect::Preview);
            let effect = match method {
                0 => model.cancel_preedit(),
                1 => model.replace(model.marked_utf16(), ""),
                _ => model.preedit(None, "", None),
            };
            assert_eq!(effect, Effect::Preview);
            assert_eq!(model.visible_text(), "sample");
            assert_eq!(model.committed_text(), "sample");
            assert_eq!(model.selection().range(), 1..4);
            assert_eq!(model.revision(), 0);
            assert!(!model.composing());
        }
    }

    #[test]
    fn marked_combining_bytes_replace_exactly_without_deleting_neighboring_base() {
        let mut model = buffer("a");
        assert_eq!(model.preedit(None, "\u{301}", None), Effect::Preview);
        assert_eq!(model.visible_text(), "a\u{301}");
        assert_eq!(model.marked_bytes(), Some(1..3));
        assert_eq!(model.preedit(model.marked_utf16(), "\u{308}", None), Effect::Preview);
        assert_eq!(model.visible_text(), "a\u{308}");
        assert_eq!(model.replace(None, "b"), Effect::Committed);
        assert_eq!(model.committed_text(), "ab");
    }

    #[test]
    fn relative_ime_selection_is_utf16_without_splitting_surrogates() {
        let mut model = buffer("a");
        assert_eq!(model.preedit(None, "😀e\u{301}", Some(1..3)), Effect::Preview);
        assert_eq!(model.visible_text(), "a😀e\u{301}");
        assert_eq!(model.selected_utf16(), Some(1..4));
        assert_eq!(model.select_utf16(2..2), Effect::Preview);
        assert_eq!(model.selected_utf16(), Some(1..1));
        assert_eq!(model.committed_text(), "a");
    }

    #[test]
    fn invalid_preedit_and_committed_ranges_leave_existing_draft_intact() {
        let mut model = buffer("A");
        assert_eq!(model.preedit(None, "中", None), Effect::Preview);
        assert_eq!(model.preedit(Some(20..22), "X", None), Effect::Rejected);
        assert_eq!(model.replace(Some(20..22), "X"), Effect::Rejected);
        assert_eq!(model.visible_text(), "A中");
        assert_eq!(model.committed_text(), "A");
        assert!(model.composing());
    }

    #[test]
    fn single_line_normalization_preserves_non_latin_and_zwj() {
        let mut model = buffer("");
        assert_eq!(model.replace(None, "a\r\nb\tc\n日\u{2028}本\0👩‍🚀"), Effect::Committed);
        assert_eq!(model.committed_text(), "a b c 日 本👩‍🚀");
        assert!(!model.visible_text().contains('\n'));
        let selection = model.selection();
        assert_eq!(model.replace(None, "\0\u{7}"), Effect::Rejected);
        assert_eq!(model.selection(), selection);
    }

    #[test]
    fn cap_is_scalar_compatible_and_never_splits_grapheme_or_deletes_selection_on_rejection() {
        let original = "x".repeat(99);
        let mut model = buffer(&original);
        assert_eq!(model.replace(None, "👩‍🚀"), Effect::Rejected);
        assert_eq!(model.committed_text(), original);
        assert_eq!(model.select_utf16(98..99), Effect::Preview);
        assert_eq!(model.replace(None, "👩‍🚀"), Effect::Rejected);
        assert_eq!(model.selected_text().as_deref(), Some("x"));
        assert_eq!(model.replace(None, "e\u{301}"), Effect::Committed);
        assert_eq!(model.committed_text().chars().count(), 100);
        assert!(model.committed_text().ends_with("e\u{301}"));
        assert_eq!(model.replace(None, "a"), Effect::Rejected);
    }

    #[test]
    fn oversized_insert_keeps_existing_suffix_and_only_whole_clusters() {
        let mut model = buffer("prefixSUFFIX");
        assert_eq!(model.select_utf16(6..6), Effect::Preview);
        let text = "e\u{301}".repeat(500);
        assert_eq!(model.replace(None, &text), Effect::Committed);
        assert!(model.committed_text().starts_with("prefix"));
        assert!(model.committed_text().ends_with("SUFFIX"));
        assert_eq!(model.committed_text().chars().count(), 100);
        assert_eq!(model.committed_text().graphemes(true).filter(|g| *g == "e\u{301}").count(), 44);
    }

    #[test]
    fn long_combining_cluster_cannot_be_partially_inserted() {
        let mut model = buffer("A");
        assert_eq!(model.select_all(), Effect::Preview);
        let giant = format!("a{}", "\u{301}".repeat(10_000));
        assert_eq!(model.replace(None, &giant), Effect::Rejected);
        assert_eq!(model.committed_text(), "A");
        assert_eq!(model.selected_text().as_deref(), Some("A"));
    }

    #[test]
    fn undo_redo_is_query_only_and_preedit_is_not_an_undo_entry() {
        let mut model = buffer("a");
        assert_eq!(model.replace(None, "b"), Effect::Committed);
        assert_eq!(model.preedit(None, "仮", None), Effect::Preview);
        assert_eq!(model.undo(false), Effect::Rejected);
        assert_eq!(model.cancel_preedit(), Effect::Preview);
        assert_eq!(model.undo(false), Effect::Committed);
        assert_eq!(model.committed_text(), "a");
        assert_eq!(model.undo(true), Effect::Committed);
        assert_eq!(model.committed_text(), "ab");
        assert_eq!(model.undo(false), Effect::Committed);
        assert_eq!(model.replace(None, "c"), Effect::Committed);
        assert_eq!(model.undo(true), Effect::Unchanged);
        assert_eq!(model.committed_text(), "ac");
    }

    #[test]
    fn host_reconciliation_preserves_matching_draft_and_rejects_stale_history() {
        let mut model = buffer("a");
        assert_eq!(model.replace(None, "b"), Effect::Committed);
        assert_eq!(model.preedit(None, "字", None), Effect::Preview);
        assert_eq!(model.reconcile("ab"), Effect::Unchanged);
        assert!(model.composing());
        assert_eq!(model.reconcile("host"), Effect::Preview);
        assert_eq!(model.committed_text(), "host");
        assert!(!model.composing());
        assert_eq!(model.undo(false), Effect::Unchanged);
        assert_eq!(model.revision(), 2);
    }

    #[test]
    fn revoked_modal_owner_cannot_edit_read_selection_or_touch_replacement_owner() {
        let permit = EditorPermit::new(OWNER);
        let mut stale = QueryBuffer::new(permit.clone(), "old");
        assert_eq!(stale.select_byte(1, true), Effect::Preview);
        let selection = stale.selection();
        assert!(selection.reversed());
        assert_eq!(stale.preedit(None, "仮🎨", Some(1..3)), Effect::Preview);
        assert_eq!(stale.visible_text(), "o仮🎨");
        assert_eq!(stale.marked_utf16(), Some(1..4));
        assert_eq!(stale.selected_utf16(), Some(2..4));
        permit.revoke();
        assert!(!stale.permit().is_live());
        assert_eq!(stale.visible_text(), "old", "retired draft visible");
        assert_eq!(stale.selection(), selection, "retired draft selection");
        assert_eq!(stale.selected_utf16(), Some(1..3));
        assert_eq!(stale.marked_bytes(), None, "retired draft marked");
        assert!(!stale.composing(), "retired draft composing");
        assert_eq!(stale.revision(), 0);
        assert_eq!(stale.replace(None, "late"), Effect::Rejected);
        assert_eq!(stale.preedit(None, "後", None), Effect::Rejected);
        assert_eq!(stale.select_all(), Effect::Rejected);
        assert_eq!(stale.text_for_range(0..3), None);
        assert_eq!(stale.selected_text(), None);
        assert_eq!(stale.reconcile("late"), Effect::Rejected);
        assert_eq!(stale.cancel_preedit(), Effect::Preview);
        assert_eq!(stale.committed_text(), "old");
        let mut fresh = QueryBuffer::new(EditorPermit::new(NEXT_OWNER), "new");
        assert_eq!(fresh.replace(None, "!"), Effect::Committed);
        assert_eq!(fresh.change(), QueryEdit { owner: NEXT_OWNER, revision: 1, query: "new!".into() });
    }

    #[test]
    fn layer_name_preserves_exact_original_256_scalars_beyond_query_limit() -> Result<(), EditorInitError> {
        let original = format!("  {}👩‍🚀e\u{301} ", "界".repeat(248));
        assert_eq!(original.chars().count(), MAX_LAYER_NAME_SCALARS);
        let permit = EditorPermit::new(OWNER);
        let draft = LayerNameDraft::prepare(permit.clone(), &original)?;
        let model = draft.buffer;
        assert!(model.permit().same_instance(&permit));
        assert_eq!(model.committed_name().map(str::as_bytes), Some(original.as_bytes()));
        assert_eq!(model.visible_text().as_bytes(), original.as_bytes());
        assert_eq!(model.revision(), 0);
        assert_eq!(model.selection(), Selection::caret(original.len()));
        assert_eq!(model.local_edit(Effect::Unchanged), None);
        // The original query constructor still behaves exactly as before.
        let query = buffer(&original);
        assert_eq!(query.committed_name(), None);
        assert_eq!(query.committed_text().chars().count(), MAX_QUERY_SCALARS);
        assert!(query.committed_text().starts_with("  "));
        Ok(())
    }

    #[test]
    fn layer_name_constructor_refuses_initial_text_it_cannot_preserve() {
        let permit = EditorPermit::new(OWNER);
        for input in ["a\rb", "a\nb", "a\tb", "a\0b", "a\u{85}b", "a\u{2028}b", "a\u{2029}b"] {
            assert_eq!(LayerNameDraft::prepare(permit.clone(), input).err(), Some(EditorInitError::UnsupportedText),);
        }
        assert_eq!(LayerNameDraft::prepare(permit.clone(), &"界".repeat(257)).err(), Some(EditorInitError::TooLong),);
        assert_eq!(
            LayerNameDraft::prepare(permit.clone(), &format!("a{}", "\u{301}".repeat(10_000))).err(),
            Some(EditorInitError::TooLong),
        );
        // Constructor validation must not revoke the controller's lease.
        assert!(permit.is_live());
        permit.revoke();
        assert_eq!(LayerNameDraft::prepare(permit, "name").err(), Some(EditorInitError::Revoked));
    }

    #[test]
    fn layer_name_overflow_and_unsupported_input_refuse_whole_paste_or_ime_edit() -> Result<(), EditorInitError> {
        let original = format!("{}Z", "界".repeat(255));
        let mut model = LayerNameDraft::prepare(EditorPermit::new(OWNER), &original)?.buffer;
        assert_eq!(model.select_utf16(255..256), Effect::Preview);
        let selection = model.selection();
        for input in ["AB", "👩‍🚀", "a\u{301}", "a\nb", "a\u{2028}", "\0"] {
            let effect = model.replace(None, input);
            assert_eq!(effect, Effect::Rejected);
            assert_eq!(model.local_edit(effect), None);
            assert_eq!(model.committed_name(), Some(original.as_str()));
            assert_eq!(model.selection(), selection);
            assert_eq!(model.revision(), 0);
        }
        assert_eq!(model.preedit(None, "仮", None), Effect::Preview);
        assert_eq!(model.committed_name(), None);
        let visible = model.visible_text().to_owned();
        let effect = model.preedit(None, "長い", None);
        assert_eq!(effect, Effect::Rejected);
        assert_eq!(model.local_edit(effect), None);
        assert!(model.composing());
        assert_eq!(model.visible_text(), visible);
        assert_eq!(model.committed_text(), original);
        // Confirm exactly the representable replacement, not the rejected one.
        let effect = model.replace(None, "新");
        assert_eq!(effect, Effect::Committed);
        let expected = format!("{}新", "界".repeat(255));
        assert_eq!(model.committed_name(), Some(expected.as_str()));
        assert_eq!(
            model.local_edit(effect),
            Some(LocalDraftEdit::LayerName(LayerNameEdit { owner: OWNER, revision: 1, name: expected })),
        );
        Ok(())
    }

    #[test]
    fn layer_name_ime_selection_undo_and_query_events_remain_role_scoped() -> Result<(), EditorInitError> {
        let mut name = LayerNameDraft::prepare(EditorPermit::new(OWNER), "Layer 👩‍🚀")?.buffer;
        assert_eq!(name.move_caret(Motion::Left, true), Effect::Preview);
        assert_eq!(name.selected_text().as_deref(), Some("👩‍🚀"));
        let effect = name.preedit(None, "日本", Some(1..2));
        assert_eq!(effect, Effect::Preview);
        assert_eq!(name.local_edit(effect), None);
        assert_eq!(name.committed_name(), None);
        assert_eq!(name.undo(false), Effect::Rejected);
        let effect = name.cancel_preedit();
        assert_eq!(name.local_edit(effect), None);
        assert_eq!(name.committed_name(), Some("Layer 👩‍🚀"));
        let effect = name.replace(None, "日本");
        assert_eq!(effect, Effect::Committed);
        assert_eq!(
            name.local_edit(effect),
            Some(LocalDraftEdit::LayerName(LayerNameEdit { owner: OWNER, revision: 1, name: "Layer 日本".into() })),
        );
        let effect = name.undo(false);
        assert_eq!(name.committed_name(), Some("Layer 👩‍🚀"));
        assert!(matches!(name.local_edit(effect), Some(LocalDraftEdit::LayerName(_))));
        let effect = name.undo(true);
        assert_eq!(name.committed_name(), Some("Layer 日本"));
        assert!(matches!(name.local_edit(effect), Some(LocalDraftEdit::LayerName(_))));
        assert_eq!(name.reconcile("foreign query"), Effect::Rejected);
        assert_eq!(name.committed_name(), Some("Layer 日本"));
        let mut query = buffer("command");
        let effect = query.replace(None, "\nfoo");
        assert_eq!(
            query.local_edit(effect),
            Some(LocalDraftEdit::Query(QueryEdit { owner: OWNER, revision: 1, query: "command foo".into() })),
        );
        assert_eq!(query.committed_name(), None);
        Ok(())
    }

    #[test]
    fn layer_name_same_semantic_id_different_permit_cannot_inherit_a_retired_draft() -> Result<(), EditorInitError> {
        let permit = EditorPermit::new(OWNER);
        let retained = permit.clone();
        let replacement = EditorPermit::new(OWNER);
        assert!(permit.same_instance(&retained));
        assert!(!permit.same_instance(&replacement));
        let mut stale = LayerNameDraft::prepare(retained, "original")?.buffer;
        assert_eq!(stale.preedit(None, "仮", None), Effect::Preview);
        permit.revoke(); // controller cancellation, including before native blur
        assert!(!stale.permit().is_live());
        assert_eq!(stale.committed_name(), None);
        assert_eq!(stale.replace(None, "late"), Effect::Rejected);
        assert_eq!(stale.local_edit(Effect::Committed), None);
        assert_eq!(stale.cancel_preedit(), Effect::Preview);
        assert_eq!(stale.committed_text(), "original");
        let mut fresh = LayerNameDraft::prepare(replacement, "new")?.buffer;
        let effect = fresh.replace(None, "!");
        assert_eq!(
            fresh.local_edit(effect),
            Some(LocalDraftEdit::LayerName(LayerNameEdit { owner: OWNER, revision: 1, name: "new!".into() })),
        );
        assert!(fresh.permit().is_live());
        assert!(!fresh.permit().same_instance(&permit));
        // The two-phase entity constructor must also fail closed if the
        // owner is retired after validation but before native mounting.
        let late = EditorPermit::new(NEXT_OWNER);
        let mut prepared = LayerNameDraft::prepare(late.clone(), "unchanged")?.buffer;
        late.revoke();
        assert_eq!(prepared.committed_name(), None);
        assert_eq!(prepared.replace(None, "lost"), Effect::Rejected);
        assert_eq!(prepared.committed_text(), "unchanged");
        Ok(())
    }

    #[test]
    fn every_selected_utf16_offset_is_valid_and_committed_selection_grapheme_aligned() {
        for text in ["", "Áe\u{301}", "👩‍👩‍👧‍👦🇯🇵", "中文", "العربية", "क्ष"] {
            let mut model = buffer(text);
            for i in 0..=model.utf16_len() {
                for j in i..=model.utf16_len() {
                    assert_ne!(model.select_utf16(i..j), Effect::Rejected);
                    let selection = model.selection();
                    assert!(boundaries(text).any(|position| position == selection.anchor));
                    assert!(boundaries(text).any(|position| position == selection.head));
                    assert!(model.selected_utf16().is_some());
                    assert_eq!(model.committed_text(), text);
                }
            }
        }
    }
}

// --- Native GPUI implementation ---
pub mod native {
    use super::*;
    use gpui::{
        Bounds, ClipboardEntry, ClipboardItem, ContentMask, Context, ElementInputHandler, EntityInputHandler,
        EventEmitter, FocusHandle, KeyDownEvent, MouseButton, Pixels, Point, Role, ShapedLine, Subscription, TextAlign,
        TextRun, UTF16Selection, UnderlineStyle, Window, canvas, div, fill, point, prelude::*, px, rgb, size,
    };
    use std::cell::RefCell;

    // ClipboardItem::text falls back to external file paths in this GPUI
    // version. A search field accepts only an actual plain-string entry.
    fn plain_clipboard(item: &ClipboardItem) -> Option<&str> {
        item.entries().iter().find_map(|entry| match entry {
            ClipboardEntry::String(value) if !value.text().is_empty() => Some(value.text().as_str()),
            ClipboardEntry::String(_) | ClipboardEntry::Image(_) | ClipboardEntry::ExternalPaths(_) => None,
        })
    }

    #[derive(Clone, Debug)]
    pub struct Appearance {
        pub label: String,
        pub placeholder: String,
        pub background: u32,
        pub text: u32,
        pub muted: u32,
        pub selection: u32,
        pub edge: u32,
        pub focused_edge: u32,
    }

    #[derive(Clone)]
    struct Geometry {
        display: String,
        line: ShapedLine,
        inner: Bounds<Pixels>,
        origin: Point<Pixels>,
        scroll: Pixels,
        line_height: Pixels,
    }

    impl Geometry {
        fn point_to_byte(&self, position: Point<Pixels>) -> usize {
            // The native shaped line returns a UTF-8 byte index. Snap to an
            // extended grapheme boundary, never split emoji or combining text.
            let relative_x = (position.x - self.origin.x).max(px(0.));
            let byte = self.line.closest_index_for_x(relative_x);
            let left = floor(&self.display, byte);
            let right = ceil(&self.display, byte);
            if relative_x - self.line.x_for_index(left) > self.line.x_for_index(right) - relative_x {
                right
            } else {
                left
            }
        }

        fn range_bounds(&self, range: Range<usize>) -> Bounds<Pixels> {
            let first = self.origin.x + self.line.x_for_index(range.start);
            let last = self.origin.x + self.line.x_for_index(range.end);
            let right = self.inner.origin.x + self.inner.size.width;
            let left = first.min(last).max(self.inner.origin.x).min(right);
            let end = first.max(last).max(left).min(right);
            Bounds { origin: point(left, self.origin.y), size: size((end - left).max(px(1.)), self.line_height) }
        }
    }

    /// This entity uses the shell-provided semantic ID, one-way permit and
    /// exact native focus handle. The shell subscribes to QueryEdit for a
    /// query, or LayerNameEdit for a layer-name draft. IME preedit, caret
    /// movement and host readback emit neither event.
    pub struct SearchEditor {
        model: QueryBuffer,
        focus: FocusHandle,
        appearance: Appearance,
        geometry: Rc<RefCell<Option<Geometry>>>,
        dragging: bool,
        _blur: Subscription,
        _window_activation: Subscription,
    }

    impl EventEmitter<QueryEdit> for SearchEditor {}
    impl EventEmitter<LayerNameEdit> for SearchEditor {}

    // For a layer-name lease, direct platform text callbacks must not edit a
    // covered/stale field even when GPUI has not delivered its blur yet.
    fn native_window_accepts(purpose: Purpose, window: &Window) -> bool {
        window.is_window_active() && (purpose == Purpose::Query || (window.is_visible() && !window.has_active_prompt()))
    }

    impl SearchEditor {
        pub fn new(
            permit: EditorPermit,
            focus: FocusHandle,
            initial: &str,
            appearance: Appearance,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) -> Self {
            Self::from_model(QueryBuffer::new(permit, initial), focus, appearance, window, cx)
        }

        /// The layer controller supplies an exact original name and a fresh
        /// editor permit. If the single-line 256-scalar field cannot preserve
        /// those bytes, do not mount a silently shortened/normalized draft.
        pub fn new_layer_name(
            permit: EditorPermit,
            focus: FocusHandle,
            initial: &str,
            appearance: Appearance,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) -> Result<Self, EditorInitError> {
            let draft = LayerNameDraft::prepare(permit, initial)?;
            Ok(Self::from_layer_name(draft, focus, appearance, window, cx))
        }

        /// Use the validated draft directly inside cx.new. The same
        /// one-way permit is rechecked by native input and the owning lease;
        /// a permit revoked between preparation and mounting is not revived.
        pub fn from_layer_name(
            draft: LayerNameDraft,
            focus: FocusHandle,
            appearance: Appearance,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) -> Self {
            Self::from_model(draft.buffer, focus, appearance, window, cx)
        }

        fn from_model(
            model: QueryBuffer,
            focus: FocusHandle,
            mut appearance: Appearance,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) -> Self {
            if appearance.label.trim().is_empty() {
                appearance.label = match model.purpose {
                    Purpose::Query => "Find a command",
                    Purpose::LayerName => "Layer name",
                }
                .to_owned();
            }
            let blur = cx.on_blur(&focus, window, |editor, window, cx| editor.end_draft(window, cx));
            let window_activation = cx.observe_window_activation(window, |editor, window, cx| {
                if !window.is_window_active() {
                    editor.end_draft(window, cx);
                }
            });
            Self {
                model,
                focus,
                appearance,
                geometry: Rc::new(RefCell::new(None)),
                dragging: false,
                _blur: blur,
                _window_activation: window_activation,
            }
        }

        pub fn focus_handle(&self) -> &FocusHandle {
            &self.focus
        }

        pub fn permit(&self) -> &EditorPermit {
            self.model.permit()
        }

        /// Query-only compatibility readback. A layer name must never be
        /// interpreted as a command palette, plugin or gallery query.
        pub fn committed_query(&self) -> &str {
            if self.model.purpose == Purpose::Query { self.model.committed_text() } else { "" }
        }

        pub fn is_layer_name(&self) -> bool {
            self.model.purpose == Purpose::LayerName
        }

        /// The controller's explicit commit validates this exact readback,
        /// revision, editor identity and permit, after central activation.
        /// An in-progress native IME draft is not a commit candidate.
        pub fn committed_name(&self) -> Option<&str> {
            self.model.committed_name()
        }

        pub fn revision(&self) -> u64 {
            self.model.revision()
        }

        pub fn composing(&self) -> bool {
            self.model.composing()
        }

        pub fn reconcile_committed(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
            let effect = self.model.reconcile(query);
            self.finish(effect, false, window, cx);
        }

        pub fn revoke(&mut self, window: &mut Window, cx: &mut Context<Self>) {
            self.model.revoke();
            self.dragging = false;
            self.geometry.borrow_mut().take();
            window.notify_text_input_changed(&self.focus);
            cx.notify();
        }

        fn live(&self, window: &Window) -> bool {
            self.model.permit().is_live() && native_window_accepts(self.model.purpose, window)
        }

        fn accepts(&self, window: &Window) -> bool {
            self.live(window) && self.focus.is_focused(window)
        }

        fn end_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
            self.dragging = false;
            let effect = self.model.cancel_preedit();
            self.finish(effect, true, window, cx);
        }

        /// Platform callbacks already know their text/selection transaction.
        /// Application-driven edits additionally notify native text services.
        fn finish(&mut self, effect: Effect, platform: bool, window: &mut Window, cx: &mut Context<Self>) {
            if matches!(effect, Effect::Rejected | Effect::Unchanged) {
                return;
            }
            if !platform {
                window.notify_text_input_changed(&self.focus);
                window.notify_text_selection_changed(&self.focus);
            }
            match self.model.local_edit(effect) {
                Some(LocalDraftEdit::Query(edit)) => cx.emit(edit),
                Some(LocalDraftEdit::LayerName(edit)) => cx.emit(edit),
                None => {}
            }
            cx.notify();
        }

        fn geometry(&self) -> Option<Geometry> {
            self.geometry.borrow().as_ref().filter(|g| g.display == self.model.visible_text()).cloned()
        }

        fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
            if !self.accepts(window) || self.model.composing() || event.prefer_character_input {
                return;
            }
            let stroke = &event.keystroke;
            let mods = stroke.modifiers;
            if mods.alt || mods.function {
                return;
            }
            #[cfg(target_os = "macos")]
            let command = mods.platform && !mods.control;
            #[cfg(not(target_os = "macos"))]
            let command = mods.control && !mods.platform;
            let plain = !mods.control && !mods.platform;
            if command && event.is_held && matches!(stroke.key.as_str(), "a" | "c" | "x" | "v" | "z" | "y") {
                window.prevent_default();
                cx.stop_propagation();
                return;
            }
            let effect = match (command, plain, stroke.key.as_str()) {
                (true, _, "a") if !mods.shift => self.model.select_all(),
                (true, _, "c") if !mods.shift => {
                    if let Some(text) = self.model.selected_text() {
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                    }
                    Effect::Unchanged
                }
                (true, _, "x") if !mods.shift => {
                    if let Some(text) = self.model.selected_text() {
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                        self.model.replace(None, "")
                    } else {
                        Effect::Unchanged
                    }
                }
                (true, _, "v") if !mods.shift => {
                    if let Some(item) = cx.read_from_clipboard()
                        && let Some(text) = plain_clipboard(&item)
                    {
                        self.model.replace(None, text)
                    } else {
                        Effect::Unchanged
                    }
                }
                (true, _, "z") => self.model.undo(mods.shift),
                (true, _, "y") if !mods.shift => self.model.undo(true),
                (_, true, "left") => self.model.move_caret(Motion::Left, mods.shift),
                (_, true, "right") => self.model.move_caret(Motion::Right, mods.shift),
                (_, true, "home") => self.model.move_caret(Motion::Home, mods.shift),
                (_, true, "end") => self.model.move_caret(Motion::End, mods.shift),
                (_, true, "backspace") => self.model.erase(true),
                (_, true, "delete") => self.model.erase(false),
                // Printable input is *only* accepted via native text services.
                // Enter, Escape, Tab and Up/Down belong to the palette/focus
                // router when not composing; do not bind an independent keymap.
                _ => return,
            };
            window.prevent_default();
            cx.stop_propagation();
            self.finish(effect, false, window, cx);
        }
    }

    fn shape_runs(
        text: &str,
        selection: Selection,
        marked: Option<Range<usize>>,
        appearance: &Appearance,
        window: &Window,
    ) -> Vec<TextRun> {
        let selected = selection.range();
        let mut cuts = vec![0, text.len(), selected.start, selected.end];
        if let Some(marked) = &marked {
            cuts.extend([marked.start, marked.end]);
        }
        cuts.sort_unstable();
        cuts.dedup();
        let style = window.text_style();
        cuts.windows(2)
            .filter_map(|pair| {
                let (Some(&start), Some(&end)) = (pair.first(), pair.get(1)) else { return None };
                if start >= end {
                    return None;
                }
                let mut run = style.to_run(end - start);
                run.color = rgb(appearance.text).into();
                run.background_color =
                    (start >= selected.start && end <= selected.end).then(|| rgb(appearance.selection).into());
                run.underline = marked.as_ref().filter(|m| start >= m.start && end <= m.end).map(|_| UnderlineStyle {
                    thickness: px(1.),
                    color: Some(rgb(appearance.focused_edge).into()),
                    wavy: false,
                });
                Some(run)
            })
            .collect()
    }

    impl Render for SearchEditor {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let permit = self.model.permit().clone();
            let id = permit.id();
            let identity = format!("focus-{}-{}", id.owner.0, id.control);
            let display = self.model.visible_text().to_owned();
            let selection = self.model.selection();
            let marked = self.model.marked_bytes();
            let focus = self.focus.clone();
            let focused = self.accepts(window);
            let appearance = self.appearance.clone();
            let previous = Rc::clone(&self.geometry);
            let saved = Rc::clone(&self.geometry);
            let view = cx.entity();
            let active = permit.is_live();
            let purpose = self.model.purpose;
            let paint_permit = permit;
            let appearance_for_shape = appearance.clone();
            let mut root = div()
                .id(identity.clone())
                .accessibility_id(identity)
                .role(match purpose {
                    Purpose::Query => Role::SearchInput,
                    Purpose::LayerName => Role::TextInput,
                })
                .aria_label(appearance.label.clone())
                .aria_value(display.clone())
                .aria_placeholder(appearance.placeholder.clone())
                .w_full()
                .h(px(34.))
                .min_w_0()
                .rounded_md()
                .border_1()
                .border_color(rgb(if focused { appearance.focused_edge } else { appearance.edge }))
                .bg(rgb(appearance.background));
            if active {
                root = root
                    .track_focus(&self.focus)
                    .on_key_down(cx.listener(|editor, event, window, cx| editor.key(event, window, cx)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|editor, event: &gpui::MouseDownEvent, window, cx| {
                            if !editor.live(window) {
                                return;
                            }
                            // GPUI/platform focus routing owns actual focus transfer.
                            // Selection-only pointer interaction never commits a query.
                            if editor.model.composing() {
                                editor.end_draft(window, cx);
                            }
                            if let Some(geometry) = editor.geometry() {
                                editor.dragging = true;
                                let effect = editor
                                    .model
                                    .select_byte(geometry.point_to_byte(event.position), event.modifiers.shift);
                                editor.finish(effect, false, window, cx);
                            }
                            if editor.focus.is_focused(window) {
                                window.request_virtual_keyboard();
                            }
                        }),
                    )
                    .on_mouse_move(cx.listener(|editor, event: &gpui::MouseMoveEvent, window, cx| {
                        if editor.accepts(window)
                            && editor.dragging
                            && event.pressed_button == Some(MouseButton::Left)
                            && let Some(geometry) = editor.geometry()
                        {
                            let effect = editor.model.select_byte(geometry.point_to_byte(event.position), true);
                            editor.finish(effect, false, window, cx);
                        }
                    }))
                    .on_mouse_up(MouseButton::Left, cx.listener(|editor, _, _, _| editor.dragging = false))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(|editor, _, _, _| editor.dragging = false));
            }
            root.child(
                canvas(
                    move |bounds, window, _| {
                        let font_size = px(14.);
                        let line_height = px(20.);
                        let inner = Bounds {
                            origin: point(bounds.origin.x + px(8.), bounds.origin.y),
                            size: size((bounds.size.width - px(16.)).max(px(1.)), bounds.size.height),
                        };
                        let runs = shape_runs(&display, selection, marked, &appearance_for_shape, window);
                        let line = if display.is_empty() {
                            ShapedLine::default()
                        } else {
                            window.text_system().shape_line(display.clone().into(), font_size, &runs, None)
                        };
                        let max_scroll = (line.width() - inner.size.width + px(1.)).max(px(0.));
                        let mut scroll = previous.borrow().as_ref().map_or(px(0.), |g| g.scroll).min(max_scroll);
                        let caret = line.x_for_index(selection.head);
                        if caret < scroll {
                            scroll = caret.max(px(0.));
                        } else if caret > scroll + inner.size.width - px(1.) {
                            scroll = (caret - inner.size.width + px(1.)).min(max_scroll).max(px(0.));
                        }
                        let origin =
                            point(inner.origin.x - scroll, bounds.origin.y + (bounds.size.height - line_height) * 0.5);
                        Geometry { display, line, inner, origin, scroll, line_height }
                    },
                    move |bounds, geometry, window, app| {
                        let is_focused = paint_permit.is_live()
                            && focus.is_focused(window)
                            && native_window_accepts(purpose, window);
                        if is_focused {
                            window.handle_input(&focus, ElementInputHandler::new(bounds, view), app);
                        }
                        let painted =
                            window.with_content_mask(Some(ContentMask { bounds: geometry.inner }), |window| {
                                let painted = if geometry.display.is_empty() {
                                    let placeholder = single_line(&appearance.placeholder);
                                    if placeholder.is_empty() {
                                        true
                                    } else {
                                        let mut run = window.text_style().to_run(placeholder.len());
                                        run.color = rgb(appearance.muted).into();
                                        let line =
                                            window.text_system().shape_line(placeholder.into(), px(14.), &[run], None);
                                        line.paint(
                                            geometry.origin,
                                            geometry.line_height,
                                            TextAlign::Left,
                                            None,
                                            window,
                                            app,
                                        )
                                        .is_ok()
                                    }
                                } else {
                                    geometry
                                        .line
                                        .paint_background(
                                            geometry.origin,
                                            geometry.line_height,
                                            TextAlign::Left,
                                            None,
                                            window,
                                            app,
                                        )
                                        .is_ok()
                                        && geometry
                                            .line
                                            .paint(
                                                geometry.origin,
                                                geometry.line_height,
                                                TextAlign::Left,
                                                None,
                                                window,
                                                app,
                                            )
                                            .is_ok()
                                };
                                if painted && is_focused && selection.range().is_empty() {
                                    let caret = geometry.range_bounds(selection.head..selection.head);
                                    window.paint_quad(fill(caret, rgb(appearance.focused_edge)));
                                }
                                painted
                            });
                        // Do not answer native hit/position requests with a geometry
                        // snapshot for text whose paint failed.
                        *saved.borrow_mut() = painted.then_some(geometry);
                    },
                )
                .size_full(),
            )
        }
    }

    impl EntityInputHandler for SearchEditor {
        fn accepts_text_input(&self, window: &mut Window, _: &mut Context<Self>) -> bool {
            self.accepts(window)
        }

        fn text_for_range(
            &mut self,
            range: Range<usize>,
            adjusted_range: &mut Option<Range<usize>>,
            window: &mut Window,
            _: &mut Context<Self>,
        ) -> Option<String> {
            if !self.accepts(window) {
                return None;
            }
            let (text, adjusted) = self.model.text_for_range(range)?;
            *adjusted_range = Some(adjusted);
            Some(text)
        }

        fn selected_text_range(
            &mut self,
            _ignore_disabled_input: bool,
            window: &mut Window,
            _: &mut Context<Self>,
        ) -> Option<UTF16Selection> {
            if !self.accepts(window) {
                return None;
            }
            Some(UTF16Selection { range: self.model.selected_utf16()?, reversed: self.model.selection().reversed() })
        }

        fn marked_text_range(&self, window: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
            if self.accepts(window) { self.model.marked_utf16() } else { None }
        }

        fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
            // X11/Wayland and pinned macOS discardMarkedText routes use unmark
            // after ending composition. Do not publish an unconfirmed draft.
            self.end_draft(window, cx);
        }

        fn replace_text_in_range(
            &mut self,
            range: Option<Range<usize>>,
            text: &str,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) {
            if self.accepts(window) {
                let effect = self.model.replace(range, text);
                self.finish(effect, true, window, cx);
            }
        }

        fn replace_and_mark_text_in_range(
            &mut self,
            range: Option<Range<usize>>,
            text: &str,
            selection: Option<Range<usize>>,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) {
            if self.accepts(window) {
                let effect = self.model.preedit(range, text, selection);
                self.finish(effect, true, window, cx);
            }
        }

        fn bounds_for_range(
            &mut self,
            units: Range<usize>,
            _: Bounds<Pixels>,
            window: &mut Window,
            _: &mut Context<Self>,
        ) -> Option<Bounds<Pixels>> {
            if !self.accepts(window) {
                return None;
            }
            let geometry = self.geometry()?;
            let range = grapheme_range(self.model.visible_text(), units)?;
            Some(geometry.range_bounds(range))
        }

        fn selection_bounds_for_range(
            &mut self,
            units: Range<usize>,
            bounds: Bounds<Pixels>,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) -> Vec<Bounds<Pixels>> {
            self.bounds_for_range(units, bounds, window, cx).into_iter().collect()
        }

        fn character_index_for_point(
            &mut self,
            position: Point<Pixels>,
            window: &mut Window,
            _: &mut Context<Self>,
        ) -> Option<usize> {
            if !self.accepts(window) {
                return None;
            }
            let byte = self.geometry()?.point_to_byte(position);
            byte_to_utf16(self.model.visible_text(), byte)
        }

        fn set_selected_text_range(&mut self, units: Range<usize>, window: &mut Window, cx: &mut Context<Self>) {
            if self.accepts(window) {
                let effect = self.model.select_utf16(units);
                self.finish(effect, true, window, cx);
            }
        }

        fn text_length_utf16(&mut self, window: &mut Window, _: &mut Context<Self>) -> Option<usize> {
            self.accepts(window).then(|| self.model.utf16_len())
        }

        fn paste(&mut self, item: ClipboardItem, window: &mut Window, cx: &mut Context<Self>) {
            if self.accepts(window)
                && let Some(text) = plain_clipboard(&item)
            {
                let effect = self.model.replace(None, text);
                self.finish(effect, true, window, cx);
            }
        }
    }
}

pub use native::{Appearance, SearchEditor};
