//! Paint-layer controls. Invoke only from the serialized host, after input and
//! returned actions drain. Refresh on role, layer, session, profile or colour
//! invalidation. A snapshot has no authority to change artwork by itself.
mod study;
use menrva_core::{
    CanvasSession, LayerType, NativeAtlasStudyReference, NativeAtlasTarget, PaletteInfo, Palettes, munsell,
    viewing_conditions::{Appearance, ViewingConditions},
};
use std::sync::{Arc, Weak};
pub use study::{AtlasChoice, Channel, ColourError, Paint, Selection, hue_label};

#[derive(Clone, Debug, PartialEq)]
pub enum ColourIntent {
    Browse(u32),
    Swatch(usize),
    Channel(Channel, u8),
    Atlas(usize),
    Notation(String),
    Conditions(ViewingConditions),
    Discard,
    Apply,
    ApplyClipped,
}

#[derive(Clone, Debug)]
pub struct PalettePage {
    pub index: u32,
    pub count: usize,
    pub row: PaletteInfo,
    /// Nominal previews in the same transform as the current colour.
    pub display: Vec<Option<u32>>,
}

#[derive(Clone, Debug)]
pub struct ColourView {
    pub paint: Paint,
    pub profile: String,
    pub current: Option<NativeAtlasStudyReference>,
    pub closest_display: Option<(usize, f64)>,
    pub palette: Option<PalettePage>,
    pub staged: Option<Selection>,
    pub preview_srgb: Option<u32>,
    pub conditions: ViewingConditions,
    pub current_cam: Option<Appearance>,
    pub staged_cam: Option<Appearance>,
}

impl ColourView {
    /// Entering raw channel mode always starts from the brush or its channel draft.
    /// It cannot turn a clipped atlas reference into an unconfirmed channel draft.
    pub fn channels(&self) -> Paint {
        match &self.staged {
            Some(Selection::Channels(paint)) => *paint,
            _ => self.paint,
        }
    }
}

pub struct ColourPanel {
    target: NativeAtlasTarget,
    layer: u64,
    palettes: Option<Weak<Palettes>>,
    view: ColourView,
}

fn paint_layer(session: &CanvasSession) -> Result<u64, ColourError> {
    session
        .layers()
        .into_iter()
        .find(|layer| layer.current && layer.kind == LayerType::Paint)
        .map(|layer| layer.id)
        .ok_or(ColourError::PaintLayerRequired)
}

fn page(owner: &Palettes, index: u32, target: &NativeAtlasTarget) -> Option<PalettePage> {
    let row = owner.palette_info_at(index)?;
    let display = row
        .colors
        .iter()
        .map(|entry| {
            let code = (*entry)?;
            Paint::from_code(code).ok()?;
            target.study_reference(code).map(|s| s.srgb)
        })
        .collect();
    Some(PalettePage { index, count: owner.palette_count(), row, display })
}

impl ColourPanel {
    pub fn read(session: &CanvasSession, palettes: Option<&Arc<Palettes>>) -> Result<Self, ColourError> {
        let layer = paint_layer(session)?;
        let target = session.native_atlas_target();
        let paint = Paint::read(&session.color())?;
        let current = target.study_reference(paint.code());
        let display = current.as_ref().map(|s| s.srgb);
        let conditions = ViewingConditions::default();
        let view = ColourView {
            paint,
            profile: session.profile(),
            current,
            closest_display: display.and_then(munsell::nearest),
            palette: palettes.and_then(|p| page(p, p.default_palette(), &target)),
            staged: None,
            preview_srgb: None,
            conditions,
            current_cam: study::study(display, conditions)?,
            staged_cam: None,
        };
        Ok(Self { layer, target, palettes: palettes.map(Arc::downgrade), view })
    }

    pub fn view(&self) -> &ColourView {
        &self.view
    }

    fn store(&self) -> Result<Arc<Palettes>, ColourError> {
        self.palettes.as_ref().and_then(Weak::upgrade).ok_or(ColourError::MissingPalette)
    }

