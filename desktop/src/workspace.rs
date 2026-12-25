//! Desktop-native workspaces. No document, plugin, brush or legacy preference
//! mutation here. The store is optional; absent means the original UI.
use egui::{Context, Id, Order, Sense, UiBuilder};
use procraft_core::{BarLayout, PanelLayout, tr};
use std::{
    collections::BTreeMap,
    io::Read as _,
    path::{Path, PathBuf},
    sync::Mutex,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Preset {
    Studio,
    CanvasFocus,
    Color,
    BrushMaterial,
    LayersComposite,
    ReferencePerspective,
    Animation,
    TypeGraphic,
    Texture3d,
    ScientificStudy,
}
impl Preset {
    pub(crate) const ALL: [Self; 10] = [
        Self::Studio,
        Self::CanvasFocus,
        Self::Color,
        Self::BrushMaterial,
        Self::LayersComposite,
        Self::ReferencePerspective,
        Self::Animation,
        Self::TypeGraphic,
        Self::Texture3d,
        Self::ScientificStudy,
    ];
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Studio => "studio",
            Self::CanvasFocus => "canvas-focus",
            Self::Color => "color",
            Self::BrushMaterial => "brush-material",
            Self::LayersComposite => "layers-composite",
            Self::ReferencePerspective => "reference-perspective",
            Self::Animation => "animation",
            Self::TypeGraphic => "type-graphic",
            Self::Texture3d => "3d-texture",
            Self::ScientificStudy => "scientific-study",
        }
    }
    fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.key() == key)
    }
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Studio => "Professional Desktop Studio",
            Self::CanvasFocus => "Minimal Canvas-first",
            Self::Color => "Color",
            Self::BrushMaterial => "Brush & material",
            Self::LayersComposite => "Layers & composite",
            Self::ReferencePerspective => "Reference & perspective",
            Self::Animation => "Animation",
            Self::TypeGraphic => "Type & graphic",
            Self::Texture3d => "3D & texture",
            Self::ScientificStudy => "Scientific study",
        }
    }
    fn help(self) -> &'static str {
        match self {
            Self::Studio => "Right Layers/Brushes tab desk and ordinary tool rail.",
            Self::CanvasFocus => "No open desk; top commands remain. Side rail can be restored.",
            Self::Color => "Actual floating Color panel on the right; palette and Munsell controls.",
            Self::BrushMaterial => "Left brush library, clear right drawing area.",
            Self::LayersComposite => "Wide right Layers panel and direct adjustment access.",
            Self::ReferencePerspective => {
                "Left Canvas actions, folded color access. Reference and guide remain the artwork's own choices."
            }
            Self::Animation => "Compact right Layers desk; use existing Animation Assist only if wanted.",
            Self::TypeGraphic => "Left Actions and Adjustments tab group. No text or tool change.",
            Self::Texture3d => "Left brush/layer tabs and folded color. Model tools require an actual model.",
            Self::ScientificStudy => {
                "Color on the left and folded right actions; open existing View study/Scientific Atelier when needed."
            }
        }
    }
    fn factory(self) -> Snapshot {
        // Actual existing panel grammar; no synthetic inspectors or automatic
        // document mode. Portrait starts folded to keep the canvas usable.
        let (panels, sidebar) = match self {
            Self::Studio => {
                ("layers 1 P 1 0.12 400 520 1 tr L 1 0.08 400 520 0 tr;brushes 1;tabs *layers brushes", true)
            }
            Self::CanvasFocus => ("", false),
            Self::Color => ("colours 1 P 1 0.12 260 351 1 tr L 1 0.08 260 351 0 tr", true),
            Self::BrushMaterial => ("brushes 1 P 0 0.12 400 600 1 lt L 0 0.08 400 600 0 lt", true),
            Self::LayersComposite => (
                "layers 1 P 1 0.12 488 520 1 tr L 1 0.08 488 520 0 tr;adjustments 1 P 0 0.15 330 480 1 lt L 0 0.15 330 480 1 lt",
                true,
            ),
            Self::ReferencePerspective => (
                "colours 1 P 1 0.12 260 351 1 tr L 1 0.10 260 351 1 tr;actions 1 P 0 0.12 390 560 1 lt L 0 0.08 390 560 0 lt",
                true,
            ),
            Self::Animation => ("layers 1 P 1 0.12 336 420 1 tr L 1 0.08 336 420 0 tr", true),
            Self::TypeGraphic => {
                ("actions 1 P 0 0.12 390 520 1 lt L 0 0.08 390 520 0 lt;adjustments 1;tabs *actions adjustments", true)
            }
            Self::Texture3d => (
                "layers 1 P 0 0.12 400 520 1 lt L 0 0.08 400 520 0 lt;brushes 1;colours 1 P 1 0.12 260 351 1 tr L 1 0.12 260 351 1 tr;tabs layers *brushes",
                true,
            ),
            Self::ScientificStudy => (
                "colours 1 P 0 0.12 260 351 1 lt L 0 0.08 260 351 0 lt;actions 1 P 1 0.12 390 520 1 tr L 1 0.08 390 520 1 tr",
                false,
            ),
        };
        // Canonicalize using the actual owner, not a second geometry grammar.
        let p = PanelLayout::new();
        p.read_kept(procraft_core::panel_layout_key(), panels.to_owned());
        Snapshot { bars: String::new(), panels: p.kept(), sidebar }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Selection {
    #[default]
    Legacy,
    Builtin(Preset),
    Custom(u64),
}
impl Selection {
    fn encode(self) -> String {
        match self {
            Self::Legacy => "legacy".into(),
            Self::Builtin(p) => p.key().into(),
            Self::Custom(id) => format!("custom:{id}"),
        }
    }
    fn decode(s: &str) -> Option<Self> {
        if s == "legacy" {
            Some(Self::Legacy)
        } else if let Some(p) = Preset::from_key(s) {
            Some(Self::Builtin(p))
        } else {
            let id = s.strip_prefix("custom:")?.parse().ok()?;
            (id != 0).then_some(Self::Custom(id))
        }
    }
    pub(crate) fn native(self) -> bool {
        self != Self::Legacy
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Snapshot {
    pub(crate) bars: String,
    pub(crate) panels: String,
    pub(crate) sidebar: bool,
}
impl Snapshot {
    pub(crate) fn capture(b: &BarLayout, p: &PanelLayout, side: bool) -> Self {
        Self { bars: b.kept(), panels: p.kept(), sidebar: side }
    }
    fn valid(&self) -> bool {
        if self.bars.len() + self.panels.len() > 8192
            || self.bars.chars().chain(self.panels.chars()).any(char::is_control)
        {
            return false;
        }
        // Existing parsers are intentionally lenient for legacy input. New
        // store requires canonical emitted snapshots and valid tab members.
        for row in self.panels.split(';') {
            if let Some(tabs) = row.strip_prefix("tabs ") {
                if tabs
                    .split_whitespace()
                    .any(|w| !matches!(w.trim_start_matches('*'), "layers" | "brushes" | "actions" | "adjustments"))
                {
                    return false;
                }
            }
        }
        let b = BarLayout::new();
        b.read_kept(self.bars.clone());
        let p = PanelLayout::new();
        p.read_kept(procraft_core::panel_layout_key(), self.panels.clone());
        b.kept() == self.bars && p.kept() == self.panels
    }
    fn fields(&self) -> String {
        format!("{} {} {}", u8::from(self.sidebar), hex(&self.bars), hex(&self.panels))
    }
    fn parse(side: &str, bars: &str, panels: &str) -> Option<Self> {
        let sidebar = match side {
            "0" => false,
            "1" => true,
            _ => return None,
        };
        let v = Self { bars: unhex(bars)?, panels: unhex(panels)?, sidebar };
        v.valid().then_some(v)
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Custom {
    name: String,
    saved: Snapshot,
    draft: Option<Snapshot>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Book {
    selected: Selection,
    next: u64,
    working: BTreeMap<Preset, Snapshot>,
    custom: BTreeMap<u64, Custom>,
}
impl Default for Book {
    fn default() -> Self {
        Self { selected: Selection::Legacy, next: 1, working: BTreeMap::new(), custom: BTreeMap::new() }
    }
}
const LIMIT: usize = 512 * 1024;
const MAX_CUSTOM: usize = 16;
const WIRE_ERR: &str = "Invalid or unsupported saved workspace book; existing file was not changed.";
fn hex(s: &str) -> String {
    if s.is_empty() {
        return "-".into();
    }
    use std::fmt::Write as _;
    let mut out = String::with_capacity(s.len() * 2);
    for byte in s.bytes() {
        let _ = write!(out, "{byte:02x}");
    }
    out
}
fn unhex(s: &str) -> Option<String> {
    if s == "-" {
        return Some(String::new());
    }
    if s.len() > 16384 || s.len() % 2 != 0 || !s.bytes().all(|v| v.is_ascii_hexdigit() && !v.is_ascii_uppercase()) {
        return None;
    }
    let bytes =
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok()).collect::<Option<Vec<_>>>()?;
    String::from_utf8(bytes).ok()
}
fn name_ok(s: &str) -> bool {
    !s.is_empty()
        && s == s.trim()
        && s.chars().count() <= 40
        && !s.chars().any(char::is_control)
        && !Preset::ALL.into_iter().any(|p| p.label().eq_ignore_ascii_case(s) || p.key().eq_ignore_ascii_case(s))
        && !s.eq_ignore_ascii_case("legacy")
}
impl Book {
    fn snapshot(&self, key: Selection) -> Option<Snapshot> {
        match key {
            Selection::Legacy => None,
            Selection::Builtin(p) => Some(self.working.get(&p).cloned().unwrap_or_else(|| p.factory())),
            Selection::Custom(id) => self.custom.get(&id).map(|v| v.draft.as_ref().unwrap_or(&v.saved).clone()),
        }
    }
    fn keep(&mut self, current: &Snapshot) -> Result<(), String> {
        if !current.valid() {
            return Err("Current layout cannot be saved as a canonical workspace.".into());
        }
        match self.selected {
            Selection::Legacy => {}
            Selection::Builtin(p) => {
                self.working.insert(p, current.clone());
            }
            Selection::Custom(id) => {
                let v = self.custom.get_mut(&id).ok_or(WIRE_ERR)?;
                v.draft = (current != &v.saved).then_some(current.clone());
            }
        }
        Ok(())
    }
    fn encode(&self) -> String {
        let mut out = format!("WORKSPACE/1 {} {}\n", self.next, self.selected.encode());
        for (p, s) in &self.working {
            out.push_str(&format!("B {} {}\n", p.key(), s.fields()));
        }
        for (id, v) in &self.custom {
            out.push_str(&format!("C {id} {} {}\n", hex(&v.name), v.saved.fields()));
            if let Some(d) = &v.draft {
                out.push_str(&format!("D {id} {}\n", d.fields()));
            }
        }
        out
    }
    fn decode(s: &str) -> Result<Self, String> {
        let parse = || -> Option<Self> {
            if s.len() > LIMIT {
                return None;
            }
            let mut lines = s.lines();
            let first = lines.next()?.split_whitespace().collect::<Vec<_>>();
            let ["WORKSPACE/1", serial, selected] = first.as_slice() else { return None };
            let next = serial.parse().ok()?;
            if next == 0 {
                return None;
            }
            let selected = Selection::decode(selected)?;
            let mut v = Self { next, selected, ..Self::default() };
            for row in lines {
                let row = row.split_whitespace().collect::<Vec<_>>();
                match row.as_slice() {
                    ["B", key, side, bars, panels] => {
                        if v.working.insert(Preset::from_key(key)?, Snapshot::parse(side, bars, panels)?).is_some() {
                            return None;
                        }
                    }
                    ["C", id, name, side, bars, panels] => {
                        let id = id.parse().ok()?;
                        let name = unhex(name)?;
                        if id == 0
                            || id >= next
                            || !name_ok(&name)
                            || v.custom.len() >= MAX_CUSTOM
                            || v.custom.values().any(|c| c.name.eq_ignore_ascii_case(&name))
                        {
                            return None;
                        }
                        if v.custom
                            .insert(id, Custom { name, saved: Snapshot::parse(side, bars, panels)?, draft: None })
                            .is_some()
                        {
                            return None;
                        }
                    }
                    ["D", id, side, bars, panels] => {
                        let c = v.custom.get_mut(&id.parse().ok()?)?;
                        let draft = Snapshot::parse(side, bars, panels)?;
                        if c.draft.is_some() || draft == c.saved {
                            return None;
                        }
                        c.draft = Some(draft);
                    }
                    _ => return None,
                }
            }
            if matches!(selected,Selection::Custom(id) if !v.custom.contains_key(&id)) {
                return None;
            }
            (v.encode() == s).then_some(v)
        };
        parse().ok_or_else(|| WIRE_ERR.into())
    }
}
/// Read, validate, merge an explicit changed record, then atomically publish
/// with one process-local lock. Same-target stale edits refuse. No claim of
/// inter-process locking; unrelated keys within this process are preserved.
static STORE_LOCK: Mutex<()> = Mutex::new(());
fn read(path: &Path) -> Result<Book, String> {
    let file = match std::fs::File::open(path) {
        Ok(v) => v,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Book::default()),
        Err(e) => return Err(e.to_string()),
    };
    if !file.metadata().map_err(|e| e.to_string())?.is_file() {
        return Err(WIRE_ERR.into());
    }
    let mut bytes = Vec::new();
    file.take((LIMIT + 1) as u64).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    let s = String::from_utf8(bytes).map_err(|_| WIRE_ERR)?;
    Book::decode(&s)
}
fn changed<T: Clone + PartialEq>(was: &T, ours: &T, theirs: &mut T) -> Result<(), String> {
    if was != ours {
        if theirs != was && theirs != ours {
            return Err("Workspace changed in another window; reload before replacing it.".into());
        }
        *theirs = ours.clone();
    }
    Ok(())
}
fn map_changed<K: Ord + Clone, V: Clone + PartialEq>(
    was: &BTreeMap<K, V>,
    ours: &BTreeMap<K, V>,
    theirs: &mut BTreeMap<K, V>,
) -> Result<(), String> {
    for key in was.keys().chain(ours.keys()).collect::<std::collections::BTreeSet<_>>() {
        let (a, b, c) = (was.get(key), ours.get(key), theirs.get(key));
        if a == b {
            continue;
        }
        if c != a && c != b {
            return Err("Workspace changed in another window; reload before replacing it.".into());
        }
        if let Some(v) = b {
            theirs.insert(key.clone(), v.clone());
        } else {
            theirs.remove(key);
        }
    }
    Ok(())
}
fn commit(path: &Path, old: &Book, next: &Book) -> Result<Book, String> {
    let _held = STORE_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if !path.exists() && old != &Book::default() {
        return Err("Workspace file disappeared; reload before writing.".into());
    }
    let mut joined = read(path)?;
    changed(&old.selected, &next.selected, &mut joined.selected)?;
    changed(&old.next, &next.next, &mut joined.next)?;
    map_changed(&old.working, &next.working, &mut joined.working)?;
    map_changed(&old.custom, &next.custom, &mut joined.custom)?;
    let wire = joined.encode();
    Book::decode(&wire)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    crate::files::write_whole(path, wire.as_bytes()).map_err(|e| e.to_string())?;
    Ok(joined)
}
#[derive(Clone, Debug)]
pub(crate) enum Command {
    Select(Selection),
    SaveAs(String),
    Replace(u64),
    Rename(u64, String),
    Delete(u64),
    Reset,
    Reload,
}
pub(crate) struct Apply {
    pub selected: Selection,
    pub snapshot: Option<Snapshot>,
}
pub(crate) struct Workspaces {
    path: Option<PathBuf>,
    book: Book,
    blocked: bool,
    pub open: bool,
    pub error: Option<String>,
    name: String,
    confirm: Option<Command>,
    #[cfg(test)]
    pub(crate) preset_rects: Vec<(Selection, egui::Rect)>,
}
impl Default for Workspaces {
    fn default() -> Self {
        Self {
            path: None,
            book: Book::default(),
            blocked: false,
            open: false,
            error: None,
            name: String::new(),
            confirm: None,
            #[cfg(test)]
            preset_rects: Vec::new(),
        }
    }
}
impl Workspaces {
    pub(crate) fn load(path: PathBuf) -> Self {
        match read(&path) {
            Ok(book) => Self { path: Some(path), book, ..Self::default() },
            Err(e) => Self { path: Some(path), blocked: true, error: Some(e), ..Self::default() },
        }
    }
    pub(crate) fn selected(&self) -> Selection {
        self.book.selected
    }
    pub(crate) fn snapshot(&self) -> Option<Snapshot> {
        self.book.snapshot(self.selected())
    }
    pub(crate) fn persist(&mut self, snapshot: &Snapshot) -> Result<(), String> {
        if !self.selected().native() {
            return Ok(());
        }
        let mut next = self.book.clone();
        next.keep(snapshot)?;
        if next == self.book {
            return Ok(());
        }
        self.publish(next)
    }
    fn publish(&mut self, next: Book) -> Result<(), String> {
        if self.blocked {
            return Err(WIRE_ERR.into());
        }
        Book::decode(&next.encode())?;
        // A second window's selected field is its global last-used choice,
        // not authority to switch our currently visible interface unseen.
        let selected = next.selected;
        let mut joined = if let Some(path) = &self.path { commit(path, &self.book, &next)? } else { next };
        joined.selected = selected;
        self.book = joined;
        Ok(())
    }
    pub(crate) fn execute(&mut self, cmd: Command, current: &Snapshot) -> Result<Apply, String> {
        if matches!(cmd, Command::Reload) {
            if let Some(path) = &self.path {
                self.book = read(path)?;
                self.blocked = false;
            }
            return Ok(Apply { selected: self.selected(), snapshot: self.snapshot() });
        }
        if self.blocked {
            return Err(WIRE_ERR.into());
        }
        let mut next = self.book.clone();
        if next.selected.native() {
            next.keep(current)?;
        }
        match cmd {
            Command::Select(key) => {
                if key.native() && next.snapshot(key).is_none() {
                    return Err("Unknown workspace.".into());
                }
                next.selected = key;
            }
            Command::SaveAs(name) => {
                let name = name.trim().to_owned();
                if !name_ok(&name)
                    || next.custom.values().any(|v| v.name.eq_ignore_ascii_case(&name))
                    || next.custom.len() >= MAX_CUSTOM
                {
                    return Err("Choose a unique workspace name (up to 40 characters); maximum 16.".into());
                }
                if !current.valid() {
                    return Err(WIRE_ERR.into());
                }
                let id = next.next;
                next.next = id.checked_add(1).ok_or(WIRE_ERR)?;
                next.custom.insert(id, Custom { name, saved: current.clone(), draft: None });
                next.selected = Selection::Custom(id);
            }
            Command::Replace(id) => {
                if next.selected != Selection::Custom(id) || !current.valid() {
                    return Err("Apply the saved workspace before replacing it.".into());
                }
                let v = next.custom.get_mut(&id).ok_or(WIRE_ERR)?;
                v.saved = current.clone();
                v.draft = None;
            }
            Command::Rename(id, name) => {
                let name = name.trim().to_owned();
                if !name_ok(&name)
                    || next.custom.iter().any(|(&other, v)| other != id && v.name.eq_ignore_ascii_case(&name))
                {
                    return Err("Choose a unique workspace name.".into());
                }
                next.custom.get_mut(&id).ok_or(WIRE_ERR)?.name = name;
            }
            Command::Delete(id) => {
                if next.custom.remove(&id).is_none() {
                    return Err("Unknown workspace.".into());
                }
                if next.selected == Selection::Custom(id) {
                    next.selected = Selection::Builtin(Preset::Studio);
                }
            }
            Command::Reset => match next.selected {
                Selection::Legacy => return Err("Legacy layouts remain in Edit Layout.".into()),
                Selection::Builtin(p) => {
                    next.working.remove(&p);
                }
                Selection::Custom(id) => {
                    next.custom.get_mut(&id).ok_or(WIRE_ERR)?.draft = None;
                }
            },
            Command::Reload => return Err(WIRE_ERR.into()),
        }
        self.publish(next)?;
        Ok(Apply { selected: self.selected(), snapshot: self.snapshot() })
    }
    /// Only geometry commands are emitted. Caller verifies native tool/input
    /// safety and applies after persisting. No code here can edit artwork.
    pub(crate) fn show(
        &mut self,
        ctx: &Context,
        appearance: &mut crate::studio_skin::AppearancePrefs,
    ) -> Option<Command> {
        let screen = ctx.content_rect();
        let mut result = None;
        #[cfg(test)]
        self.preset_rects.clear();
        if !ctx.egui_wants_keyboard_input() && crate::ui::escape(ctx) {
            self.open = false;
            self.confirm = None;
            return None;
        }
        egui::Area::new(Id::unique("desktop workspaces")).fixed_pos(screen.min).order(Order::Foreground).show(
            ctx,
            |ui| {
                ui.allocate_rect(screen, Sense::click());
                ui.painter().rect_filled(screen, 0., ui.visuals().panel_fill);
                let pad = (screen.width().min(screen.height()) * 0.025).clamp(2., 16.);
                let body = screen.shrink(pad);
                ui.scope_builder(UiBuilder::new().max_rect(body), |ui| {
                    ui.set_clip_rect(body.intersect(ui.clip_rect()));
                    ui.horizontal(|ui| {
                        ui.heading(tr("Workspaces"));
                        if ui.button(tr("Close")).clicked() {
                            self.open = false;
                            self.confirm = None;
                        }
                    });
                    ui.small(tr(
                        "Choose a desk without changing the painting or tools. Each desk keeps its own layout.",
                    ));
                    if let Some(e) = &self.error {
                        ui.label(e);
                    }
                    egui::ScrollArea::vertical().max_height((body.bottom() - ui.cursor().top()).max(1.)).show(
                        ui,
                        |ui| {
                            let legacy =
                                ui.selectable_label(self.selected() == Selection::Legacy, tr("Legacy interface"));
                            #[cfg(test)]
                            self.preset_rects.push((Selection::Legacy, legacy.rect));
                            if legacy.clicked() {
                                result = Some(Command::Select(Selection::Legacy));
                            }
                            for p in Preset::ALL {
                                ui.horizontal_wrapped(|ui| {
                                    let response =
                                        ui.selectable_label(self.selected() == Selection::Builtin(p), tr(p.label()));
                                    #[cfg(test)]
                                    self.preset_rects.push((Selection::Builtin(p), response.rect));
                                    if response.clicked() {
                                        result = Some(Command::Select(Selection::Builtin(p)));
                                    }
                                    ui.small(tr(p.help()));
                                });
                            }
                            ui.separator();
                            ui.collapsing(tr("Workspace appearance"), |ui| appearance.controls(ui));
                            ui.separator();
                            ui.heading(tr("My workspaces"));
                            let selected = self.selected();
                            let custom: Vec<_> = self.book.custom.iter().map(|(&id, c)| (id, c.name.clone())).collect();
                            for (id, name) in custom {
                                ui.horizontal_wrapped(|ui| {
                                    if ui.selectable_label(selected == Selection::Custom(id), &name).clicked() {
                                        result = Some(Command::Select(Selection::Custom(id)));
                                    }
                                    if ui.button(tr("Rename to entered name")).clicked() {
                                        result = Some(Command::Rename(id, self.name.clone()));
                                    }
                                    if ui.button(tr("Delete")).clicked() {
                                        self.confirm = Some(Command::Delete(id));
                                    }
                                    if selected == Selection::Custom(id) && ui.button(tr("Replace saved")).clicked() {
                                        self.confirm = Some(Command::Replace(id));
                                    }
                                });
                            }
                            ui.text_edit_singleline(&mut self.name);
                            if ui.button(tr("Save current as new workspace")).clicked() {
                                result = Some(Command::SaveAs(self.name.clone()));
                            }
                            if self.selected().native() && ui.button(tr("Reset current workspace")).clicked() {
                                self.confirm = Some(Command::Reset);
                            }
                            if ui.button(tr("Reload saved workspaces")).clicked() {
                                self.confirm = Some(Command::Reload);
                            }
                            if let Some(action) = self.confirm.clone() {
                                ui.separator();
                                ui.label(tr("Confirm this workspace-only change?"));
                                if ui.button(tr("Confirm")).clicked() {
                                    result = Some(action);
                                    self.confirm = None;
                                }
                                if ui.button(tr("Cancel")).clicked() {
                                    self.confirm = None;
                                }
                            }
                        },
                    );
                });
            },
        );
        result
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn snapshot() -> Snapshot {
        Preset::Studio.factory()
    }
    #[test]
    fn native_workspace_exact_ten_factories_and_independent_slots() {
        let mut keys = std::collections::BTreeSet::new();
        let mut layouts = std::collections::BTreeSet::new();
        let mut w = Workspaces::default();
        let legacy = snapshot();
        for p in Preset::ALL {
            assert!(keys.insert(p.key()));
            let f = p.factory();
            assert!(f.valid(), "{p:?}");
            assert!(layouts.insert((f.bars.clone(), f.panels.clone(), f.sidebar)), "duplicate {p:?}");
            let current = w.snapshot().unwrap_or_else(|| legacy.clone());
            let x = w.execute(Command::Select(Selection::Builtin(p)), &current).unwrap();
            assert_eq!(x.snapshot, Some(f.clone()));
            let mut changed = f;
            changed.sidebar = !changed.sidebar;
            w.persist(&changed).unwrap();
        }
        assert_eq!(keys.len(), 10);
        assert_eq!(layouts.len(), 10);
        let reopened = Book::decode(&w.book.encode()).unwrap();
        for p in Preset::ALL {
            assert_ne!(reopened.snapshot(Selection::Builtin(p)).unwrap().sidebar, p.factory().sidebar);
        }
        let current = w.snapshot().unwrap();
        assert!(!w.execute(Command::Select(Selection::Legacy), &current).unwrap().selected.native());
    }
    #[test]
    fn native_workspace_custom_saved_is_immutable_and_wire_fails_closed() {
        let f = snapshot();
        let mut w = Workspaces::default();
        w.execute(Command::SaveAs("Mine".into()), &f).unwrap();
        let Selection::Custom(id) = w.selected() else { panic!("no custom") };
        let mut edited = f.clone();
        edited.sidebar = !edited.sidebar;
        w.persist(&edited).unwrap();
        let custom = w.book.custom.get(&id).unwrap();
        assert_eq!(custom.saved, f);
        assert_eq!(custom.draft, Some(edited.clone()));
        assert!(w.execute(Command::SaveAs("Mine".into()), &edited).is_err());
        w.execute(Command::Reset, &edited).unwrap();
        assert_eq!(w.snapshot(), Some(f.clone()));
        w.execute(Command::Replace(id), &edited).unwrap();
        assert_eq!(w.book.custom.get(&id).unwrap().saved, edited);
        let wire = w.book.encode();
        assert_eq!(Book::decode(&wire).unwrap(), w.book);
        for s in [
            wire.replace("WORKSPACE/1", "WORKSPACE/2"),
            wire.replace("custom:1", "custom:77"),
            format!("{wire}B nope 1 - -\n"),
        ] {
            assert!(Book::decode(&s).is_err());
        }
    }
    #[test]
    fn native_workspace_store_merges_unrelated_and_refuses_stale() {
        let root = std::env::temp_dir().join(format!("procraft-workspace-owner-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let root = Cleanup(root);
        std::fs::create_dir_all(&root.0).unwrap();
        let path = root.0.join("workspaces");
        let original = Book::default();
        let mut a = original.clone();
        let mut b = original.clone();
        a.working.insert(Preset::Studio, Preset::Studio.factory());
        b.working.insert(Preset::Color, Preset::Color.factory());
        commit(&path, &original, &a).unwrap();
        commit(&path, &original, &b).unwrap();
        let both = read(&path).unwrap();
        assert_eq!(both.working.len(), 2);
        let mut one = both.clone();
        one.working.get_mut(&Preset::Studio).unwrap().sidebar = false;
        commit(&path, &both, &one).unwrap();
        let mut stale = both.clone();
        stale.working.remove(&Preset::Studio);
        assert!(commit(&path, &both, &stale).is_err());
        assert_eq!(read(&path).unwrap(), one);
        let mut owner = Workspaces::load(path.clone());
        let before = owner.book.clone();
        std::fs::write(&path, b"broken future workspace").unwrap();
        assert!(owner.execute(Command::Select(Selection::Builtin(Preset::Color)), &snapshot()).is_err());
        assert_eq!(owner.book, before);
        assert_eq!(std::fs::read(&path).unwrap(), b"broken future workspace");
    }
}
