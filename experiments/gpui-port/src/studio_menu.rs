//! One deterministic studio menu projection of the existing command catalog.
//! Native OS and in-app menus are mutually exclusive presentations. The same
//! session-checked command owner executes their one-shot typed intents.

use crate::{
    command_palette_model::{self as palette, CommandId, Disabled, Host, Receipt, StudyIntent, Target},
    focus_accessibility::{Control, FocusId, Origin, OwnerEpoch, Role as FocusRole, Scope},
};
use std::{collections::BTreeSet, num::NonZeroU64};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    File,
    Edit,
    View,
    Layer,
    Tools,
    Help,
}

impl Group {
    pub const ALL: [Self; 6] = [Self::File, Self::Edit, Self::View, Self::Layer, Self::Tools, Self::Help];
    pub fn label(self) -> &'static str {
        match self {
            Self::File => "File",
            Self::Edit => "Edit",
            Self::View => "View",
            Self::Layer => "Layer",
            Self::Tools => "Tools",
            Self::Help => "Help",
        }
    }
    fn number(self) -> u64 {
        match self {
            Self::File => 1,
            Self::Edit => 2,
            Self::View => 3,
            Self::Layer => 4,
            Self::Tools => 5,
            Self::Help => 6,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SectionId(u16);

#[derive(Clone, Copy, Debug)]
struct SectionSpec {
    id: SectionId,
    group: Group,
    name: Option<&'static str>,
    ids: &'static [&'static str],
}

macro_rules! section {
    ($id:literal,$group:ident,$name:expr,[$($command:literal),+$(,)?])=>{
        SectionSpec {id:SectionId($id),group:Group::$group,name:$name,ids:&[$($command),+]}
    };
}

// This is presentation grouping, not an independent set of action targets.
// Each ID resolves to its one existing catalog entry, including payload.
const PLAN: &[SectionSpec] = &[
    section!(1, File, None, ["file.new", "file.open", "file.save", "file.save-as", "file.gallery"]),
    section!(2, File, Some("Insert"), ["insert.file", "insert.photo", "insert.private-file", "insert.private-photo"]),
    section!(
        3,
        File,
        Some("Export image"),
        [
            "export.artwork",
            "export.package",
            "export.psd",
            "export.ora",
            "export.pdf",
            "export.jpeg",
            "export.png",
            "export.tiff",
            "export.svg"
        ]
    ),
    section!(4, File, Some("Export layers"), ["export.layers-pdf", "export.layers-png"]),
    section!(
        5,
        File,
        Some("Export model"),
        [
            "export.model-artwork",
            "export.model-usdz",
            "export.model-obj",
            "export.model-jpeg",
            "export.model-png",
            "export.model-tiff",
            "export.model-textures"
        ]
    ),
    section!(
        6,
        File,
        Some("Export animation"),
        ["export.animated-gif", "export.animated-png", "export.animated-mp4", "export.animated-hevc"]
    ),
    section!(
        7,
        File,
        Some("Export model turntable"),
        [
            "export.model-animated-gif",
            "export.model-animated-png",
            "export.model-animated-mp4",
            "export.model-animated-hevc"
        ]
    ),
    section!(8, File, Some("Time-lapse"), ["timelapse.record", "timelapse.replay", "timelapse.export"]),
    section!(9, Edit, None, ["history.undo", "history.redo"]),
    section!(10, Edit, None, ["edit.cut", "edit.copy", "edit.copy-canvas", "edit.paste", "edit.paste-private"]),
    section!(11, Edit, None, ["canvas.crop", "canvas.flip-horizontal", "canvas.flip-vertical"]),
    section!(
        12,
        View,
        None,
        ["view.fit", "view.rotate-clockwise", "view.rotate-counterclockwise", "view.reset-rotation"]
    ),
    section!(13, View, None, ["workspace.layouts", "workspace.edit-layout"]),
    section!(14, View, None, ["panel.actions", "canvas.reference", "canvas.info", "prefs.sidebar", "model.flat"]),
    section!(
        15,
        View,
        Some("View study"),
        [
            "view.study-menu",
            "study.off",
            "study.value3",
            "study.value5",
            "study.value11",
            "study.protan50",
            "study.protan100",
            "study.deutan50",
            "study.deutan100",
            "study.tritan50",
            "study.tritan100"
        ]
    ),
    section!(16, Layer, None, ["panel.layers", "insert.text", "canvas.animation", "canvas.pages"]),
    section!(17, Tools, None, ["tool.paint", "tool.erase", "tool.selection", "tool.transform", "panel.brush"]),
    section!(
        18,
        Tools,
        Some("Color"),
        [
            "panel.color",
            "panel.munsell",
            "panel.palette",
            "color.swap",
            "adjust.hsb",
            "adjust.balance",
            "color.atelier"
        ]
    ),
    section!(19, Tools, Some("Drawing guide"), ["canvas.guide", "canvas.edit-guide"]),
    section!(20, Tools, Some("Model tools"), ["model.paint-through", "model.lighting"]),
    section!(
        21,
        Tools,
        Some("Input settings"),
        ["prefs.cursor", "prefs.pen-buttons", "prefs.pressure", "prefs.gestures"]
    ),
    section!(22, Help, None, ["prefs.shortcuts", "prefs.advanced"]),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    CatalogMismatch,
    DuplicateCommand,
    MissingCommand,
    DuplicateSection,
    EmptySection,
    Exhausted,
    Stale,
    WrongSurface,
    Hidden,
    FocusIdentityCollision,
    Disabled(MenuDisabled),
    NoAction,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuDisabled {
    NoArtwork,
    InactiveWindow,
    NotReady,
    Palette(Disabled),
}

impl MenuDisabled {
    pub fn label(self) -> &'static str {
        match self {
            Self::NoArtwork => "No artwork open",
            Self::InactiveWindow => "Another window owns the commands",
            Self::NotReady => "Canvas input or another mode owns the commands",
            Self::Palette(reason) => reason.label(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NativeCapability {
    #[default]
    Unverified,
    /// Linux GPUI 0.3.0 stores the menu but does not present a native bar.
    StoredOnly,
    /// Only when the shell has qualified actual platform presentation.
    Verified,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    Native,
    InApp,
}

impl Surface {
    pub fn choose(capability: NativeCapability, prefer_native: bool) -> Self {
        if prefer_native && capability == NativeCapability::Verified { Self::Native } else { Self::InApp }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    window: NonZeroU64,
    publication: u64,
    surface: Surface,
}

impl Stamp {
    pub fn surface(self) -> Surface {
        self.surface
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ticket {
    stamp: Stamp,
    id: CommandId,
}

impl Ticket {
    pub fn id(self) -> CommandId {
        self.id
    }
    pub fn surface(self) -> Surface {
        self.stamp.surface
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    NotApplicable,
    Unknown,
    Off,
    On,
}

impl Check {
    fn from_observed(value: Option<bool>) -> Self {
        match value {
            None => Self::Unknown,
            Some(true) => Self::On,
            Some(false) => Self::Off,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObservedTool {
    Paint,
    Erase,
    Other,
}

/// Optional actual observations, never last-command or desired state.
/// A missing bit is not evidence of unchecked/off.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Checks {
    pub tool: Option<ObservedTool>,
    pub animation: Option<bool>,
    pub pages: Option<bool>,
    pub guide: Option<bool>,
    pub reference: Option<bool>,
    pub sidebar: Option<bool>,
    pub time_lapse_recording: Option<bool>,
    pub model_flat: Option<bool>,
    pub paint_through: Option<bool>,
    /// None for unknown or legacy grey view; the latter is not Normal.
    pub study: Option<StudyIntent>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Observation<Owner> {
    pub owner: Owner,
    pub revision: NonZeroU64,
    pub checks: Checks,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Context<Owner> {
    /// Real window/document command-owner token, even in the no-document
    /// gallery. File New/Open still require an explicitly qualified host.
    pub owner: Owner,
    pub revision: NonZeroU64,
    pub active_window: bool,
    pub document_open: bool,
    pub ready: bool,
    pub observed: Option<Observation<Owner>>,
}

impl<Owner: Copy + Eq> Context<Owner> {
    fn current_checks(self) -> Checks {
        self.observed
            .filter(|o| o.owner == self.owner && o.revision == self.revision && self.document_open)
            .map_or_else(Checks::default, |o| o.checks)
    }
}

fn checked(target: Target, checks: Checks) -> Check {
    use palette::{KeyIntent as K, MenuIntent as M};
    match target {
        Target::Key(K::Paint) => Check::from_observed(checks.tool.map(|t| t == ObservedTool::Paint)),
        Target::Key(K::Erase) => Check::from_observed(checks.tool.map(|t| t == ObservedTool::Erase)),
        Target::Menu(M::AnimationAssist) => Check::from_observed(checks.animation),
        Target::Menu(M::PageAssist) => Check::from_observed(checks.pages),
        Target::Menu(M::DrawingGuide) => Check::from_observed(checks.guide),
        Target::Menu(M::Reference) => Check::from_observed(checks.reference),
        Target::Menu(M::SideBar) => Check::from_observed(checks.sidebar),
        Target::Menu(M::TimeLapseRecording) => Check::from_observed(checks.time_lapse_recording),
        Target::Menu(M::ModelFlat) => Check::from_observed(checks.model_flat),
        Target::Menu(M::PaintThrough) => Check::from_observed(checks.paint_through),
        Target::Menu(M::Study(study)) => Check::from_observed(checks.study.map(|s| s == study)),
        _ => Check::NotApplicable,
    }
}

fn availability<Owner: Copy + Eq>(
    context: Context<Owner>,
    command: &palette::Command,
    host: &impl Host<Owner>,
) -> Result<(), MenuDisabled> {
    if !context.active_window {
        return Err(MenuDisabled::InactiveWindow);
    }
    if !context.document_open
        && !matches!(command.target, Target::File(palette::FileIntent::New | palette::FileIntent::Open))
    {
        return Err(MenuDisabled::NoArtwork);
    }
    if !context.ready {
        return Err(MenuDisabled::NotReady);
    }
    palette::availability(host, context.owner, command).map_err(MenuDisabled::Palette)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: CommandId,
    pub target: Target,
    pub label: &'static str,
    pub description: &'static str,
    /// Classic desktop catalog metadata, not a qualified native binding.
    pub shortcut: &'static str,
    pub checked: Check,
    pub available: Result<(), MenuDisabled>,
    ticket: Option<Ticket>,
}

impl Row {
    pub fn ticket(&self) -> Option<Ticket> {
        self.ticket
    }
    pub fn explanation(&self) -> String {
        let mut text = self.description.to_owned();
        // Command availability does not qualify a native accelerator. Keep
        // classic defaults as catalog metadata, out of the current UI.
        if self.checked == Check::Unknown {
            text.push_str(" Current state unconfirmed.");
        }
        if let Err(reason) = self.available {
            text.push_str(&format!(" Unavailable: {}.", reason.label()));
        }
        text
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    pub id: SectionId,
    pub name: Option<&'static str>,
    pub rows: Vec<Row>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Menu {
    pub group: Group,
    pub sections: Vec<Section>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot<Owner> {
    stamp: Stamp,
    owner: Owner,
    revision: NonZeroU64,
    menus: Vec<Menu>,
}

impl<Owner: Copy + Eq> Snapshot<Owner> {
    pub fn stamp(&self) -> Stamp {
        self.stamp
    }
    pub fn owner(&self) -> Owner {
        self.owner
    }
    pub fn menus(&self) -> &[Menu] {
        &self.menus
    }
    pub fn menu(&self, group: Group) -> Option<&Menu> {
        self.menus.iter().find(|m| m.group == group)
    }
    pub fn row(&self, id: CommandId) -> Option<&Row> {
        self.menus.iter().flat_map(|m| m.sections.iter()).flat_map(|s| s.rows.iter()).find(|r| r.id == id)
    }
}

fn build<Owner: Copy + Eq>(
    stamp: Stamp,
    context: Context<Owner>,
    host: &impl Host<Owner>,
) -> Result<Snapshot<Owner>, Error> {
    let mut seen = BTreeSet::new();
    let mut sections = BTreeSet::new();
    let mut controls = BTreeSet::new();
    let mut menus = Vec::new();
    let checks = context.current_checks();
    for group in Group::ALL {
        let mut menu = Menu { group, sections: Vec::new() };
        for spec in PLAN.iter().filter(|s| s.group == group) {
            if spec.ids.is_empty() {
                return Err(Error::EmptySection);
            }
            if !sections.insert(spec.id.0) {
                return Err(Error::DuplicateSection);
            }
            let mut section = Section { id: spec.id, name: spec.name, rows: Vec::new() };
            for id in spec.ids {
                let command = palette::CATALOG.iter().find(|c| c.id.as_str() == *id).ok_or(Error::CatalogMismatch)?;
                if !seen.insert(command.id.as_str()) {
                    return Err(Error::DuplicateCommand);
                }
                if !controls.insert(row_control(command.id)) {
                    return Err(Error::FocusIdentityCollision);
                }
                let available = availability(context, command, host);
                section.rows.push(Row {
                    id: command.id,
                    target: command.target,
                    label: command.label,
                    description: command.description,
                    shortcut: command.shortcut,
                    checked: checked(command.target, checks),
                    available,
                    ticket: available.is_ok().then_some(Ticket { stamp, id: command.id }),
                });
            }
            menu.sections.push(section);
        }
        if menu.sections.is_empty() {
            return Err(Error::EmptySection);
        }
        menus.push(menu);
    }
    if seen.len() != palette::CATALOG.len() || palette::CATALOG.iter().any(|c| !seen.contains(c.id.as_str())) {
        return Err(Error::MissingCommand);
    }
    Ok(Snapshot { stamp, owner: context.owner, revision: context.revision, menus })
}

/// One long-lived gate per real window identity. Never reuse the window
/// namespace or publication while a native action object can still arrive.
/// It owns only publication custody; the existing shared Host executes.
pub struct MenuGate<Owner> {
    window: NonZeroU64,
    sequence: u64,
    current: Option<(Stamp, Owner, NonZeroU64)>,
}

impl<Owner: Copy + Eq> MenuGate<Owner> {
    pub fn new(window: NonZeroU64) -> Self {
        Self { window, sequence: 0, current: None }
    }

    pub fn publish(
        &mut self,
        context: Context<Owner>,
        capability: NativeCapability,
        prefer_native: bool,
        host: &impl Host<Owner>,
    ) -> Result<Snapshot<Owner>, Error> {
        let surface = Surface::choose(capability, prefer_native);
        self.current = None;
        self.sequence = self.sequence.checked_add(1).ok_or(Error::Exhausted)?;
        let stamp = Stamp { window: self.window, publication: self.sequence, surface };
        let snapshot = build(stamp, context, host)?;
        self.current = Some((stamp, context.owner, context.revision));
        Ok(snapshot)
    }

    /// Revalidate exact active owner, observation revision, publication, and
    /// live target support. A qualified current attempt consumes its menu
    /// publication even if availability changed or the shared host refuses
    /// or is uncertain. The shell repopulates a fresh generation for the
    /// next user selection; no native or in-app echo can replay this one.
    pub fn dispatch(
        &mut self,
        ticket: Ticket,
        context: Context<Owner>,
        host: &mut impl Host<Owner>,
    ) -> Result<Receipt, Error> {
        if self.current != Some((ticket.stamp, context.owner, context.revision)) {
            return Err(Error::Stale);
        }
        self.current = None;
        let command = palette::command(ticket.id).ok_or(Error::CatalogMismatch)?;
        availability(context, command, host).map_err(Error::Disabled)?;
        Ok(host.invoke(context.owner, command.target))
    }

    pub fn revoke(&mut self) {
        self.current = None;
    }
}

pub fn row_control(id: CommandId) -> u64 {
    let mut hash = 0xcbf29ce484222325_u64;
    for byte in id.as_str().bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash | (1_u64 << 63)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Geometry {
    width: u32,
    height: u32,
    compact: bool,
    fits: bool,
}

impl Geometry {
    pub const TARGET: u32 = 44;
    /// Actual shell available body, in logical pixels (not menu-bar height).
    pub fn for_body(width: u32, height: u32) -> Self {
        Self {
            width: width.min(360),
            height: height.min(440),
            compact: width < 380,
            fits: width >= 144 && height >= 176,
        }
    }
    pub fn fits(self) -> bool {
        self.fits
    }
    pub fn compact(self) -> bool {
        self.compact
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Path {
    Closed,
    Root,
    Group(Group),
    Section(Group, SectionId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Open(Path),
    Close,
    Activate(Ticket),
    Focus(FocusId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ViewStamp {
    menu: Stamp,
    frame: NonZeroU64,
    path: Path,
    focus_owner: OwnerEpoch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Request {
    stamp: ViewStamp,
    control: FocusId,
    event: Event,
    origin: Origin,
}

impl Request {
    pub fn control(self) -> FocusId {
        self.control
    }
    pub fn event(self) -> Event {
        self.event
    }
    pub fn origin(self) -> Origin {
        self.origin
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    control: FocusId,
    pub label: String,
    key: &'static str,
    pub description: String,
    pub checked: Check,
    radio: bool,
    pub enabled: bool,
    event: Option<Event>,
}

impl Item {
    /// An inert label carries the same two strings as its visible text. Do
    /// not turn unavailable or unknown state into a checkbox interaction.
    fn unavailable_text(&self) -> Option<(String, String)> {
        if self.enabled {
            return None;
        }
        let state = match (self.radio, self.checked) {
            (true, Check::On) => ", selected",
            (true, Check::Off) => ", not selected",
            (false, Check::On) => ", on",
            (false, Check::Off) => ", off",
            (_, Check::Unknown | Check::NotApplicable) => "",
        };
        let caption = format!("{} (unavailable{state})", self.label);
        let label = format!("{caption}\n{}", self.description);
        Some((caption, label))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    Item(Item),
    Separator,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fallback {
    stamp: ViewStamp,
    scope: Scope,
    geometry: Geometry,
    pub heading: &'static str,
    navigation: Vec<Item>,
    entries: Vec<Entry>,
}

impl Fallback {
    pub fn new<Owner: Copy + Eq>(
        snapshot: &Snapshot<Owner>,
        path: Path,
        frame: NonZeroU64,
        focus_owner: OwnerEpoch,
        scope: Scope,
        geometry: Geometry,
    ) -> Result<Self, Error> {
        if snapshot.stamp.surface != Surface::InApp {
            return Err(Error::WrongSurface);
        }
        if (path == Path::Closed && scope != Scope::Workspace)
            || (path != Path::Closed && scope != Scope::Modal(focus_owner))
        {
            return Err(Error::Stale);
        }
        let stamp = ViewStamp { menu: snapshot.stamp, frame, path, focus_owner };
        let mut view = Self { stamp, scope, geometry, heading: "Menu", navigation: vec![], entries: vec![] };
        if !geometry.fits {
            return Ok(view);
        }
        match path {
            Path::Closed if geometry.compact => {
                view.entries.push(Entry::Item(view.navigation_item(7, "Menu", "studio.menu", Event::Open(Path::Root))));
            }
            Path::Closed | Path::Root => {
                for group in Group::ALL {
                    view.entries.push(Entry::Item(view.navigation_item(
                        group.number(),
                        group.label(),
                        group_key(group),
                        Event::Open(Path::Group(group)),
                    )));
                }
            }
            Path::Group(group) => {
                let menu = snapshot.menu(group).ok_or(Error::CatalogMismatch)?;
                view.heading = group.label();
                let mut previous: Option<bool> = None;
                for section in &menu.sections {
                    let submenu = section.name.is_some();
                    // Separate inline groups and the boundary to submenus,
                    // but do not put a separator between every submenu.
                    if let Some(was_submenu) = previous
                        && !(was_submenu && submenu)
                    {
                        view.entries.push(Entry::Separator);
                    }
                    if let Some(name) = section.name {
                        view.entries.push(Entry::Item(view.navigation_item(
                            100 + u64::from(section.id.0),
                            name,
                            name,
                            Event::Open(Path::Section(group, section.id)),
                        )));
                    } else {
                        for row in &section.rows {
                            view.entries.push(Entry::Item(view.command_item(row)));
                        }
                    }
                    previous = Some(submenu);
                }
            }
            Path::Section(group, id) => {
                let menu = snapshot.menu(group).ok_or(Error::CatalogMismatch)?;
                let section = menu.sections.iter().find(|s| s.id == id && s.name.is_some()).ok_or(Error::Stale)?;
                view.heading = section.name.ok_or(Error::Stale)?;
                for row in &section.rows {
                    view.entries.push(Entry::Item(view.command_item(row)));
                }
            }
        }
        if path != Path::Closed {
            if let Path::Section(group, _) = path {
                view.navigation.push(view.navigation_item(
                    9,
                    "Back",
                    "studio.menu.back",
                    Event::Open(Path::Group(group)),
                ));
            } else if matches!(path, Path::Group(_)) && geometry.compact {
                view.navigation.push(view.navigation_item(9, "Back", "studio.menu.back", Event::Open(Path::Root)));
            }
            view.navigation.push(view.navigation_item(8, "Close", "studio.menu.close", Event::Close));
        }
        let mut seen = BTreeSet::new();
        if view.items().any(|item| !seen.insert(item.control)) {
            return Err(Error::FocusIdentityCollision);
        }
        Ok(view)
    }

    fn id(&self, control: u64) -> FocusId {
        FocusId { owner: self.stamp.focus_owner, control }
    }

    fn navigation_item(&self, control: u64, label: &'static str, key: &'static str, event: Event) -> Item {
        Item {
            control: self.id(control),
            label: label.into(),
            key,
            description: match event {
                Event::Close => "Close menu".into(),
                Event::Open(_) => format!("Open {label}"),
                _ => label.into(),
            },
            checked: Check::NotApplicable,
            radio: false,
            enabled: true,
            event: Some(event),
        }
    }

    fn command_item(&self, row: &Row) -> Item {
        Item {
            control: self.id(row_control(row.id)),
            label: row.label.into(),
            key: row.id.as_str(),
            description: row.explanation(),
            checked: row.checked,
            radio: matches!(
                row.target,
                Target::Key(palette::KeyIntent::Paint | palette::KeyIntent::Erase)
                    | Target::Menu(palette::MenuIntent::Study(_))
            ),
            enabled: row.available.is_ok(),
            event: row.ticket().map(Event::Activate),
        }
    }

    fn items(&self) -> impl Iterator<Item = &Item> {
        self.navigation.iter().chain(self.entries.iter().filter_map(|e| match e {
            Entry::Item(i) => Some(i),
            Entry::Separator => None,
        }))
    }

    pub fn controls(&self) -> Vec<Control> {
        self.items()
            .enumerate()
            .map(|(index, item)| Control {
                id: item.control,
                scope: self.scope,
                role: FocusRole::Button,
                label_key: item.key,
                label: item.label.clone(),
                tab_order: u32::try_from(index).unwrap_or(u32::MAX),
                visible: true,
                enabled: item.enabled,
            })
            .collect()
    }

    /// Only accepted native-focus activations or pointer/assistive events,
    /// never a raw keyboard event. The real focus owner redeems first.
    pub fn activate(&self, id: FocusId, origin: Origin) -> Result<Request, Error> {
        if origin == Origin::Programmatic {
            return Err(Error::NoAction);
        }
        let item = self.items().find(|i| i.control == id).ok_or(Error::Stale)?;
        let event = item.event.ok_or(Error::Hidden)?;
        Ok(Request { stamp: self.stamp, control: id, event, origin })
    }

    pub fn request_focus(&self, id: FocusId, origin: Origin) -> Result<Request, Error> {
        if !self.items().any(|i| i.control == id && i.enabled) {
            return Err(Error::Hidden);
        }
        Ok(Request { stamp: self.stamp, control: id, event: Event::Focus(id), origin })
    }

    pub fn validate(&self, request: Request) -> Result<(), Error> {
        if request.stamp != self.stamp {
            return Err(Error::Stale);
        }
        let expected = match request.event {
            Event::Focus(id) => self.request_focus(id, request.origin)?,
            _ => self.activate(request.control, request.origin)?,
        };
        if expected != request {
            return Err(Error::Stale);
        }
        Ok(())
    }
}

fn group_key(group: Group) -> &'static str {
    match group {
        Group::File => "studio.menu.file",
        Group::Edit => "studio.menu.edit",
        Group::View => "studio.menu.view",
        Group::Layer => "studio.menu.layer",
        Group::Tools => "studio.menu.tools",
        Group::Help => "studio.menu.help",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RevealAction {
    Top,
    Item(usize),
}

#[derive(Default)]
pub struct Reveal {
    path: Option<(NonZeroU64, Surface, Path, OwnerEpoch)>,
    focused: Option<(FocusId, usize)>,
}

impl Reveal {
    /// Path changes reset the list; keyboard/assistive focus reveals the
    /// actual direct child, including indices occupied by separators.
    /// Unrelated repaint does not steal a manual scroll.
    pub fn update(&mut self, view: &Fallback, focus: Option<FocusId>) -> Option<RevealAction> {
        let next_path = (view.stamp.menu.window, view.stamp.menu.surface, view.stamp.path, view.stamp.focus_owner);
        let changed = self.path != Some(next_path);
        self.path = Some(next_path);
        let focused = focus.and_then(|id| {
            view.entries.iter().enumerate().find_map(|(i, entry)| match entry {
                Entry::Item(item) if item.control == id && item.enabled => Some((id, i)),
                _ => None,
            })
        });
        let moved = focused != self.focused;
        self.focused = focused;
        if view.stamp.path == Path::Closed {
            return None;
        }
        if (changed || moved)
            && let Some((_, index)) = focused
        {
            return Some(RevealAction::Item(index));
        }
        changed.then_some(RevealAction::Top)
    }
}

/// Actual pinned GPUI menu and application-chrome presentation. One of
/// these surfaces is selected by the publication gate; never install both.
pub mod native {
    use super::*;
    use gpui::{
        AccessibleAction, App, ClickEvent, Context as GpuiContext, Div, FocusHandle, FontWeight, Menu as OsMenu,
        MenuItem, Role, ScrollHandle, Stateful, Toggled, Window, div, prelude::*, px, rgb,
    };
    use std::rc::Rc;

    /// Source-qualified conservative default for the pinned platform.
    /// The Linux implementation stores menu values but does not present
    /// them. Other platform presentation remains unverified here.
    pub fn default_capability() -> NativeCapability {
        if cfg!(target_os = "linux") { NativeCapability::StoredOnly } else { NativeCapability::Unverified }
    }

    /// Platform menu selection payload. No JSON/name registration or keymap
    /// binding: a real menu item must carry its exact sealed publication.
    #[derive(Clone, Debug, PartialEq, gpui::Action)]
    #[action(namespace = menrva_studio_menu, no_json, no_register)]
    pub struct NativeMenuAction {
        ticket: Option<Ticket>,
    }

    impl NativeMenuAction {
        pub fn ticket(&self) -> Option<Ticket> {
            self.ticket
        }
    }

    fn native_item(row: &Row) -> MenuItem {
        let mut label = row.label.to_owned();
        if row.checked == Check::Unknown {
            label.push_str(" (state unconfirmed)");
        }
        if let Err(reason) = row.available {
            label.push_str(&format!(" — {}", reason.label()));
        }
        // OS-action shortcuts and interpreted clipboard actions would bypass
        // the artwork owner. Leave them unset and never bind duplicate keys.
        MenuItem::action(label, NativeMenuAction { ticket: row.ticket() })
            .checked(row.checked == Check::On)
            .disabled(row.available.is_err())
    }

    pub fn build_os<Owner: Copy + Eq>(snapshot: &Snapshot<Owner>) -> Result<Vec<OsMenu>, Error> {
        if snapshot.stamp.surface != Surface::Native {
            return Err(Error::WrongSurface);
        }
        let mut menus = Vec::new();
        for menu in snapshot.menus() {
            let mut items = Vec::new();
            let mut previous: Option<bool> = None;
            for section in &menu.sections {
                let submenu = section.name.is_some();
                if let Some(was_submenu) = previous
                    && !(was_submenu && submenu)
                {
                    items.push(MenuItem::separator());
                }
                if let Some(name) = section.name {
                    items.push(MenuItem::submenu(OsMenu::new(name).items(section.rows.iter().map(native_item))));
                } else {
                    items.extend(section.rows.iter().map(native_item));
                }
                previous = Some(submenu);
            }
            menus.push(OsMenu::new(menu.group.label()).items(items));
        }
        Ok(menus)
    }

    /// App-wide, not a per-window renderer. Call only from the admitted app
    /// menu owner on generation/active-window change. The single action
    /// handler must pass present payloads to MenuGate::dispatch with freshly
    /// checked context and re-publish after each current attempt.
    pub fn install_os<Owner: Copy + Eq>(snapshot: &Snapshot<Owner>, app: &App) -> Result<(), Error> {
        app.set_menus(build_os(snapshot)?);
        Ok(())
    }

    #[derive(Clone, Copy, Debug)]
    pub struct Colours {
        pub surface: u32,
        pub recessed: u32,
        pub divider: u32,
        pub ink: u32,
        pub muted: u32,
        pub focus: u32,
    }

    impl Colours {
        pub const DARK: Self = Self {
            surface: 0x222124,
            recessed: 0x19181a,
            divider: 0x343136,
            ink: 0xece7e2,
            muted: 0xbbb2b5,
            focus: 0x50b8aa,
        };
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum RenderError {
        BodyTooSmall,
        MissingFocus(FocusId),
        DuplicateFocus(FocusId),
        FallbackMismatch,
        InvalidRequest,
    }

    pub struct Parts<'a> {
        pub view: &'a Fallback,
        pub focus_handles: &'a [(FocusId, FocusHandle)],
        /// For an open menu, use the single registered modal fallback here,
        /// not a second one on its ancestor. Closed chrome uses None.
        pub fallback: Option<&'a FocusHandle>,
        pub keyboard_focus: Option<FocusId>,
        pub scroll: &'a ScrollHandle,
        pub reveal: &'a mut Reveal,
        pub colours: Colours,
    }

    pub type Dispatch<T> = Rc<dyn Fn(&mut T, Request, &mut Window, &mut GpuiContext<T>)>;

    fn handle(handles: &[(FocusId, FocusHandle)], id: FocusId) -> Result<&FocusHandle, RenderError> {
        let mut matches = handles.iter().filter(|(key, _)| *key == id);
        let (_, h) = matches.next().ok_or(RenderError::MissingFocus(id))?;
        if matches.next().is_some() || handles.iter().any(|(key, other)| *key != id && other == h) {
            return Err(RenderError::DuplicateFocus(id));
        }
        Ok(h)
    }

    fn element_id(id: FocusId) -> String {
        format!("studio-menu-{}-{}", id.owner.0.get(), id.control)
    }

    fn item_element<T: 'static>(
        parts: &Parts<'_>,
        item: &Item,
        dispatch: Dispatch<T>,
        cx: &GpuiContext<T>,
    ) -> Result<Stateful<Div>, RenderError> {
        let id = item.control;
        let stable = element_id(id);
        let colours = parts.colours;
        let bar = parts.view.stamp.path == Path::Closed;
        let unavailable = item.unavailable_text();
        let checked_role = item.checked != Check::NotApplicable;
        let role = if unavailable.is_some() {
            // GPUI 0.3.0 cannot mark a native Div disabled. Do not expose
            // an unavailable row as an enabled interactive menu item.
            Role::Label
        } else if item.radio {
            Role::MenuItemRadio
        } else if checked_role {
            Role::MenuItemCheckBox
        } else {
            Role::MenuItem
        };
        let label = unavailable.as_ref().map_or_else(|| item.label.clone(), |(_, label)| label.clone());
        let mut base = div()
            .id(stable.clone())
            .accessibility_id(stable)
            .role(role)
            .aria_label(label)
            .min_w(px(Geometry::TARGET as f32))
            .min_h(px(Geometry::TARGET as f32))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .justify_center()
            .rounded_md()
            .px_2()
            .py_1()
            .border_2()
            .border_color(rgb(if parts.keyboard_focus == Some(id) { colours.focus } else { colours.surface }))
            .bg(rgb(colours.surface))
            .text_sm()
            .text_color(rgb(if item.enabled { colours.ink } else { colours.muted }));
        if item.enabled {
            base = base.aria_description(item.description.clone());
            if matches!(item.checked, Check::On | Check::Off) {
                base = base.aria_toggled(if item.checked == Check::On { Toggled::True } else { Toggled::False });
            }
        }
        let caption = unavailable.map_or_else(
            || if item.checked == Check::On { format!("✓ {}", item.label) } else { item.label.clone() },
            |(caption, _)| caption,
        );
        base = base.child(div().font_weight(FontWeight::MEDIUM).child(caption));
        if !item.enabled || (!bar && item.checked == Check::Unknown) {
            base = base.child(div().text_xs().text_color(rgb(colours.muted)).child(item.description.clone()));
        }
        if !item.enabled {
            return Ok(base);
        }
        let pointer = parts.view.activate(id, Origin::Pointer).map_err(|_| RenderError::InvalidRequest)?;
        let assistive = parts.view.activate(id, Origin::Assistive).map_err(|_| RenderError::InvalidRequest)?;
        let focus = parts.view.request_focus(id, Origin::Assistive).map_err(|_| RenderError::InvalidRequest)?;
        let focus_handle = handle(parts.focus_handles, id)?;
        let pointer_dispatch = Rc::clone(&dispatch);
        let focus_dispatch = Rc::clone(&dispatch);
        let weak_activate = cx.weak_entity();
        let weak_focus = cx.weak_entity();
        Ok(base
            .track_focus(focus_handle)
            .cursor_pointer()
            .focus_visible(move |s| s.border_color(rgb(colours.focus)))
            .on_click(cx.listener(move |shell, event: &ClickEvent, window, cx| {
                // Native focus owner accepts keyboard once. No synthesized
                // keyboard click is another command, even when it echoes.
                if matches!(event, ClickEvent::Mouse(_) | ClickEvent::Touch(_)) {
                    pointer_dispatch(shell, pointer, window, cx);
                }
                cx.stop_propagation();
            }))
            .on_a11y_action(AccessibleAction::Click, move |_, window, app| {
                let _ = weak_activate.update(app, |shell, cx| dispatch(shell, assistive, window, cx));
            })
            .on_a11y_action(AccessibleAction::Focus, move |_, window, app| {
                let _ = weak_focus.update(app, |shell, cx| focus_dispatch(shell, focus, window, cx));
            }))
    }

    /// Native in-app fallback. The shell places the closed bar in chrome
    /// and the open menu in its bounded modal body, mounting its existing
    /// focus capture and canvas shield exactly once. This does not bind
    /// a key, allocate a second owner, or install an OS menu.
    pub fn render_fallback<T: 'static>(
        parts: Parts<'_>,
        dispatch: Dispatch<T>,
        cx: &GpuiContext<T>,
    ) -> Result<Stateful<Div>, RenderError> {
        if !parts.view.geometry.fits {
            return Err(RenderError::BodyTooSmall);
        }
        let closed = parts.view.stamp.path == Path::Closed;
        if parts.fallback.is_some() == closed {
            return Err(RenderError::FallbackMismatch);
        }
        let controls = parts.view.controls();
        if let Some(id) = parts.keyboard_focus
            && !controls.iter().any(|c| c.id == id && c.enabled)
        {
            return Err(RenderError::MissingFocus(id));
        }
        for control in controls.iter().filter(|c| c.enabled) {
            let h = handle(parts.focus_handles, control.id)?;
            if parts.fallback.is_some_and(|fallback| fallback == h) {
                return Err(RenderError::DuplicateFocus(control.id));
            }
        }
        let id = format!("studio-menu-surface-{}", parts.view.stamp.focus_owner.0.get());
        let c = parts.colours;
        let mut root = div()
            .id(id.clone())
            .accessibility_id(id)
            .role(if closed { Role::MenuBar } else { Role::Menu })
            .aria_label(if closed { "Studio menu" } else { parts.view.heading })
            .min_w_0()
            .min_h_0()
            .bg(rgb(c.surface))
            .text_color(rgb(c.ink))
            .flex()
            .gap_1();
        let reveal = parts.reveal.update(parts.view, parts.keyboard_focus);
        if closed {
            for entry in &parts.view.entries {
                if let Entry::Item(item) = entry {
                    root = root.child(item_element(&parts, item, Rc::clone(&dispatch), cx)?);
                }
            }
        } else {
            let fallback = parts.fallback.ok_or(RenderError::FallbackMismatch)?;
            root = root
                .track_focus(fallback)
                .occlude()
                .w(px(parts.view.geometry.width as f32))
                .max_h(px(parts.view.geometry.height as f32))
                .flex_col()
                .rounded_md()
                .border_1()
                .border_color(rgb(c.divider))
                .overflow_hidden();
            let mut header = div()
                .flex()
                .items_center()
                .justify_between()
                .min_w_0()
                .gap_1()
                .child(div().min_w_0().text_ellipsis().font_weight(FontWeight::SEMIBOLD).child(parts.view.heading));
            for item in &parts.view.navigation {
                header = header.child(item_element(&parts, item, Rc::clone(&dispatch), cx)?);
            }
            let list_id = format!("studio-menu-list-{}", parts.view.stamp.focus_owner.0.get());
            let mut list = div()
                .id(list_id)
                .min_h_0()
                .min_w_0()
                .max_h(px(parts.view.geometry.height.saturating_sub(60) as f32))
                .flex()
                .flex_col()
                .gap_1()
                .overflow_y_scroll()
                .track_scroll(parts.scroll)
                .bg(rgb(c.recessed));
            match reveal {
                Some(RevealAction::Top) => parts.scroll.scroll_to_top_of_item(0),
                Some(RevealAction::Item(index)) => parts.scroll.scroll_to_item(index),
                None => {}
            }
            for entry in &parts.view.entries {
                list = match entry {
                    Entry::Item(item) => list.child(item_element(&parts, item, Rc::clone(&dispatch), cx)?),
                    Entry::Separator => list.child(div().h(px(1.0)).w_full().bg(rgb(c.divider))),
                };
            }
            root = root.child(header).child(list);
        }
        Ok(root)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use palette::Context as PaletteContext;

    #[derive(Default)]
    struct Recorder {
        ctx: PaletteContext,
        ready: Vec<Target>,
        seen: Vec<(u64, Target)>,
        receipt: Option<Receipt>,
    }
    impl Host<u64> for Recorder {
        fn context(&self, _: u64) -> PaletteContext {
            self.ctx
        }
        fn supports(&self, owner: u64, target: Target) -> bool {
            owner == 7 && self.ready.contains(&target)
        }
        fn invoke(&mut self, owner: u64, target: Target) -> Receipt {
            if !self.supports(owner, target) {
                return Receipt::Refused;
            }
            self.seen.push((owner, target));
            self.receipt.unwrap_or(Receipt::Applied)
        }
    }

    fn nn(n: u64) -> Result<NonZeroU64, Error> {
        NonZeroU64::new(n).ok_or(Error::Stale)
    }
    fn context() -> Result<Context<u64>, Error> {
        Ok(Context {
            owner: 7,
            revision: nn(1)?,
            active_window: true,
            document_open: true,
            ready: true,
            observed: None,
        })
    }
    fn all_host() -> Recorder {
        Recorder {
            ctx: PaletteContext {
                can_undo: true,
                can_redo: true,
                can_paste: true,
                guide: true,
                edit_layout: true,
                time_lapse_recorded: true,
                svg: true,
                study_available: true,
                ..PaletteContext::default()
            },
            ready: palette::CATALOG.iter().map(|c| c.target).collect(),
            ..Recorder::default()
        }
    }
    fn row<'a>(snapshot: &'a Snapshot<u64>, id: &str) -> Result<&'a Row, Error> {
        snapshot
            .menus()
            .iter()
            .flat_map(|m| m.sections.iter())
            .flat_map(|s| s.rows.iter())
            .find(|r| r.id.as_str() == id)
            .ok_or(Error::MissingCommand)
    }
    fn ticket(snapshot: &Snapshot<u64>, id: &str) -> Result<Ticket, Error> {
        row(snapshot, id)?.ticket().ok_or(Error::Hidden)
    }
    fn find<'a>(view: &'a Fallback, label: &str) -> Result<&'a Item, Error> {
        view.items().find(|x| x.label == label).ok_or(Error::Hidden)
    }
    fn geo() -> Geometry {
        Geometry::for_body(1360, 830)
    }

    #[test]
    fn complete_catalog_grouping_exact_payloads_and_no_duplicate_or_loss() -> Result<(), Error> {
        let mut gate = MenuGate::new(nn(7)?);
        let h = all_host();
        let s = gate.publish(context()?, NativeCapability::StoredOnly, true, &h)?;
        assert_eq!(s.stamp().surface(), Surface::InApp);
        assert_eq!(s.menus().iter().map(|m| m.group).collect::<Vec<_>>(), Group::ALL);
        let mut ids = BTreeSet::new();
        let mut focus = BTreeSet::new();
        for menu in s.menus() {
            assert!(!menu.sections.is_empty());
            for section in &menu.sections {
                assert!(!section.rows.is_empty());
                for r in &section.rows {
                    assert!(ids.insert(r.id.as_str()));
                    assert!(focus.insert(row_control(r.id)));
                    let actual = palette::command(r.id).ok_or(Error::MissingCommand)?;
                    assert_eq!(actual.target, r.target);
                    assert_eq!(actual.label, r.label);
                    assert_eq!(actual.shortcut, r.shortcut);
                }
            }
        }
        assert_eq!(ids.len(), 96);
        assert!(palette::CATALOG.iter().all(|r| ids.contains(r.id.as_str())));
        let save = row(&s, "file.save")?;
        assert!(save.available.is_ok());
        assert_eq!(save.shortcut, "Ctrl/⌘ S");
        assert_eq!(save.explanation(), save.description);
        let file = s.menu(Group::File).ok_or(Error::MissingCommand)?;
        let first = file.sections.first().ok_or(Error::MissingCommand)?;
        assert_eq!(
            first.rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            ["file.new", "file.open", "file.save", "file.save-as", "file.gallery"]
        );
        let views = s.menu(Group::View).ok_or(Error::MissingCommand)?;
        assert!(views.sections.iter().flat_map(|x| x.rows.iter()).any(|r| r.id.as_str() == "view.rotate-clockwise"));
        let edits = s.menu(Group::Edit).ok_or(Error::MissingCommand)?;
        assert!(edits.sections.iter().flat_map(|x| x.rows.iter()).any(|r| r.id.as_str() == "canvas.flip-horizontal"));
        assert_ne!(row(&s, "export.model-png")?.target, row(&s, "export.layers-png")?.target);
        assert_ne!(row(&s, "canvas.flip-horizontal")?.target, row(&s, "view.rotate-clockwise")?.target);
        Ok(())
    }

    #[test]
    fn unavailable_and_no_document_actions_have_explicit_reasons() -> Result<(), Error> {
        let mut gate = MenuGate::new(nn(7)?);
        let mut h = Recorder::default();
        let s = gate.publish(context()?, NativeCapability::Unverified, true, &h)?;
        assert!(
            s.menus()
                .iter()
                .flat_map(|m| m.sections.iter())
                .flat_map(|s| s.rows.iter())
                .all(|r| r.available.is_err() && r.ticket().is_none())
        );
        assert_eq!(row(&s, "history.undo")?.available, Err(MenuDisabled::Palette(Disabled::NoUndo)));
        let save = row(&s, "file.save")?;
        assert_eq!(save.shortcut, "Ctrl/⌘ S");
        assert!(save.explanation().contains("Not available in this native host"));
        assert!(!save.explanation().contains(save.shortcut));
        h = all_host();
        let c = Context { document_open: false, ..context()? };
        let gallery = gate.publish(c, NativeCapability::StoredOnly, false, &h)?;
        assert!(row(&gallery, "file.new")?.ticket().is_some());
        assert!(row(&gallery, "file.open")?.ticket().is_some());
        assert_eq!(row(&gallery, "file.save")?.available, Err(MenuDisabled::NoArtwork));
        assert_eq!(row(&gallery, "tool.paint")?.available, Err(MenuDisabled::NoArtwork));
        let inactive =
            gate.publish(Context { active_window: false, ..context()? }, NativeCapability::Unverified, true, &h)?;
        assert_eq!(row(&inactive, "file.save")?.available, Err(MenuDisabled::InactiveWindow));
        let busy = gate.publish(Context { ready: false, ..context()? }, NativeCapability::Unverified, true, &h)?;
        assert_eq!(row(&busy, "file.save")?.available, Err(MenuDisabled::NotReady));
        Ok(())
    }

    #[test]
    fn checked_state_comes_only_from_matching_observation_not_a_request() -> Result<(), Error> {
        let mut gate = MenuGate::new(nn(7)?);
        let h = all_host();
        let c = context()?;
        let unknown = gate.publish(c, NativeCapability::Unverified, false, &h)?;
        assert_eq!(row(&unknown, "tool.paint")?.checked, Check::Unknown);
        assert_eq!(row(&unknown, "study.off")?.checked, Check::Unknown);
        assert_eq!(row(&unknown, "file.save")?.checked, Check::NotApplicable);
        let checks = Checks {
            tool: Some(ObservedTool::Erase),
            guide: Some(true),
            animation: Some(false),
            study: Some(StudyIntent::Value5),
            ..Checks::default()
        };
        let observed = Observation { owner: c.owner, revision: c.revision, checks };
        let matched =
            gate.publish(Context { observed: Some(observed), ..c }, NativeCapability::Unverified, false, &h)?;
        assert_eq!(row(&matched, "tool.paint")?.checked, Check::Off);
        assert_eq!(row(&matched, "tool.erase")?.checked, Check::On);
        assert_eq!(row(&matched, "canvas.guide")?.checked, Check::On);
        assert_eq!(row(&matched, "canvas.animation")?.checked, Check::Off);
        assert_eq!(row(&matched, "canvas.reference")?.checked, Check::Unknown);
        assert_eq!(row(&matched, "study.value5")?.checked, Check::On);
        assert_eq!(row(&matched, "study.off")?.checked, Check::Off);
        let stale = gate.publish(
            Context { observed: Some(observed), revision: nn(2)?, ..c },
            NativeCapability::Unverified,
            false,
            &h,
        )?;
        assert_eq!(row(&stale, "tool.erase")?.checked, Check::Unknown);
        let foreign = gate.publish(
            Context { observed: Some(Observation { owner: 8, ..observed }), ..c },
            NativeCapability::Unverified,
            false,
            &h,
        )?;
        assert_eq!(row(&foreign, "canvas.guide")?.checked, Check::Unknown);
        Ok(())
    }

    #[test]
    fn surface_choice_foreign_window_and_stale_publications_are_exclusive() -> Result<(), Error> {
        let mut gate = MenuGate::new(nn(7)?);
        let mut h = all_host();
        let c = context()?;
        let old = gate.publish(c, NativeCapability::StoredOnly, true, &h)?;
        let old_ticket = ticket(&old, "file.save")?;
        let native = gate.publish(c, NativeCapability::Verified, true, &h)?;
        assert_eq!(native.stamp().surface(), Surface::Native);
        assert_eq!(gate.dispatch(old_ticket, c, &mut h), Err(Error::Stale));
        let native_ticket = ticket(&native, "file.save")?;
        let mut foreign = MenuGate::new(nn(8)?);
        foreign.publish(c, NativeCapability::Verified, true, &h)?;
        assert_eq!(foreign.dispatch(native_ticket, c, &mut h), Err(Error::Stale));
        assert_eq!(gate.dispatch(native_ticket, Context { owner: 8, ..c }, &mut h), Err(Error::Stale));
        assert_eq!(gate.dispatch(native_ticket, Context { revision: nn(2)?, ..c }, &mut h), Err(Error::Stale));
        assert!(h.seen.is_empty());
        assert_eq!(gate.dispatch(native_ticket, c, &mut h), Ok(Receipt::Applied));
        assert_eq!(gate.dispatch(native_ticket, c, &mut h), Err(Error::Stale));
        assert_eq!(h.seen, [(7, row(&native, "file.save")?.target)]);
        Ok(())
    }

    #[test]
    fn live_requalification_denied_and_uncertain_dispatch_never_replays() -> Result<(), Error> {
        let mut gate = MenuGate::new(nn(7)?);
        let mut h = all_host();
        let c = context()?;
        let s = gate.publish(c, NativeCapability::Unverified, false, &h)?;
        let t = ticket(&s, "history.undo")?;
        h.ctx.can_undo = false;
        assert_eq!(gate.dispatch(t, c, &mut h), Err(Error::Disabled(MenuDisabled::Palette(Disabled::NoUndo))));
        h.ctx.can_undo = true;
        assert_eq!(gate.dispatch(t, c, &mut h), Err(Error::Stale));
        assert!(h.seen.is_empty());
        for receipt in [Receipt::Applied, Receipt::Refused, Receipt::Uncertain] {
            h.receipt = Some(receipt);
            let fresh = gate.publish(c, NativeCapability::Unverified, false, &h)?;
            let t = ticket(&fresh, "history.undo")?;
            assert_eq!(gate.dispatch(t, c, &mut h), Ok(receipt));
            assert_eq!(gate.dispatch(t, c, &mut h), Err(Error::Stale));
        }
        assert_eq!(h.seen.len(), 3);
        let fresh = gate.publish(c, NativeCapability::Unverified, false, &h)?;
        let t = ticket(&fresh, "file.save")?;
        gate.revoke();
        assert_eq!(gate.dispatch(t, c, &mut h), Err(Error::Stale));
        Ok(())
    }

    #[test]
    fn in_app_menu_navigation_preserves_stamp_and_exact_command_ticket() -> Result<(), Error> {
        let mut gate = MenuGate::new(nn(7)?);
        let mut h = all_host();
        let c = context()?;
        let s = gate.publish(c, NativeCapability::StoredOnly, true, &h)?;
        let epoch = OwnerEpoch(nn(9)?);
        let closed = Fallback::new(&s, Path::Closed, nn(1)?, epoch, Scope::Workspace, geo())?;
        assert_eq!(closed.controls().len(), 6);
        let root_request = closed.activate(find(&closed, "File")?.control, Origin::Pointer)?;
        assert_eq!(root_request.event(), Event::Open(Path::Group(Group::File)));
        assert_eq!(closed.validate(root_request), Ok(()));
        let modal = Scope::Modal(epoch);
        let file = Fallback::new(&s, Path::Group(Group::File), nn(2)?, epoch, modal, geo())?;
        assert_eq!(file.validate(root_request), Err(Error::Stale));
        let e = file.activate(find(&file, "Export image")?.control, Origin::Keyboard)?.event();
        let Event::Open(path) = e else { return Err(Error::NoAction) };
        let export = Fallback::new(&s, path, nn(3)?, epoch, modal, geo())?;
        let row = find(&export, "PNG image")?;
        let request = export.activate(row.control, Origin::Assistive)?;
        assert_eq!(export.validate(request), Ok(()));
        let Event::Activate(t) = request.event() else { return Err(Error::NoAction) };
        assert_eq!(t, ticket(&s, "export.png")?);
        assert_eq!(gate.dispatch(t, c, &mut h), Ok(Receipt::Applied));
        assert_eq!(gate.dispatch(t, c, &mut h), Err(Error::Stale));
        assert_eq!(h.seen, [(7, crate::command_palette_model::command(t.id()).ok_or(Error::MissingCommand)?.target)]);
        Ok(())
    }

    #[test]
    fn fallback_compact_geometry_focus_and_separators_preserve_navigation() -> Result<(), Error> {
        let mut gate = MenuGate::new(nn(7)?);
        let h = all_host();
        let c = context()?;
        let s = gate.publish(c, NativeCapability::StoredOnly, false, &h)?;
        let owner = OwnerEpoch(nn(9)?);
        let tiny = Fallback::new(&s, Path::Closed, nn(1)?, owner, Scope::Workspace, Geometry::for_body(120, 175))?;
        assert!(tiny.controls().is_empty());
        let compact = Geometry::for_body(320, 400);
        let button = Fallback::new(&s, Path::Closed, nn(2)?, owner, Scope::Workspace, compact)?;
        assert_eq!(button.controls().len(), 1);
        assert_eq!(button.activate(find(&button, "Menu")?.control, Origin::Keyboard)?.event(), Event::Open(Path::Root));
        let modal = Scope::Modal(owner);
        let roots = Fallback::new(&s, Path::Root, nn(3)?, owner, modal, compact)?;
        assert_eq!(roots.controls().len(), 7);
        let edit = Fallback::new(&s, Path::Group(Group::Edit), nn(4)?, owner, modal, compact)?;
        assert_eq!(edit.entries.iter().filter(|e| matches!(e, Entry::Separator)).count(), 2);
        assert!(matches!(edit.entries.first(), Some(Entry::Item(_))));
        assert!(matches!(edit.entries.last(), Some(Entry::Item(_))));
        assert_eq!(edit.activate(find(&edit, "Back")?.control, Origin::Pointer)?.event(), Event::Open(Path::Root));
        let focus = edit.request_focus(find(&edit, "Undo")?.control, Origin::Assistive)?;
        assert_eq!(focus.event(), Event::Focus(focus.control()));
        let ids: BTreeSet<_> = edit.controls().iter().map(|x| x.id).collect();
        assert_eq!(ids.len(), edit.controls().len());
        Ok(())
    }

    #[test]
    fn fallback_disabled_focus_unknown_states_and_scroll_reveal() -> Result<(), Error> {
        let mut gate = MenuGate::new(nn(7)?);
        let h = all_host();
        let c = context()?;
        let s = gate.publish(c, NativeCapability::StoredOnly, true, &h)?;
        let owner = OwnerEpoch(nn(9)?);
        let modal = Scope::Modal(owner);
        let edit = Fallback::new(&s, Path::Group(Group::Edit), nn(1)?, owner, modal, geo())?;
        let undo = find(&edit, "Undo")?;
        let mut reveal = Reveal::default();
        assert_eq!(reveal.update(&edit, None), Some(RevealAction::Top));
        let index = edit
            .entries
            .iter()
            .position(|e| matches!(e,Entry::Item(i) if i.control==undo.control))
            .ok_or(Error::Hidden)?;
        assert_eq!(reveal.update(&edit, Some(undo.control)), Some(RevealAction::Item(index)));
        assert_eq!(reveal.update(&edit, Some(undo.control)), None);
        let empty = gate.publish(c, NativeCapability::StoredOnly, true, &Recorder::default())?;
        let disabled = Fallback::new(&empty, Path::Group(Group::Edit), nn(2)?, owner, modal, geo())?;
        let undo = find(&disabled, "Undo")?;
        assert!(!undo.enabled && undo.description.contains("Nothing to undo"));
        assert_eq!(disabled.activate(undo.control, Origin::Keyboard), Err(Error::Hidden));
        assert_eq!(disabled.request_focus(undo.control, Origin::Assistive), Err(Error::Hidden));
        let os = gate.publish(c, NativeCapability::Verified, true, &h)?;
        assert_eq!(Fallback::new(&os, Path::Closed, nn(3)?, owner, Scope::Workspace, geo()), Err(Error::WrongSurface));
        Ok(())
    }

    #[test]
    fn unavailable_fallback_rows_keep_their_exact_visible_state_and_reason_without_actions() -> Result<(), Error> {
        let mut gate = MenuGate::new(nn(7)?);
        let c = context()?;
        let owner = OwnerEpoch(nn(9)?);
        let modal = Scope::Modal(owner);
        let refused = Recorder::default();
        let checks = Checks { tool: Some(ObservedTool::Paint), guide: Some(false), ..Checks::default() };
        for observed in [None, Some(Observation { owner: c.owner, revision: c.revision, checks })] {
            let snapshot = gate.publish(Context { observed, ..c }, NativeCapability::StoredOnly, false, &refused)?;
            let tools = Fallback::new(&snapshot, Path::Group(Group::Tools), nn(1)?, owner, modal, geo())?;
            for (name, state) in [("Paint tool", ", selected"), ("Erase tool", ", not selected")] {
                let item = find(&tools, name)?;
                let state = if observed.is_some() { state } else { "" };
                let caption = format!("{name} (unavailable{state})");
                assert_eq!(
                    item.unavailable_text(),
                    Some((caption.clone(), format!("{caption}\n{}", item.description)))
                );
                assert_eq!(item.description.contains("Current state unconfirmed."), observed.is_none());
                assert!(item.description.contains("Unavailable: Not available in this native host."));
                assert_eq!(tools.activate(item.control, Origin::Assistive), Err(Error::Hidden));
                assert_eq!(tools.request_focus(item.control, Origin::Assistive), Err(Error::Hidden));
            }
            let guide =
                Fallback::new(&snapshot, Path::Section(Group::Tools, SectionId(19)), nn(2)?, owner, modal, geo())?;
            let guide = find(&guide, "Drawing Guide")?;
            let state = if observed.is_some() { ", off" } else { "" };
            assert_eq!(
                guide.unavailable_text().map(|(caption, _)| caption),
                Some(format!("Drawing Guide (unavailable{state})"))
            );
        }
        let ready = gate.publish(c, NativeCapability::StoredOnly, false, &all_host())?;
        let tools = Fallback::new(&ready, Path::Group(Group::Tools), nn(3)?, owner, modal, geo())?;
        let paint = find(&tools, "Paint tool")?;
        assert!(paint.enabled && paint.unavailable_text().is_none());
        assert_eq!(paint.checked, Check::Unknown);
        assert!(tools.activate(paint.control, Origin::Assistive).is_ok());
        Ok(())
    }

    #[test]
    fn existing_focus_model_redeems_keyboard_once_and_shared_owner_runs_exact_ticket() -> Result<(), Error> {
        use crate::focus_accessibility::{Decision, FocusModel, Key, KeyDown, Modifiers};
        let mut gate = MenuGate::new(nn(7)?);
        let mut h = all_host();
        let c = context()?;
        let s = gate.publish(c, NativeCapability::StoredOnly, true, &h)?;
        let owner = OwnerEpoch(nn(9)?);
        let edit = Fallback::new(&s, Path::Group(Group::Edit), nn(1)?, owner, Scope::Modal(owner), geo())?;
        let undo = find(&edit, "Undo")?.control;
        let mut f = FocusModel::default();
        f.open_modal(owner, None);
        f.replace_controls(1, edit.controls()).map_err(|_| Error::Stale)?;
        assert_eq!(f.request_focus(f.stamp(), undo, Origin::Keyboard), Decision::Focus(Some(undo)));
        let event =
            KeyDown { key: Key::Enter, modifiers: Modifiers::default(), held: false, composing: false, shortcut: None };
        assert_eq!(f.key_down(event, true), Decision::Handled);
        assert_eq!(f.key_down(KeyDown { held: true, ..event }, true), Decision::Handled);
        assert_eq!(f.key_up(Key::Enter, Modifiers::default()), Decision::Activate(undo));
        assert_eq!(f.key_up(Key::Enter, Modifiers::default()), Decision::Handled);
        assert_eq!(f.activate(f.stamp(), undo, Origin::Keyboard), Decision::Handled);
        let request = edit.activate(undo, Origin::Keyboard)?;
        edit.validate(request)?;
        let Event::Activate(ticket) = request.event() else { return Err(Error::NoAction) };
        assert_eq!(gate.dispatch(ticket, c, &mut h), Ok(Receipt::Applied));
        assert_eq!(gate.dispatch(ticket, c, &mut h), Err(Error::Stale));
        assert_eq!(h.seen, [(7, row(&s, "history.undo")?.target)]);
        Ok(())
    }
}