    fn checked_row(&self) -> Result<&PaletteInfo, ColourError> {
        let selected = self.view.palette.as_ref().ok_or(ColourError::MissingPalette)?;
        if self.store()?.palette_info_at(selected.index).as_ref() != Some(&selected.row) {
            return Err(ColourError::ChangedOwner);
        }
        Ok(&selected.row)
    }

    fn check_owner(&self, session: &CanvasSession) -> Result<(), ColourError> {
        if self.target != session.native_atlas_target()
            || self.layer != paint_layer(session)?
            || Paint::read(&session.color())? != self.view.paint
        {
            return Err(ColourError::ChangedOwner);
        }
        Ok(())
    }

    /// Validate the exact paint destination before sharing an atlas draft.
    pub(crate) fn staged_atlas(&self, session: &CanvasSession) -> Option<usize> {
        let Selection::Atlas(choice) = self.view.staged.as_ref()? else { return None };
        self.check_owner(session).ok()?;
        Some(choice.index)
    }

    fn stage(&mut self, selection: Option<Selection>) -> Result<(), ColourError> {
        let preview = match selection.as_ref() {
            Some(Selection::Atlas(a)) => Some(a.chip.rgb),
            Some(s) => self.target.study_reference(s.paint(false)?.code()).map(|r| r.srgb),
            None => None,
        };
        let cam = study::study(preview, self.view.conditions)?;
        self.view.preview_srgb = preview;
        self.view.staged_cam = cam;
        self.view.staged = selection;
        Ok(())
    }

    /// Local selection, navigation and appearance studies never call set_color.
    /// Apply uses the encoded RGB code, as in the desktop palette and atlas
    /// footers. The profile-managed study transform is never fed back as paint.
    pub fn apply(&mut self, session: &CanvasSession, intent: ColourIntent) -> Result<(), ColourError> {
        self.check_owner(session)?;
        match intent {
            ColourIntent::Browse(i) => {
                let owner = self.store()?;
                let next = page(&owner, i, &self.target).ok_or(ColourError::MissingPalette)?;
                if matches!(&self.view.staged, Some(Selection::Swatch { .. })) {
                    self.stage(None)?;
                }
                self.view.palette = Some(next);
                Ok(())
            }
            ColourIntent::Swatch(slot) => {
                let selection = Selection::swatch(&self.checked_row()?.colors, slot)?;
                self.stage(Some(selection))
            }
            ColourIntent::Channel(channel, value) => {
                let paint = self.view.channels().with_channel(channel, value);
                self.stage(Some(Selection::Channels(paint)))
            }
            ColourIntent::Atlas(i) => self.stage(Some(Selection::Atlas(AtlasChoice::read(i)?))),
            ColourIntent::Notation(text) => self.stage(Some(Selection::Atlas(AtlasChoice::lookup(&text)?))),
            ColourIntent::Conditions(conditions) => {
                let current = study::study(self.view.current.as_ref().map(|s| s.srgb), conditions)?;
                let staged = study::study(self.view.preview_srgb, conditions)?;
                self.view.conditions = conditions;
                self.view.current_cam = current;
                self.view.staged_cam = staged;
                Ok(())
            }
            ColourIntent::Discard => self.stage(None),
            ColourIntent::Apply | ColourIntent::ApplyClipped => {
                if !session.touch_input_quiescent() {
                    return Err(ColourError::Busy);
                }
                let selection = self.view.staged.as_ref().ok_or(ColourError::NoSelection)?;
                if matches!(selection, Selection::Swatch { .. }) {
                    self.checked_row()?;
                }
                let next = selection.paint(intent == ColourIntent::ApplyClipped)?;
                let [r, g, b] = next.components();
                if next != self.view.paint {
                    session.set_color(r, g, b);
                }
                if Paint::read(&session.color()) != Ok(next) {
                    self.stage(None)?;
                    return Err(ColourError::Unconfirmed);
                }
                self.view.paint = next;
                self.view.current = self.target.study_reference(next.code());
                let display = self.view.current.as_ref().map(|s| s.srgb);
                self.view.closest_display = display.and_then(munsell::nearest);
                self.view.current_cam = study::study(display, self.view.conditions)?;
                self.stage(None)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn study_does_not_write_paint_or_transfer_between_canvases() -> Result<(), ColourError> {
        let session = CanvasSession::new(16, 16);
        let other = CanvasSession::new(16, 16);
        let original = session.color();
        let mut panel = ColourPanel::read(&session, None)?;
        let target = session.native_atlas_target();
        let index = munsell::chips().iter().position(|chip| !chip.in_gamut).ok_or(ColourError::InvalidReference)?;
        panel.apply(&session, ColourIntent::Atlas(index))?;
        assert_eq!(panel.staged_atlas(&session), Some(index));
        assert_eq!(panel.staged_atlas(&other), None);
        assert_eq!(panel.apply(&session, ColourIntent::Apply), Err(ColourError::ClippedPreview));
        assert_eq!(panel.apply(&other, ColourIntent::ApplyClipped), Err(ColourError::ChangedOwner));
        let conditions = panel.view().conditions;
        assert_eq!(
            panel.apply(
                &session,
                ColourIntent::Conditions(ViewingConditions { adapting_luminance: f64::INFINITY, ..conditions })
            ),
            Err(ColourError::InvalidConditions)
        );
        assert_eq!(panel.view().conditions, conditions);
        assert!(matches!(&panel.view().staged,Some(Selection::Atlas(a)) if a.index==index));
        assert_eq!(session.color(), original);
        assert!(session.native_atlas_target() == target);
        panel.apply(&session, ColourIntent::Discard)?;
        assert!(panel.view().staged.is_none());
        assert_eq!(panel.staged_atlas(&session), None);
        assert_eq!(session.color(), original);
        Ok(())
    }

    #[test]
    fn explicit_channel_commit_preserves_unselected_precision() -> Result<(), ColourError> {
        let session = CanvasSession::new(16, 16);
        session.set_color(0.1234567, 0.7654321, 0.);
        let mut panel = ColourPanel::read(&session, None)?;
        panel.apply(&session, ColourIntent::Channel(Channel::Blue, 255))?;
        assert_eq!(session.color(), vec![0.1234567, 0.7654321, 0.]);
        panel.apply(&session, ColourIntent::Apply)?;
        assert_eq!(session.color(), vec![0.1234567, 0.7654321, 1.]);
        assert_eq!(panel.apply(&session, ColourIntent::Apply), Err(ColourError::NoSelection));
        panel.apply(&session, ColourIntent::Atlas(0))?;
        session.set_color(0., 0., 0.);
        assert_eq!(panel.staged_atlas(&session), None);
        assert_eq!(panel.apply(&session, ColourIntent::Atlas(0)), Err(ColourError::ChangedOwner));
        Ok(())
    }

    #[test]
    fn changed_swatch_cannot_commit_or_change_default() -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!(
            "gpui-swatch-{}-{}",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
        ));
        std::fs::create_dir(&dir)?;
        let store = Palettes::open(dir.join("swatches.json").to_string_lossy().into_owned());
        let index = store.default_palette();
        store.set_swatch(index, 0, Some(0x35547b));
        let session = CanvasSession::new(16, 16);
        let original = session.color();
        let mut panel = ColourPanel::read(&session, Some(&store))?;
        panel.apply(&session, ColourIntent::Swatch(0))?;
        store.set_swatch(index, 0, Some(0x552200));
        assert_eq!(panel.apply(&session, ColourIntent::Apply), Err(ColourError::ChangedOwner));
        assert_eq!(session.color(), original);
        assert_eq!(store.default_palette(), index);
        drop(store);
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }
}
