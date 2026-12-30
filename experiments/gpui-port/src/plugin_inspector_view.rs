//! Installed art-plugin inspection, detached from the runtime and native UI.
//! No download, installation, preference/permission change, raw command
//! execution, or plugin startup occurs here. Only exact registered menu
//! receipts may become one-shot requests to the qualified action owner.

use crate::focus_accessibility::{Control, FocusId, Origin, OwnerEpoch, Role as FocusRole, Scope};
use std::collections::{BTreeMap, BTreeSet};

const MAX_PLUGINS: usize = 8192;
const MAX_ACTIONS: usize = 65_536;
const MAX_COMMANDS: usize = 65_536;
const PAGE: usize = 32;
const QUERY_CAP: usize = 100;

fn display_text(text: &str, max: usize) -> String {
    let mut chars = text.chars().filter(|c| !c.is_control());
    let mut output: String = chars.by_ref().take(max).collect();
    if chars.next().is_some() {
        output.push('…');
    }
    output
}

/// Identifiers are exact, never normalized or truncated into another key.
fn usable_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 512 && !id.chars().any(char::is_control)
}
fn owner_of_action(key: &str) -> Option<&str> {
    key.rsplit_once('.').map(|(owner, _)| owner)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    File,
    Catalogue,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Self::File => "From file",
            Self::Catalogue => "From catalogue",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Part {
    Hooks,
    Filter,
    Brushes,
}

impl Part {
    pub fn label(self) -> &'static str {
        match self {
            Self::Hooks => "Hooks",
            Self::Filter => "Filter",
            Self::Brushes => "Brush set",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Permission {
    ArtworkRead,
    ArtworkWrite,
    Brush,
    Notice,
    Panel,
    BrushData,
    View,
    UnknownLegacy,
}

impl Permission {
    pub fn label(self) -> &'static str {
        match self {
            Self::ArtworkRead => "Read artwork",
            Self::ArtworkWrite => "Change artwork",
            Self::Brush => "Read / set brush",
            Self::Notice => "Notice",
            Self::Panel => "Plugin panel",
            Self::BrushData => "Read / change own brush data",
            Self::View => "Read / turn view",
            Self::UnknownLegacy => "Other legacy permission (unrecognized)",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Network {
    NotReported,
    Allowed,
    Disallowed,
    Conflicting,
}

impl Network {
    pub fn label(self) -> &'static str {
        match self {
            Self::NotReported => "Network grant not reported",
            Self::Allowed => "Network switch on",
            Self::Disallowed => "Network switch off",
            Self::Conflicting => "Conflicting network observations",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Place {
    Card,
    Adjustments,
    Layer,
    Frame,
    Canvas,
    Pen,
    Layers,
}

impl Place {
    pub const ALL: [Self; 7] =
        [Self::Card, Self::Adjustments, Self::Layer, Self::Frame, Self::Canvas, Self::Pen, Self::Layers];
    pub fn label(self) -> &'static str {
        match self {
            Self::Card => "Plugin card",
            Self::Adjustments => "Adjustments",
            Self::Layer => "Layer options",
            Self::Frame => "Animation frame options",
            Self::Canvas => "Actions · Canvas",
            Self::Pen => "Pen button",
            Self::Layers => "Layers panel",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ActionDescription {
    pub key: String,
    pub label: String,
    pub place: Place,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Registration {
    pub menu: u64,
    pub command: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Evidence {
    Manifest,
    Registered(Registration),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveAction {
    pub description: ActionDescription,
    pub evidence: Evidence,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    pub id: String,
    pub name: String,
    pub description: String,
    pub version: String,
    pub publisher: String,
    pub source: Source,
    pub parts: Vec<Part>,
    pub api: u32,
    pub experimental: bool,
    pub on: bool,
    pub held_back: bool,
    pub problem: Option<String>,
    pub permissions: Vec<Permission>,
    pub network: Network,
    pub settings: usize,
    pub brush_controls: usize,
    pub features: usize,
    pub artwork_kinds: usize,
    pub layer_kinds: usize,
    /// The core's card projection may include cached menu labels.
    pub actions: Vec<ActionDescription>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandDescription {
    pub name: String,
    pub label: String,
    pub group: String,
    pub args: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Readout {
    pub before: u64,
    pub after: u64,
    pub restricted: bool,
    pub safe_mode_pending: bool,
    pub plugins: Vec<Installed>,
    pub live: Vec<LiveAction>,
    pub commands: Vec<CommandDescription>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    ChangedDuringRead,
    TooLarge,
    InvalidIdentity,
    DuplicatePlugin,
    OrphanLiveAction,
    Stale,
    Missing,
    Hidden,
    NoAction,
    Exhausted,
    FocusIdentityCollision,
    InvalidContext,
    Disabled(Disabled),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Disabled {
    Restricted,
    RestrictedUnqualified,
    SafeModePending,
    SwitchedOff,
    PluginProblem,
    NoLiveReceipt,
    AmbiguousAction,
    ManifestUnqualified,
    ContextualPlace,
    NoRegisteredTarget,
    NoArtwork,
    EditorOpen,
    InputOwned,
    HostBusy,
    HostUnqualified,
    HostRefused,
}

impl Disabled {
    pub fn label(self) -> &'static str {
        match self {
            Self::Restricted => "Restricted mode holds this plugin off",
            Self::RestrictedUnqualified => "Restricted mode: exact allowed provenance not qualified by host",
            Self::SafeModePending => "Safe mode decision pending",
            Self::SwitchedOff => "Plugin switched off",
            Self::PluginProblem => "Plugin reported a problem",
            Self::NoLiveReceipt => "No current registered menu receipt",
            Self::AmbiguousAction => "Ambiguous action identity",
            Self::ManifestUnqualified => "Named manifest/card action; exact registration receipt unavailable here",
            Self::ContextualPlace => "Requires its actual layer/frame/pen/canvas owner",
            Self::NoRegisteredTarget => "App action or missing command target · unavailable here",
            Self::NoArtwork => "No artwork open",
            Self::EditorOpen => "Artwork editor owns input",
            Self::InputOwned => "Canvas input or another command owns the action",
            Self::HostBusy => "Action owner busy",
            Self::HostUnqualified => "Native action route not qualified",
            Self::HostRefused => "Action owner refused",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    Manifest,
    Registered(Registration),
    NotLive,
    Ambiguous,
}

impl Route {
    pub fn label(self) -> &'static str {
        match self {
            Self::Manifest => "Named manifest/card action",
            Self::Registered(_) => "Registered menu callback",
            Self::NotLive => "Card description only",
            Self::Ambiguous => "Ambiguous action",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActionRecord {
    pub description: ActionDescription,
    pub route: Route,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandOwner {
    Application,
    Installed,
    Unmatched,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandRecord {
    pub description: CommandDescription,
    pub owner: CommandOwner,
    pub duplicate: bool,
}

impl CommandRecord {
    pub fn note(&self) -> &'static str {
        if self.duplicate {
            "Ambiguous command name · inspection only"
        } else {
            match self.owner {
                CommandOwner::Application => "App command API · inspection only",
                CommandOwner::Installed => "Registered command name · no callback receipt; inspection only",
                CommandOwner::Unmatched => "Owner not in this inventory capture · inspection only",
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PluginStatus {
    Restricted,
    Problem,
    Off,
    Enabled,
}

impl PluginStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Restricted => "Held back",
            Self::Problem => "Problem",
            Self::Off => "Off",
            Self::Enabled => "Enabled",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plugin {
    pub info: Installed,
    pub actions: Vec<ActionRecord>,
    pub commands: Vec<CommandRecord>,
}

impl Plugin {
    pub fn status(&self) -> PluginStatus {
        if self.info.held_back {
            PluginStatus::Restricted
        } else if self.info.problem.is_some() {
            PluginStatus::Problem
        } else if !self.info.on {
            PluginStatus::Off
        } else {
            PluginStatus::Enabled
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inventory {
    generation: u64,
    pub restricted: bool,
    pub safe_mode_pending: bool,
    plugins: Vec<Plugin>,
    app_commands: Vec<CommandRecord>,
    unmatched_commands: Vec<CommandRecord>,
}

impl Inventory {
    /// Public core reads are sequential: a matching generation is only a
    /// bracket test, not proof of an atomic host registry snapshot.
    pub fn from_readout(read: Readout) -> Result<Self, Error> {
        if read.before != read.after {
            return Err(Error::ChangedDuringRead);
        }
        if read.plugins.len() > MAX_PLUGINS
            || read.live.len() > MAX_ACTIONS
            || read.commands.len() > MAX_COMMANDS
            || read
                .plugins
                .iter()
                .try_fold(0_usize, |count, p| count.checked_add(p.actions.len()))
                .is_none_or(|n| n > MAX_ACTIONS)
        {
            return Err(Error::TooLarge);
        }
        let mut listed = BTreeMap::new();
        for mut info in read.plugins {
            if !usable_id(&info.id) || !usable_id(&info.version) || info.id.contains(':') {
                return Err(Error::InvalidIdentity);
            }
            if info.actions.iter().any(|a| !usable_id(&a.key) || owner_of_action(&a.key) != Some(info.id.as_str())) {
                return Err(Error::InvalidIdentity);
            }
            info.name = display_text(&info.name, 120);
            info.description = display_text(&info.description, 512);
            info.publisher = display_text(&info.publisher, 120);
            info.problem = info.problem.map(|s| display_text(&s, 256));
            if info.name.trim().is_empty() {
                info.name = info.id.clone();
            }
            let id = info.id.clone();
            if listed.insert(id, Plugin { info, actions: vec![], commands: vec![] }).is_some() {
                return Err(Error::DuplicatePlugin);
            }
        }
        // Index exact descriptors; labels are data, not execution identifiers.
        let mut live = BTreeMap::<ActionDescription, Vec<Evidence>>::new();
        for item in read.live {
            let owner = owner_of_action(&item.description.key).ok_or(Error::InvalidIdentity)?;
            if !listed.contains_key(owner) {
                return Err(Error::OrphanLiveAction);
            }
            if !usable_id(&item.description.key) {
                return Err(Error::InvalidIdentity);
            }
            live.entry(item.description).or_default().push(item.evidence);
        }
        for plugin in listed.values_mut() {
            let mut keys = BTreeMap::<&str, usize>::new();
            for a in &plugin.info.actions {
                *keys.entry(a.key.as_str()).or_default() += 1;
            }
            for description in &plugin.info.actions {
                let receipts = live.remove(description).unwrap_or_default();
                let route =
                    if keys.get(description.key.as_str()).copied().unwrap_or_default() != 1 || receipts.len() > 1 {
                        Route::Ambiguous
                    } else {
                        match receipts.first() {
                            Some(Evidence::Manifest) => Route::Manifest,
                            Some(Evidence::Registered(reg)) if reg.menu != 0 => Route::Registered(*reg),
                            Some(Evidence::Registered(_)) => Route::Ambiguous,
                            None => Route::NotLive,
                        }
                    };
                plugin.actions.push(ActionRecord { description: description.clone(), route });
            }
            plugin.actions.sort_by(|a, b| {
                a.description
                    .label
                    .to_lowercase()
                    .cmp(&b.description.label.to_lowercase())
                    .then_with(|| a.description.key.cmp(&b.description.key))
            });
        }
        if !live.is_empty() {
            return Err(Error::OrphanLiveAction);
        }
        let mut names = BTreeMap::<String, usize>::new();
        for command in &read.commands {
            if !usable_id(&command.name) {
                return Err(Error::InvalidIdentity);
            }
            *names.entry(command.name.clone()).or_default() += 1;
        }
        let mut app_commands = Vec::new();
        let mut unmatched_commands = Vec::new();
        for command in read.commands {
            let duplicate = names.get(&command.name).copied().unwrap_or_default() != 1;
            let owner = command.name.split_once(':').map(|(id, _)| id.to_owned());
            match owner {
                None => app_commands.push(CommandRecord {
                    description: command,
                    owner: CommandOwner::Application,
                    duplicate,
                }),
                Some(id) => {
                    if let Some(plugin) = listed.get_mut(&id) {
                        plugin.commands.push(CommandRecord {
                            description: command,
                            owner: CommandOwner::Installed,
                            duplicate,
                        });
                    } else {
                        unmatched_commands.push(CommandRecord {
                            description: command,
                            owner: CommandOwner::Unmatched,
                            duplicate,
                        });
                    }
                }
            }
        }
        let sort_commands = |records: &mut Vec<CommandRecord>| {
            records.sort_by(|a, b| {
                a.description
                    .group
                    .to_lowercase()
                    .cmp(&b.description.group.to_lowercase())
                    .then_with(|| a.description.label.to_lowercase().cmp(&b.description.label.to_lowercase()))
                    .then_with(|| a.description.name.cmp(&b.description.name))
            })
        };
        sort_commands(&mut app_commands);
        sort_commands(&mut unmatched_commands);
        let mut plugins: Vec<_> = listed.into_values().collect();
        for p in &mut plugins {
            sort_commands(&mut p.commands);
        }
        plugins.sort_by(|a, b| {
            a.info.name.to_lowercase().cmp(&b.info.name.to_lowercase()).then_with(|| a.info.id.cmp(&b.info.id))
        });
        Ok(Self {
            generation: read.after,
            restricted: read.restricted,
            safe_mode_pending: read.safe_mode_pending,
            plugins,
            app_commands,
            unmatched_commands,
        })
    }
    pub fn generation(&self) -> u64 {
        self.generation
    }
    pub fn plugins(&self) -> &[Plugin] {
        &self.plugins
    }
    pub fn app_commands(&self) -> &[CommandRecord] {
        &self.app_commands
    }
    pub fn unmatched_commands(&self) -> &[CommandRecord] {
        &self.unmatched_commands
    }
    fn plugin(&self, id: &str) -> Option<&Plugin> {
        self.plugins.iter().find(|p| p.info.id == id)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActionIdentity {
    pub plugin: String,
    pub version: String,
    pub description: ActionDescription,
    pub registration: Registration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Qualification {
    Ready,
    Busy,
    Unqualified,
    Refused,
}

/// Busy/idle of plugin internals is not a public core observation. This
/// host reports actual *action-owner* qualification, not plugin CPU status.
pub trait Host<Owner> {
    /// The public File/Catalogue source is not a trust classification.
    /// A host may affirm this only using actual qualified provenance.
    fn restricted_action_qualified(&self, _owner: Owner, _action: &ActionIdentity) -> bool {
        false
    }
    fn qualification(&self, owner: Owner, action: &ActionIdentity) -> Qualification;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Context<Owner> {
    pub owner: Owner,
    pub generation: u64,
    pub document_open: bool,
    pub editor_open: bool,
    pub ready: bool,
}

fn qualify<Owner: Copy>(
    inventory: &Inventory,
    plugin: &Plugin,
    action: &ActionRecord,
    context: Context<Owner>,
    host: &impl Host<Owner>,
) -> Result<ActionIdentity, Disabled> {
    if inventory.safe_mode_pending {
        return Err(Disabled::SafeModePending);
    }
    if plugin.info.held_back {
        return Err(Disabled::Restricted);
    }
    if plugin.info.problem.is_some() {
        return Err(Disabled::PluginProblem);
    }
    if !plugin.info.on {
        return Err(Disabled::SwitchedOff);
    }
    if display_text(&action.description.label, 120).trim().is_empty() {
        return Err(Disabled::AmbiguousAction);
    }
    let registration = match action.route {
        Route::Manifest => return Err(Disabled::ManifestUnqualified),
        Route::NotLive => return Err(Disabled::NoLiveReceipt),
        Route::Ambiguous => return Err(Disabled::AmbiguousAction),
        Route::Registered(reg) => reg,
    };
    // Only actual Card action placement is qualified as a standalone
    // inspector action. The other placements need their dedicated owner,
    // including current layer/frame or pen position, not guessed inputs.
    if action.description.place != Place::Card {
        return Err(Disabled::ContextualPlace);
    }
    // Core uses a zero target identity for App or Missing; the worker
    // admits only actual nonzero plugin command registrations.
    if registration.command == 0 {
        return Err(Disabled::NoRegisteredTarget);
    }
    if !context.document_open {
        return Err(Disabled::NoArtwork);
    }
    if context.editor_open {
        return Err(Disabled::EditorOpen);
    }
    if !context.ready {
        return Err(Disabled::InputOwned);
    }
    let identity = ActionIdentity {
        plugin: plugin.info.id.clone(),
        version: plugin.info.version.clone(),
        description: action.description.clone(),
        registration,
    };
    if inventory.restricted && !host.restricted_action_qualified(context.owner, &identity) {
        return Err(Disabled::RestrictedUnqualified);
    }
    match host.qualification(context.owner, &identity) {
        Qualification::Ready => Ok(identity),
        Qualification::Busy => Err(Disabled::HostBusy),
        Qualification::Unqualified => Err(Disabled::HostUnqualified),
        Qualification::Refused => Err(Disabled::HostRefused),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Category {
    #[default]
    All,
    Hooks,
    Filters,
    BrushSets,
    ArtworkKinds,
    LayerKinds,
    Actions,
    RegisteredCommands,
    AppCommands,
    UnmatchedCommands,
}

impl Category {
    pub const ALL: [Self; 10] = [
        Self::All,
        Self::Hooks,
        Self::Filters,
        Self::BrushSets,
        Self::ArtworkKinds,
        Self::LayerKinds,
        Self::Actions,
        Self::RegisteredCommands,
        Self::AppCommands,
        Self::UnmatchedCommands,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "Installed",
            Self::Hooks => "Hooks",
            Self::Filters => "Filters",
            Self::BrushSets => "Brush sets",
            Self::ArtworkKinds => "Artwork kinds",
            Self::LayerKinds => "Layer kinds",
            Self::Actions => "Actions",
            Self::RegisteredCommands => "Plugin commands",
            Self::AppCommands => "App command API",
            Self::UnmatchedCommands => "Unmatched commands",
        }
    }
    fn plugins(self) -> bool {
        !matches!(self, Self::AppCommands | Self::UnmatchedCommands)
    }
    fn matches(self, p: &Plugin) -> bool {
        match self {
            Self::All => true,
            Self::Hooks => p.info.parts.contains(&Part::Hooks),
            Self::Filters => p.info.parts.contains(&Part::Filter),
            Self::BrushSets => p.info.parts.contains(&Part::Brushes),
            Self::ArtworkKinds => p.info.artwork_kinds > 0,
            Self::LayerKinds => p.info.layer_kinds > 0,
            Self::Actions => !p.actions.is_empty(),
            Self::RegisteredCommands => !p.commands.is_empty(),
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Detail {
    #[default]
    About,
    Actions,
    Commands,
}
impl Detail {
    pub const ALL: [Self; 3] = [Self::About, Self::Actions, Self::Commands];
    pub fn label(self) -> &'static str {
        match self {
            Self::About => "About",
            Self::Actions => "Actions",
            Self::Commands => "Commands",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageKind {
    Plugins,
    Detail,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Page {
    pub total: usize,
    pub index: usize,
}

impl Page {
    fn at(total: usize, index: usize) -> Self {
        Self { total, index: index.min(total.saturating_sub(1) / PAGE) }
    }
    pub fn has_prev(self) -> bool {
        self.index > 0
    }
    pub fn has_next(self) -> bool {
        self.index < self.total.saturating_sub(1) / PAGE
    }
    fn start(self) -> usize {
        self.index * PAGE
    }
    pub fn label(self) -> String {
        if self.total == 0 {
            "0 entries".into()
        } else {
            format!("{}–{} of {}", self.start() + 1, (self.start() + PAGE).min(self.total), self.total)
        }
    }
}

fn contains_all(query: &str, fields: impl IntoIterator<Item = String>) -> bool {
    let hay = fields.into_iter().collect::<Vec<_>>().join(" ").to_lowercase();
    query.to_lowercase().split_whitespace().all(|word| hay.contains(word))
}

fn plugin_matches(query: &str, p: &Plugin) -> bool {
    // Preserve the shipping name/description search, additionally exposing
    // exact installed identity, publisher and real command/action metadata.
    contains_all(
        query,
        [
            p.info.name.clone(),
            p.info.description.clone(),
            p.info.id.clone(),
            p.info.publisher.clone(),
            p.info.version.clone(),
        ]
        .into_iter()
        .chain(p.actions.iter().flat_map(|a| [a.description.label.clone(), a.description.key.clone()]))
        .chain(
            p.commands
                .iter()
                .flat_map(|c| [c.description.name.clone(), c.description.label.clone(), c.description.group.clone()]),
        ),
    )
}

fn command_matches(query: &str, c: &CommandRecord) -> bool {
    contains_all(query, [c.description.name.clone(), c.description.label.clone(), c.description.group.clone()])
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    query: String,
    category: Category,
    selected: Option<String>,
    detail: Detail,
    plugin_page: usize,
    detail_page: usize,
}

impl State {
    pub fn query(&self) -> &str {
        &self.query
    }
    pub fn category(&self) -> Category {
        self.category
    }
    pub fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    /// Pure inspection navigation. The callback must first revalidate the
    /// current View and its owner stamp before supplying this event.
    pub fn navigate(&mut self, action: Navigation) {
        match action {
            Navigation::Query(query) => {
                self.query = query.chars().take(QUERY_CAP).collect();
                self.plugin_page = 0;
                self.detail_page = 0;
            }
            Navigation::Category(category) => {
                self.category = category;
                if category == Category::Actions {
                    self.detail = Detail::Actions;
                } else if category == Category::RegisteredCommands {
                    self.detail = Detail::Commands;
                }
                self.plugin_page = 0;
                self.detail_page = 0;
            }
            Navigation::Select(id) => {
                self.selected = Some(id);
                self.detail_page = 0;
            }
            Navigation::Detail(detail) => {
                self.detail = detail;
                self.detail_page = 0;
            }
            Navigation::Page { kind, next } => {
                let page = match kind {
                    PageKind::Plugins => &mut self.plugin_page,
                    PageKind::Detail => &mut self.detail_page,
                };
                *page = if next { page.saturating_add(1) } else { page.saturating_sub(1) };
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Navigation {
    Query(String),
    Category(Category),
    Select(String),
    Detail(Detail),
    Page { kind: PageKind, next: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp<Owner> {
    owner: Owner,
    generation: u64,
    publication: u64,
    focus_owner: OwnerEpoch,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ticket<Owner> {
    stamp: Stamp<Owner>,
    identity: ActionIdentity,
}

/// Non-cloneable admission to retrieve the actual captured weak receipt.
/// No runtime command or plugin action is executed by this type.
pub struct Accepted<Owner> {
    stamp: Stamp<Owner>,
    identity: ActionIdentity,
}

impl<Owner: Copy> Accepted<Owner> {
    pub fn owner(&self) -> Owner {
        self.stamp.owner
    }
    pub fn identity(&self) -> &ActionIdentity {
        &self.identity
    }
    pub fn generation(&self) -> u64 {
        self.stamp.generation
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginRow {
    pub id: String,
    pub name: String,
    pub publisher: String,
    pub version: String,
    pub status: PluginStatus,
    pub selected: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActionRow<Owner> {
    pub description: ActionDescription,
    pub route: Route,
    pub ticket: Result<Ticket<Owner>, Disabled>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchEditor {
    Ready,
    Unavailable(&'static str),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event<Owner> {
    Navigate(Navigation),
    Action(Ticket<Owner>),
    Focus(FocusId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request<Owner> {
    stamp: Stamp<Owner>,
    control: FocusId,
    event: Event<Owner>,
    origin: Origin,
}

impl<Owner: Copy> Request<Owner> {
    pub fn control(&self) -> FocusId {
        self.control
    }
    pub fn event(&self) -> &Event<Owner> {
        &self.event
    }
    pub fn origin(&self) -> Origin {
        self.origin
    }
}

/// Width/height are the owner-provided logical panel body. No invisible
/// tiny targets or invented widget modes when the panel cannot fit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Geometry {
    width: u32,
    height: u32,
    stacked: bool,
    fits: bool,
}

impl Geometry {
    pub const TARGET: u32 = 44;
    pub fn for_body(width: u32, height: u32) -> Self {
        Self {
            width: width.min(1000),
            height: height.min(840),
            stacked: width < 640,
            fits: width >= 280 && (if width < 640 { height >= 620 } else { height >= 450 }),
        }
    }
    pub fn fits(self) -> bool {
        self.fits
    }
}

/// Read-only selected metadata. No full action/command vectors or private
/// file/folder values are copied into a presentation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    pub id: String,
    pub name: String,
    pub description: String,
    pub version: String,
    pub publisher: String,
    pub status: PluginStatus,
    pub problem: Option<String>,
    pub source: Source,
    pub api: u32,
    pub experimental: bool,
    pub parts: Vec<Part>,
    pub permissions: Vec<Permission>,
    pub network: Network,
    pub settings: usize,
    pub features: usize,
    pub brush_controls: usize,
    pub artwork_kinds: usize,
    pub layer_kinds: usize,
    pub action_count: usize,
    pub command_count: usize,
}
impl Summary {
    fn of(p: &Plugin) -> Self {
        let i = &p.info;
        Self {
            id: i.id.clone(),
            name: i.name.clone(),
            description: i.description.clone(),
            version: i.version.clone(),
            publisher: i.publisher.clone(),
            status: p.status(),
            problem: i.problem.clone(),
            source: i.source,
            api: i.api,
            experimental: i.experimental,
            parts: i.parts.clone(),
            permissions: i.permissions.clone(),
            network: i.network,
            settings: i.settings,
            features: i.features,
            brush_controls: i.brush_controls,
            artwork_kinds: i.artwork_kinds,
            layer_kinds: i.layer_kinds,
            action_count: p.actions.len(),
            command_count: p.commands.len(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View<Owner> {
    stamp: Stamp<Owner>,
    scope: Scope,
    pub editor: SearchEditor,
    pub geometry: Geometry,
    pub query: String,
    pub category: Category,
    pub detail: Detail,
    pub restricted: bool,
    pub safe_mode_pending: bool,
    pub plugin_page: Page,
    pub detail_page: Page,
    pub rows: Vec<PluginRow>,
    pub selected: Option<Summary>,
    pub actions: Vec<ActionRow<Owner>>,
    pub commands: Vec<CommandRecord>,
    pub installed_count: usize,
    pub app_command_count: usize,
    pub unmatched_count: usize,
}

fn stable_control(domain: &str, key: &str) -> u64 {
    let mut hash = 0xcbf29ce484222325_u64;
    for b in domain.bytes().chain([0]).chain(key.bytes()) {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash | (1_u64 << 63)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ControlSpec<Owner> {
    id: FocusId,
    label: String,
    key: &'static str,
    role: FocusRole,
    event: Option<Event<Owner>>,
}

impl<Owner: Copy + Eq> View<Owner> {
    pub fn generation(&self) -> u64 {
        self.stamp.generation
    }
    pub fn focus_owner(&self) -> OwnerEpoch {
        self.stamp.focus_owner
    }
    fn id(&self, key: u64) -> FocusId {
        FocusId { owner: self.stamp.focus_owner, control: key }
    }
    pub fn search_id(&self) -> FocusId {
        self.id(1)
    }
    pub fn plugin_id(&self, key: &str) -> FocusId {
        self.id(stable_control("plugin", key))
    }
    fn action_id(&self, row: &ActionRow<Owner>) -> FocusId {
        // Callback re-registration must change native focus identity too;
        // a held Enter must not survive replacement under the same label/key.
        let key = format!(
            "{}:{}:{:?}:{:?}",
            self.selected.as_ref().map_or("", |p| p.version.as_str()),
            row.description.key,
            row.description.place,
            row.route
        );
        self.id(stable_control("action", &key))
    }

    fn nav(&self, id: u64, label: &'static str, role: FocusRole, n: Navigation) -> ControlSpec<Owner> {
        ControlSpec { id: self.id(id), label: label.into(), key: label, role, event: Some(Event::Navigate(n)) }
    }
    fn specs(&self) -> Vec<ControlSpec<Owner>> {
        if !self.geometry.fits {
            return vec![];
        }
        let mut specs = Vec::new();
        if self.editor == SearchEditor::Ready {
            specs.push(ControlSpec {
                id: self.search_id(),
                label: "Find an installed plugin or command".into(),
                key: "plugin-inspector.search",
                role: FocusRole::TextField,
                event: None,
            });
        }
        for (i, category) in Category::ALL.into_iter().enumerate() {
            specs.push(self.nav(10 + i as u64, category.label(), FocusRole::Tab, Navigation::Category(category)));
        }
        if self.category.plugins() {
            for row in &self.rows {
                specs.push(ControlSpec {
                    id: self.plugin_id(&row.id),
                    label: row.name.clone(),
                    key: "plugin-inspector.installed",
                    role: FocusRole::Button,
                    event: Some(Event::Navigate(Navigation::Select(row.id.clone()))),
                });
            }
            specs.extend(self.page_specs(PageKind::Plugins, self.plugin_page, 40));
            if self.selected.is_some() {
                for (i, detail) in Detail::ALL.into_iter().enumerate() {
                    specs.push(self.nav(30 + i as u64, detail.label(), FocusRole::Tab, Navigation::Detail(detail)));
                }
            }
        }
        // Disabled/ambiguous rows are readable but have no activation or
        // focus handle. Only eligible registered receipts become controls.
        for action in &self.actions {
            if let Ok(ticket) = &action.ticket {
                specs.push(ControlSpec {
                    id: self.action_id(action),
                    label: display_text(&action.description.label, 120),
                    key: "plugin-inspector.registered-action",
                    role: FocusRole::Button,
                    event: Some(Event::Action(ticket.clone())),
                });
            }
        }
        if !self.category.plugins() || self.detail != Detail::About {
            specs.extend(self.page_specs(PageKind::Detail, self.detail_page, 42));
        }
        specs
    }
    fn page_specs(&self, kind: PageKind, page: Page, base: u64) -> Vec<ControlSpec<Owner>> {
        let mut rows = Vec::new();
        if page.has_prev() {
            rows.push(self.nav(
                base,
                if kind == PageKind::Plugins { "Previous plugins page" } else { "Previous detail page" },
                FocusRole::Button,
                Navigation::Page { kind, next: false },
            ));
        }
        if page.has_next() {
            rows.push(self.nav(
                base + 1,
                if kind == PageKind::Plugins { "Next plugins page" } else { "Next detail page" },
                FocusRole::Button,
                Navigation::Page { kind, next: true },
            ));
        }
        rows
    }
    pub fn controls(&self) -> Vec<Control> {
        self.specs()
            .into_iter()
            .enumerate()
            .map(|(i, s)| Control {
                id: s.id,
                scope: self.scope,
                role: s.role,
                label_key: s.key,
                label: s.label,
                tab_order: u32::try_from(i).unwrap_or(u32::MAX),
                visible: true,
                enabled: true,
            })
            .collect()
    }
    pub fn activate(&self, id: FocusId, origin: Origin) -> Result<Request<Owner>, Error> {
        if origin == Origin::Programmatic {
            return Err(Error::NoAction);
        }
        let spec = self.specs().into_iter().find(|s| s.id == id).ok_or(Error::Hidden)?;
        let event = spec.event.ok_or(Error::NoAction)?;
        Ok(Request { stamp: self.stamp, control: id, event, origin })
    }
    pub fn request_focus(&self, id: FocusId, origin: Origin) -> Result<Request<Owner>, Error> {
        if !self.specs().iter().any(|s| s.id == id) {
            return Err(Error::Hidden);
        }
        Ok(Request { stamp: self.stamp, control: id, event: Event::Focus(id), origin })
    }
    pub fn edit_query(&self, committed: &str) -> Result<Request<Owner>, Error> {
        if !self.geometry.fits || self.editor != SearchEditor::Ready {
            return Err(Error::Hidden);
        }
        Ok(Request {
            stamp: self.stamp,
            control: self.search_id(),
            event: Event::Navigate(Navigation::Query(committed.chars().take(QUERY_CAP).collect())),
            origin: Origin::Programmatic,
        })
    }
    pub fn validate(&self, request: &Request<Owner>) -> Result<(), Error> {
        if request.stamp != self.stamp {
            return Err(Error::Stale);
        }
        let expected = match &request.event {
            Event::Focus(id) => self.request_focus(*id, request.origin)?,
            Event::Navigate(Navigation::Query(query)) => self.edit_query(query)?,
            _ => self.activate(request.control, request.origin)?,
        };
        if expected != *request {
            return Err(Error::Stale);
        }
        Ok(())
    }
}

pub struct Projection<Owner> {
    pub context: Context<Owner>,
    pub focus_owner: OwnerEpoch,
    pub scope: Scope,
    pub geometry: Geometry,
    pub editor: SearchEditor,
}

pub struct Gate<Owner> {
    sequence: u64,
    current: Option<Stamp<Owner>>,
}

impl<Owner: Copy + Eq> Default for Gate<Owner> {
    fn default() -> Self {
        Self { sequence: 0, current: None }
    }
}

impl<Owner: Copy + Eq> Gate<Owner> {
    /// Host reads a live detached inventory; a stale generation is a typed
    /// refusal, not a fallback to fabricated bundled plugins.
    pub fn project(
        &mut self,
        inventory: &Inventory,
        state: &mut State,
        projection: Projection<Owner>,
        host: &impl Host<Owner>,
    ) -> Result<View<Owner>, Error> {
        self.current = None;
        let Projection { context, focus_owner, scope, geometry, editor } = projection;
        if context.generation != inventory.generation {
            return Err(Error::Stale);
        }
        if matches!(scope,Scope::Modal(id) if id!=focus_owner)
            || matches!(editor,SearchEditor::Unavailable(reason) if reason.trim().is_empty())
        {
            return Err(Error::InvalidContext);
        }
        self.sequence = self.sequence.checked_add(1).ok_or(Error::Exhausted)?;
        let stamp =
            Stamp { owner: context.owner, generation: context.generation, publication: self.sequence, focus_owner };
        let matching: Vec<_> = if state.category.plugins() {
            inventory.plugins.iter().filter(|p| state.category.matches(p) && plugin_matches(&state.query, p)).collect()
        } else {
            vec![]
        };
        if state.category.plugins()
            && state.selected.as_ref().is_none_or(|id| !matching.iter().any(|p| p.info.id == *id))
        {
            state.selected = matching.first().map(|p| p.info.id.clone());
            state.detail_page = 0;
        }
        let page = Page::at(matching.len(), state.plugin_page);
        state.plugin_page = page.index;
        let rows = matching
            .iter()
            .skip(page.start())
            .take(PAGE)
            .map(|p| PluginRow {
                id: p.info.id.clone(),
                name: p.info.name.clone(),
                publisher: p.info.publisher.clone(),
                version: p.info.version.clone(),
                status: p.status(),
                selected: state.selected.as_deref() == Some(p.info.id.as_str()),
            })
            .collect();
        let current = if state.category.plugins() {
            matching.iter().find(|p| state.selected.as_deref() == Some(p.info.id.as_str())).copied()
        } else {
            None
        };
        let mut actions = Vec::new();
        let mut commands = Vec::new();
        let mut detail_page = Page::default();
        if let Some(plugin) = current {
            match state.detail {
                Detail::About => {}
                Detail::Actions => {
                    detail_page = Page::at(plugin.actions.len(), state.detail_page);
                    for action in plugin.actions.iter().skip(detail_page.start()).take(PAGE) {
                        actions.push(ActionRow {
                            description: action.description.clone(),
                            route: action.route,
                            ticket: qualify(inventory, plugin, action, context, host)
                                .map(|identity| Ticket { stamp, identity }),
                        });
                    }
                }
                Detail::Commands => {
                    detail_page = Page::at(plugin.commands.len(), state.detail_page);
                    commands.extend(plugin.commands.iter().skip(detail_page.start()).take(PAGE).cloned());
                }
            }
        } else if !state.category.plugins() {
            let source = if state.category == Category::AppCommands {
                &inventory.app_commands
            } else {
                &inventory.unmatched_commands
            };
            let filtered: Vec<_> = source.iter().filter(|c| command_matches(&state.query, c)).collect();
            detail_page = Page::at(filtered.len(), state.detail_page);
            commands.extend(filtered.into_iter().skip(detail_page.start()).take(PAGE).cloned());
        }
        state.detail_page = detail_page.index;
        let view = View {
            stamp,
            scope,
            editor,
            geometry,
            query: state.query.clone(),
            category: state.category,
            detail: state.detail,
            restricted: inventory.restricted,
            safe_mode_pending: inventory.safe_mode_pending,
            plugin_page: page,
            detail_page,
            rows,
            selected: current.map(Summary::of),
            actions,
            commands,
            installed_count: inventory.plugins.len(),
            app_command_count: inventory.app_commands.len(),
            unmatched_count: inventory.unmatched_commands.len(),
        };
        let mut seen = BTreeSet::new();
        if view.controls().iter().any(|c| !seen.insert(c.id)) {
            return Err(Error::FocusIdentityCollision);
        }
        self.current = Some(stamp);
        Ok(view)
    }

    /// The host provides current inventory and context again. Consume the
    /// exact current publication before requalification so an old callback
    /// cannot be revived after availability changes. No execution occurs.
    pub fn admit(
        &mut self,
        ticket: Ticket<Owner>,
        inventory: &Inventory,
        context: Context<Owner>,
        host: &impl Host<Owner>,
    ) -> Result<Accepted<Owner>, Error> {
        if self.current != Some(ticket.stamp) {
            return Err(Error::Stale);
        }
        self.current = None;
        if context.owner != ticket.stamp.owner
            || context.generation != ticket.stamp.generation
            || inventory.generation != ticket.stamp.generation
        {
            return Err(Error::Stale);
        }
        let p = inventory.plugin(&ticket.identity.plugin).ok_or(Error::Missing)?;
        if p.info.version != ticket.identity.version {
            return Err(Error::Stale);
        }
        let action = p
            .actions
            .iter()
            .find(|a| {
                a.description == ticket.identity.description
                    && a.route == Route::Registered(ticket.identity.registration)
            })
            .ok_or(Error::Stale)?;
        let live = qualify(inventory, p, action, context, host).map_err(Error::Disabled)?;
        if live != ticket.identity {
            return Err(Error::Stale);
        }
        Ok(Accepted { stamp: ticket.stamp, identity: live })
    }
    pub fn revoke(&mut self) {
        self.current = None;
    }
}

/// Source-linked read adapter. It receives the already-owned plugin store,
/// never constructs one (which might load/start plugin code).
#[cfg(feature = "core-adapter")]
pub mod core_adapter {
    use super::*;
    use menrva_core as core;
    use std::sync::{Arc, Weak};

    fn source(s: core::PluginSource) -> Source {
        match s {
            core::PluginSource::File => Source::File,
            core::PluginSource::Catalogue => Source::Catalogue,
        }
    }
    fn part(p: core::PluginPart) -> Part {
        match p {
            core::PluginPart::Hooks => Part::Hooks,
            core::PluginPart::Filter => Part::Filter,
            core::PluginPart::Brushes => Part::Brushes,
        }
    }
    fn place(p: core::PluginPlace) -> Place {
        match p {
            core::PluginPlace::Card => Place::Card,
            core::PluginPlace::Adjustments => Place::Adjustments,
            core::PluginPlace::Layer => Place::Layer,
            core::PluginPlace::Frame => Place::Frame,
            core::PluginPlace::Canvas => Place::Canvas,
            core::PluginPlace::Pen => Place::Pen,
            core::PluginPlace::Layers => Place::Layers,
        }
    }
    fn core_place(p: Place) -> core::PluginPlace {
        match p {
            Place::Card => core::PluginPlace::Card,
            Place::Adjustments => core::PluginPlace::Adjustments,
            Place::Layer => core::PluginPlace::Layer,
            Place::Frame => core::PluginPlace::Frame,
            Place::Canvas => core::PluginPlace::Canvas,
            Place::Pen => core::PluginPlace::Pen,
            Place::Layers => core::PluginPlace::Layers,
        }
    }
    fn action(a: &core::PluginAction) -> ActionDescription {
        ActionDescription { key: a.key.clone(), label: a.label.clone(), place: place(a.place) }
    }
    // PluginPermission's module path is not public at this baseline. The
    // actual public field has Debug; map known source enum spellings only
    // for information, never to authorize or infer a live permission.
    fn permission(name: &str) -> Permission {
        match name {
            "ArtworkRead" => Permission::ArtworkRead,
            "ArtworkWrite" => Permission::ArtworkWrite,
            "Brush" => Permission::Brush,
            "Notice" => Permission::Notice,
            "Panel" => Permission::Panel,
            "BrushData" => Permission::BrushData,
            "View" => Permission::View,
            _ => Permission::UnknownLegacy,
        }
    }
    fn installed(p: core::PluginInfo) -> Installed {
        let network_key = format!("{}/network", p.id);
        let mut states = p.controls.iter().filter_map(|c| match c {
            core::PluginControl::Switch { control } if control.key == network_key => Some(control.on),
            _ => None,
        });
        let first = states.next();
        let network = if states.next().is_some() {
            Network::Conflicting
        } else {
            match first {
                Some(true) => Network::Allowed,
                Some(false) => Network::Disallowed,
                None => Network::NotReported,
            }
        };
        // Never copy settings' selected file/folder values, image bytes or
        // arbitrary plugin content into the detached inspector projection.
        Installed {
            id: p.id,
            name: p.name,
            description: p.description,
            version: p.version,
            publisher: p.publisher,
            source: source(p.source),
            parts: p.holds.into_iter().map(part).collect(),
            api: p.api,
            experimental: p.experimental,
            on: p.on,
            held_back: p.held_back,
            problem: p.problem,
            permissions: p.permissions.iter().map(|p| permission(&format!("{p:?}"))).collect(),
            network,
            settings: p.controls.len(),
            brush_controls: p.brush_controls.len(),
            features: p.features.len(),
            artwork_kinds: p.kinds.len(),
            layer_kinds: p.layer_kinds.len(),
            actions: p.actions.iter().map(action).collect(),
        }
    }

    struct CapturedReceipt {
        description: ActionDescription,
        registration: Registration,
        owned: core::OwnedMenuAction,
    }

    /// The inventory is detached; only this private store holds weak runtime
    /// callback receipts. It never keeps a stopped plugin alive.
    pub struct Capture {
        manager: Weak<core::Plugins>,
        inventory: Inventory,
        receipts: Vec<CapturedReceipt>,
    }

    /// Still bound to the accepted command-owner token; do not hand a bare
    /// callback to a different artwork after a window/session transition.
    pub struct BoundReceipt<Owner> {
        owner: Owner,
        generation: u64,
        manager: Weak<core::Plugins>,
        restricted: bool,
        identity: ActionIdentity,
        owned: core::OwnedMenuAction,
    }
    impl<Owner: Copy + Eq> BoundReceipt<Owner> {
        pub fn owner(&self) -> Owner {
            self.owner
        }
        pub fn identity(&self) -> &ActionIdentity {
            &self.identity
        }
        // Release immediately within the actual qualified owner's dispatch;
        // core still checks the live registration and exact CanvasSession.
        pub fn into_owned(
            self,
            current_owner: Owner,
            plugins: &Arc<core::Plugins>,
        ) -> Result<core::OwnedMenuAction, Error> {
            if current_owner != self.owner
                || plugins.generation() != self.generation
                || !self.manager.ptr_eq(&Arc::downgrade(plugins))
                || plugins.restricted() != self.restricted
                || plugins.safe_mode_offer().is_some()
            {
                return Err(Error::Stale);
            }
            Ok(self.owned)
        }
    }

    impl Capture {
        pub fn read(plugins: &Arc<core::Plugins>) -> Result<Self, Error> {
            let before = plugins.generation();
            let restricted = plugins.restricted();
            let safe_mode_pending = plugins.safe_mode_offer().is_some();
            let infos = plugins.plugins();
            if infos.len() > MAX_PLUGINS
                || infos
                    .iter()
                    .try_fold(0_usize, |count, p| count.checked_add(p.actions.len()))
                    .is_none_or(|n| n > MAX_ACTIONS)
            {
                return Err(Error::TooLarge);
            }
            let commands = plugins.commands();
            if commands.len() > MAX_COMMANDS {
                return Err(Error::TooLarge);
            }
            let mut live = Vec::new();
            let mut receipts = Vec::new();
            for location in Place::ALL {
                let placed = plugins.placed_actions_in(core_place(location));
                if placed.len() > MAX_ACTIONS.saturating_sub(live.len()) {
                    return Err(Error::TooLarge);
                }
                for item in placed {
                    let description = action(item.action());
                    let callback = item.callback_identity();
                    match item {
                        core::PlacedPluginAction::Manifest(_) => {
                            live.push(LiveAction { description, evidence: Evidence::Manifest });
                        }
                        core::PlacedPluginAction::Registered(owned) => {
                            let (menu, command) = callback.ok_or(Error::InvalidIdentity)?;
                            let registration = Registration { menu, command };
                            live.push(LiveAction {
                                description: description.clone(),
                                evidence: Evidence::Registered(registration),
                            });
                            // Only Card is available as an inspector action;
                            // placed context rows remain visible but unarmed.
                            if location == Place::Card {
                                receipts.push(CapturedReceipt { description, registration, owned });
                            }
                        }
                    }
                }
            }
            let after = plugins.generation();
            if plugins.restricted() != restricted || plugins.safe_mode_offer().is_some() != safe_mode_pending {
                return Err(Error::ChangedDuringRead);
            }
            let inventory = Inventory::from_readout(Readout {
                before,
                after,
                restricted,
                safe_mode_pending,
                plugins: infos.into_iter().map(installed).collect(),
                live,
                commands: commands
                    .into_iter()
                    .map(|c| CommandDescription { name: c.name, label: c.label, group: c.group, args: c.args })
                    .collect(),
            })?;
            Ok(Self { manager: Arc::downgrade(plugins), inventory, receipts })
        }
        pub fn inventory(&self) -> &Inventory {
            &self.inventory
        }

        /// Return the ORIGINAL weak receipt after current registration and
        /// store checks; never re-resolve a name into a new command. Only a
        /// previously consumed Gate::admit can provide Accepted.
        /// The actual host still calls the existing core owned-menu route,
        /// checks current CanvasSession, and handles its accepted/uncertain
        /// dispatch receipt on the proper application owner. No call here.
        pub fn take_registered<Owner: Copy>(
            &mut self,
            accepted: Accepted<Owner>,
            plugins: &Arc<core::Plugins>,
        ) -> Result<BoundReceipt<Owner>, Error> {
            let identity = accepted.identity;
            let generation = accepted.stamp.generation;
            if generation != self.inventory.generation
                || plugins.generation() != generation
                || !self.manager.ptr_eq(&Arc::downgrade(plugins))
                || plugins.restricted() != self.inventory.restricted
                || plugins.safe_mode_offer().is_some()
            {
                return Err(Error::Stale);
            }
            let p = self.inventory.plugin(&identity.plugin).ok_or(Error::Missing)?;
            if p.info.version != identity.version || identity.description.place != Place::Card {
                return Err(Error::Stale);
            }
            let matching = self
                .receipts
                .iter()
                .enumerate()
                .filter(|(_, r)| r.description == identity.description && r.registration == identity.registration)
                .map(|(i, _)| i)
                .collect::<Vec<_>>();
            let [index] = matching.as_slice() else { return Err(Error::Stale) };
            let live_plugin = plugins
                .plugins()
                .into_iter()
                .filter(|p| {
                    p.id == identity.plugin
                        && p.version == identity.version
                        && p.on
                        && !p.held_back
                        && p.problem.is_none()
                        && p.actions.iter().any(|a| action(a) == identity.description)
                })
                .count();
            if live_plugin != 1 {
                return Err(Error::Stale);
            }
            let current = plugins.placed_actions_in(core::PluginPlace::Card);
            let exact = current
                .iter()
                .filter(|r| {
                    r.callback_identity() == Some((identity.registration.menu, identity.registration.command))
                        && action(r.action()) == identity.description
                })
                .count();
            if exact != 1
                || plugins.generation() != generation
                || plugins.restricted() != self.inventory.restricted
                || plugins.safe_mode_offer().is_some()
            {
                return Err(Error::Stale);
            }
            Ok(BoundReceipt {
                owner: accepted.stamp.owner,
                generation,
                manager: self.manager.clone(),
                restricted: self.inventory.restricted,
                identity,
                owned: self.receipts.remove(*index).owned,
            })
        }
    }
}

/// Actual reusable GPUI inspector elements. The shell injects a genuine
/// query editor and the existing focus registry handles, not another owner.
pub mod native {
    use super::*;
    use gpui::{
        AccessibleAction, AnyElement, ClickEvent, Context as GpuiContext, Div, FocusHandle, FontWeight, Role,
        ScrollHandle, Stateful, Window, div, prelude::*, px, rgb,
    };
    use std::rc::Rc;

    #[derive(Clone, Copy, Debug)]
    pub struct Colours {
        pub surface: u32,
        pub recessed: u32,
        pub edge: u32,
        pub ink: u32,
        pub muted: u32,
        pub selected: u32,
        pub focus: u32,
        pub warning: u32,
    }
    impl Colours {
        pub const DARK: Self = Self {
            surface: 0x222124,
            recessed: 0x19181a,
            edge: 0x343136,
            ink: 0xece7e2,
            muted: 0xbbb2b5,
            selected: 0x44292f,
            focus: 0x50b8aa,
            warning: 0xf0b1ad,
        };
    }

    pub type Dispatch<T, Owner> = Rc<dyn Fn(&mut T, Request<Owner>, &mut Window, &mut GpuiContext<T>)>;

    pub struct EditorPart {
        pub element: AnyElement,
        pub focus: FocusHandle,
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum RenderError {
        BodyTooSmall,
        EditorMismatch,
        MissingFocus(FocusId),
        DuplicateFocus(FocusId),
        InvalidRequest,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct RevealKey {
        owner: OwnerEpoch,
        category: Category,
        tab: Option<Detail>,
        page: usize,
        selected: Option<FocusId>,
        target: Option<(FocusId, usize)>,
    }
    #[derive(Default)]
    pub struct Reveal {
        plugin: Option<RevealKey>,
        detail: Option<RevealKey>,
    }

    pub struct Parts<'a, Owner> {
        pub view: &'a View<Owner>,
        pub editor: Option<EditorPart>,
        pub focus_handles: &'a [(FocusId, FocusHandle)],
        pub keyboard_focus: Option<FocusId>,
        pub plugin_scroll: &'a ScrollHandle,
        pub detail_scroll: &'a ScrollHandle,
        pub reveal: &'a mut Reveal,
        pub colours: Colours,
    }

    fn stable(id: FocusId) -> String {
        format!("plugin-inspector-{}-{}", id.owner.0.get(), id.control)
    }
    fn handle(handles: &[(FocusId, FocusHandle)], id: FocusId) -> Result<&FocusHandle, RenderError> {
        let mut iter = handles.iter().filter(|(key, _)| *key == id);
        let (_, handle) = iter.next().ok_or(RenderError::MissingFocus(id))?;
        if iter.next().is_some() || handles.iter().any(|(other, h)| *other != id && h == handle) {
            return Err(RenderError::DuplicateFocus(id));
        }
        Ok(handle)
    }

    fn bind<T: 'static, Owner: Copy + Eq + 'static>(
        element: Stateful<Div>,
        parts: &Parts<'_, Owner>,
        id: FocusId,
        dispatch: Dispatch<T, Owner>,
        cx: &GpuiContext<T>,
    ) -> Result<Stateful<Div>, RenderError> {
        let pointer = parts.view.activate(id, Origin::Pointer).map_err(|_| RenderError::InvalidRequest)?;
        let assistive = parts.view.activate(id, Origin::Assistive).map_err(|_| RenderError::InvalidRequest)?;
        let focus_req = parts.view.request_focus(id, Origin::Assistive).map_err(|_| RenderError::InvalidRequest)?;
        let weak = cx.weak_entity();
        let weak_focus = cx.weak_entity();
        let pointer_dispatch = Rc::clone(&dispatch);
        let focus_dispatch = Rc::clone(&dispatch);
        let colours = parts.colours;
        Ok(element
            .track_focus(handle(parts.focus_handles, id)?)
            .cursor_pointer()
            .focus_visible(move |s| s.border_color(rgb(colours.focus)))
            .on_click(cx.listener(move |shell, event: &ClickEvent, window, cx| {
                // The existing native focus owner consumes keyboard once.
                // Never dispatch GPUI's synthesized keyboard click here.
                if matches!(event, ClickEvent::Mouse(_) | ClickEvent::Touch(_)) {
                    pointer_dispatch(shell, pointer.clone(), window, cx);
                }
                cx.stop_propagation();
            }))
            .on_a11y_action(AccessibleAction::Click, move |_, window, app| {
                let _ = weak.update(app, |shell, cx| dispatch(shell, assistive.clone(), window, cx));
            })
            .on_a11y_action(AccessibleAction::Focus, move |_, window, app| {
                let _ = weak_focus.update(app, |shell, cx| focus_dispatch(shell, focus_req.clone(), window, cx));
            }))
    }

    fn navigation<T: 'static, Owner: Copy + Eq + 'static>(
        parts: &Parts<'_, Owner>,
        id: FocusId,
        label: &str,
        tab: Option<bool>,
        dispatch: Dispatch<T, Owner>,
        cx: &GpuiContext<T>,
    ) -> Result<Stateful<Div>, RenderError> {
        let stable = stable(id);
        let c = parts.colours;
        let accessible = parts
            .view
            .controls()
            .into_iter()
            .find(|control| control.id == id)
            .ok_or(RenderError::MissingFocus(id))?
            .label;
        let mut button = div()
            .id(stable.clone())
            .accessibility_id(stable)
            .role(if tab.is_some() { Role::Tab } else { Role::Button })
            .aria_label(accessible)
            .min_w(px(Geometry::TARGET as f32))
            .min_h(px(Geometry::TARGET as f32))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .px_2()
            .py_1()
            .rounded_md()
            .border_2()
            .border_color(rgb(if parts.keyboard_focus == Some(id) { c.focus } else { c.surface }))
            .bg(rgb(if tab == Some(true) { c.selected } else { c.recessed }))
            .text_sm()
            .child(label.to_owned());
        if let Some(selected) = tab {
            button = button.aria_selected(selected);
        }
        bind(button, parts, id, dispatch, cx)
    }

    fn paging<T: 'static, Owner: Copy + Eq + 'static>(
        parts: &Parts<'_, Owner>,
        kind: PageKind,
        dispatch: Dispatch<T, Owner>,
        cx: &GpuiContext<T>,
    ) -> Result<Div, RenderError> {
        let (page, base) = match kind {
            PageKind::Plugins => (parts.view.plugin_page, 40),
            PageKind::Detail => (parts.view.detail_page, 42),
        };
        let mut bar = div()
            .flex()
            .items_center()
            .justify_between()
            .gap_1()
            .min_w_0()
            .child(div().text_xs().text_color(rgb(parts.colours.muted)).child(page.label()));
        if page.has_prev() {
            bar = bar.child(navigation(parts, parts.view.id(base), "Previous", None, Rc::clone(&dispatch), cx)?);
        }
        if page.has_next() {
            bar = bar.child(navigation(parts, parts.view.id(base + 1), "Next", None, dispatch, cx)?);
        }
        Ok(bar)
    }

    fn summary(p: &Summary, c: Colours) -> Div {
        let byline = format!(
            "Version {} · {} · {}",
            display_text(&p.version, 80),
            if p.publisher.is_empty() { "Publisher not reported" } else { &p.publisher },
            p.source.label()
        );
        let parts = p.parts.iter().map(|p| p.label()).collect::<Vec<_>>().join(", ");
        let mut detail = div()
            .flex()
            .flex_col()
            .gap_2()
            .p_2()
            .min_w_0()
            .text_sm()
            .child(div().font_weight(FontWeight::SEMIBOLD).child(p.name.clone()))
            .child(div().text_xs().text_color(rgb(c.muted)).child(byline))
            .child(p.description.clone())
            .child(format!("{}{}", p.status.label(), if p.experimental { " · Experimental" } else { "" }))
            .child(div().text_xs().text_color(rgb(c.muted)).child(format!("ID: {}", display_text(&p.id, 160))))
            .child(format!("Parts: {}", if parts.is_empty() { "None reported" } else { &parts }))
            .child(format!("{} settings · {} features · {} brush controls", p.settings, p.features, p.brush_controls))
            .child(format!(
                "{} artwork kinds · {} layer kinds · {} actions · {} registered commands",
                p.artwork_kinds, p.layer_kinds, p.action_count, p.command_count
            ));
        if let Some(problem) = &p.problem {
            detail = detail.child(div().text_color(rgb(c.warning)).child(problem.clone()));
        }
        if p.api > 0 {
            detail=detail.child(div().text_color(rgb(c.warning)).child("Version 2 plugins can access and change artworks and their own files; internet access requires a grant. Only use trusted plugins."))
                .child(p.network.label());
        } else {
            let permissions = p.permissions.iter().map(|p| p.label()).collect::<Vec<_>>().join(", ");
            detail = detail.child(format!(
                "Declared legacy permissions: {}",
                if permissions.is_empty() { "None reported" } else { &permissions }
            ));
        }
        detail.child(
            div()
                .text_xs()
                .text_color(rgb(c.muted))
                .child("Enabled is not a runtime idle receipt. Plugin busy/idle is not exposed by this inventory."),
        )
    }

    fn reveal<Owner: Copy + Eq>(parts: &mut Parts<'_, Owner>) {
        let view = parts.view;
        let selected = view.rows.iter().enumerate().find(|(_, r)| r.selected).map(|(i, r)| (view.plugin_id(&r.id), i));
        let focused = view
            .rows
            .iter()
            .enumerate()
            .find(|(_, r)| Some(view.plugin_id(&r.id)) == parts.keyboard_focus)
            .map(|(i, r)| (view.plugin_id(&r.id), i));
        let target = focused.or(selected);
        let plugin = RevealKey {
            owner: view.focus_owner(),
            category: view.category,
            tab: None,
            page: view.plugin_page.index,
            selected: None,
            target,
        };
        if parts.reveal.plugin != Some(plugin) {
            if let Some((_, i)) = target {
                parts.plugin_scroll.scroll_to_item(i);
            } else {
                parts.plugin_scroll.scroll_to_top_of_item(0);
            }
            parts.reveal.plugin = Some(plugin);
        }
        let target = view
            .actions
            .iter()
            .enumerate()
            .find(|(_, r)| r.ticket.is_ok() && Some(view.action_id(r)) == parts.keyboard_focus)
            .map(|(i, r)| (view.action_id(r), i));
        let detail = RevealKey {
            owner: view.focus_owner(),
            category: view.category,
            tab: Some(view.detail),
            page: view.detail_page.index,
            selected: view.selected.as_ref().map(|p| view.plugin_id(&p.id)),
            target,
        };
        if parts.reveal.detail != Some(detail) {
            if let Some((_, i)) = target {
                parts.detail_scroll.scroll_to_item(i);
            } else if parts
                .reveal
                .detail
                .is_none_or(|old| RevealKey { target: None, ..old } != RevealKey { target: None, ..detail })
            {
                parts.detail_scroll.scroll_to_top_of_item(0);
            }
            parts.reveal.detail = Some(detail);
        }
    }

    pub fn render<T: 'static, Owner: Copy + Eq + 'static>(
        mut parts: Parts<'_, Owner>,
        dispatch: Dispatch<T, Owner>,
        cx: &GpuiContext<T>,
    ) -> Result<Stateful<Div>, RenderError> {
        let v = parts.view;
        let c = parts.colours;
        if !v.geometry.fits {
            return Err(RenderError::BodyTooSmall);
        }
        if parts.editor.is_some() != (v.editor == SearchEditor::Ready) {
            return Err(RenderError::EditorMismatch);
        }
        for control in v.controls() {
            handle(parts.focus_handles, control.id)?;
        }
        if let Some(id) = parts.keyboard_focus
            && !v.controls().iter().any(|c| c.id == id)
        {
            return Err(RenderError::MissingFocus(id));
        }
        if let Some(editor) = parts.editor.as_ref()
            && handle(parts.focus_handles, v.search_id())? != &editor.focus
        {
            return Err(RenderError::EditorMismatch);
        }
        reveal(&mut parts);
        let root_id = format!("plugin-inspector-{}", v.focus_owner().0.get());
        let mut root = div()
            .id(root_id.clone())
            .accessibility_id(root_id)
            .role(Role::Group)
            .aria_label("Installed plugins")
            .w(px(v.geometry.width as f32))
            .h(px(v.geometry.height as f32))
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .flex()
            .flex_col()
            .gap_2()
            .p_2()
            .bg(rgb(c.surface))
            .text_color(rgb(c.ink))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(format!("Installed plugins · {}", v.installed_count)));
        let state = if v.safe_mode_pending {
            "Safe mode decision pending"
        } else if v.restricted {
            "Restricted mode on"
        } else {
            "Restricted mode off"
        };
        root = root.child(
            div()
                .text_xs()
                .text_color(rgb(if v.safe_mode_pending || !v.restricted { c.warning } else { c.muted }))
                .child(state),
        );
        if let Some(editor) = parts.editor.take() {
            root = root.child(div().h(px(44.0)).w_full().min_w_0().overflow_hidden().child(editor.element));
        } else if let SearchEditor::Unavailable(reason) = v.editor {
            root =
                root.child(div().text_sm().text_color(rgb(c.warning)).child(format!("Search unavailable: {reason}")));
        }
        let filter_id = format!("plugin-filter-{}", v.focus_owner().0.get());
        let mut filters =
            div().id(filter_id).role(Role::TabList).aria_label("Plugin categories").flex().flex_wrap().gap_1();
        for (i, category) in Category::ALL.into_iter().enumerate() {
            filters = filters.child(navigation(
                &parts,
                v.id(10 + i as u64),
                category.label(),
                Some(category == v.category),
                Rc::clone(&dispatch),
                cx,
            )?);
        }
        root = root.child(filters);
        let mut body = div().flex_1().min_h_0().min_w_0().flex().gap_2();
        if v.geometry.stacked {
            body = body.flex_col();
        }
        if v.category.plugins() {
            let list_id = format!("plugin-installed-list-{}", v.focus_owner().0.get());
            let mut list = div()
                .id(list_id)
                .role(Role::ListBox)
                .aria_label("Installed plugin results")
                .min_w_0()
                .min_h_0()
                .flex_1()
                .flex()
                .flex_col()
                .gap_1()
                .overflow_y_scroll()
                .track_scroll(parts.plugin_scroll);
            for row in &v.rows {
                let id = v.plugin_id(&row.id);
                let stable = stable(id);
                let option = div()
                    .id(stable.clone())
                    .accessibility_id(stable)
                    .role(Role::ListBoxOption)
                    .aria_label(row.name.clone())
                    .aria_description(format!(
                        "ID: {} · Version {} · {} · {}",
                        display_text(&row.id, 160),
                        display_text(&row.version, 80),
                        row.publisher,
                        row.status.label()
                    ))
                    .aria_selected(row.selected)
                    .w_full()
                    .min_h(px(44.0))
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .bg(rgb(if row.selected { c.selected } else { c.recessed }))
                    .border_2()
                    .border_color(rgb(if parts.keyboard_focus == Some(id) { c.focus } else { c.edge }))
                    .child(div().font_weight(FontWeight::MEDIUM).child(row.name.clone()))
                    .child(div().text_xs().text_color(rgb(c.muted)).text_ellipsis().child(format!(
                        "{} · {} · {}",
                        row.publisher,
                        display_text(&row.version, 80),
                        row.status.label()
                    )));
                list = list.child(bind(option, &parts, id, Rc::clone(&dispatch), cx)?);
            }
            if v.rows.is_empty() {
                list = list.child(div().text_sm().child("No installed plugins match."));
            }
            let mut pane = div()
                .min_w_0()
                .min_h_0()
                .flex()
                .flex_col()
                .gap_1()
                .child(paging(&parts, PageKind::Plugins, Rc::clone(&dispatch), cx)?)
                .child(list);
            pane =
                if v.geometry.stacked { pane.h(px(150.0)).flex_shrink_0() } else { pane.w(px(240.0)).flex_shrink_0() };
            body = body.child(pane);
        }
        let mut detail = div().min_h_0().min_w_0().flex_1().flex().flex_col().gap_1();
        if let Some(selected) = v.selected.as_ref() {
            detail = detail.child(div().font_weight(FontWeight::SEMIBOLD).child(selected.name.clone()));
            let tab_id = format!("plugin-details-{}", v.focus_owner().0.get());
            let mut tabs = div().id(tab_id).role(Role::TabList).aria_label("Plugin details").flex().gap_1();
            for (i, tab) in Detail::ALL.into_iter().enumerate() {
                tabs = tabs.child(navigation(
                    &parts,
                    v.id(30 + i as u64),
                    tab.label(),
                    Some(tab == v.detail),
                    Rc::clone(&dispatch),
                    cx,
                )?);
            }
            detail = detail.child(tabs);
        }
        if (!v.category.plugins() || v.detail != Detail::About) && (v.selected.is_some() || !v.category.plugins()) {
            detail = detail.child(paging(&parts, PageKind::Detail, Rc::clone(&dispatch), cx)?);
        }
        let details_id = format!("plugin-detail-results-{}", v.focus_owner().0.get());
        let mut list = div()
            .id(details_id)
            .role(Role::Group)
            .aria_label("Plugin information")
            .min_h_0()
            .min_w_0()
            .flex_1()
            .flex()
            .flex_col()
            .gap_1()
            .overflow_y_scroll()
            .track_scroll(parts.detail_scroll);
        if v.category.plugins() && v.detail == Detail::About {
            if let Some(p) = v.selected.as_ref() {
                list = list.child(summary(p, c));
            }
        } else {
            for (index, row) in v.actions.iter().enumerate() {
                let mut label = display_text(&row.description.label, 120);
                if label.trim().is_empty() {
                    label = display_text(&row.description.key, 120);
                }
                let metadata = format!(
                    "{} · {} · {}",
                    row.route.label(),
                    row.description.place.label(),
                    display_text(&row.description.key, 160)
                );
                let enabled = row.ticket.is_ok();
                let id = v.action_id(row);
                // Inert duplicated descriptors use presentation slots only,
                // never native command focus identity or a callback.
                let stable = if enabled {
                    stable(id)
                } else {
                    format!("plugin-inert-action-{}-{}-{index}", v.focus_owner().0.get(), v.detail_page.index)
                };
                let mut action = div()
                    .id(stable.clone())
                    .accessibility_id(stable)
                    .role(if enabled { Role::Button } else { Role::ListItem })
                    .aria_label(if enabled { label.clone() } else { format!("{label} (unavailable)") })
                    .aria_description(metadata.clone())
                    .min_h(px(44.0))
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .bg(rgb(c.recessed))
                    .border_2()
                    .border_color(rgb(if parts.keyboard_focus == Some(id) { c.focus } else { c.edge }))
                    .child(div().font_weight(FontWeight::MEDIUM).child(label))
                    .child(div().text_xs().text_color(rgb(c.muted)).child(metadata));
                if let Err(reason) = row.ticket.as_ref() {
                    action = action.child(div().text_xs().text_color(rgb(c.warning)).child(reason.label()));
                } else {
                    action = action.child(
                        div()
                            .text_xs()
                            .text_color(rgb(c.muted))
                            .child("Request registered callback; core revalidates on dispatch."),
                    );
                    action = bind(action, &parts, id, Rc::clone(&dispatch), cx)?;
                }
                list = list.child(action);
            }
            for (index, command) in v.commands.iter().enumerate() {
                let mut label = display_text(&command.description.label, 120);
                if label.trim().is_empty() {
                    label = display_text(&command.description.name, 120);
                }
                let args =
                    command.description.args.iter().take(8).map(|a| display_text(a, 40)).collect::<Vec<_>>().join(", ");
                let text = format!(
                    "{} · {}{} · {}",
                    display_text(&command.description.group, 100),
                    display_text(&command.description.name, 160),
                    if args.is_empty() { String::new() } else { format!(" ({args})") },
                    command.note()
                );
                let id = format!("plugin-inert-command-{}-{}-{index}", v.focus_owner().0.get(), v.detail_page.index);
                list = list.child(
                    div()
                        .id(id.clone())
                        .accessibility_id(id)
                        .role(Role::ListItem)
                        .aria_label(label.clone())
                        .aria_description(text.clone())
                        .min_h(px(44.0))
                        .flex_shrink_0()
                        .flex()
                        .flex_col()
                        .p_2()
                        .bg(rgb(c.recessed))
                        .child(div().font_weight(FontWeight::MEDIUM).child(label))
                        .child(div().text_xs().text_color(rgb(c.muted)).child(text)),
                );
            }
            if v.actions.is_empty() && v.commands.is_empty() {
                list = list.child(div().p_2().text_sm().child("No current entries reported."));
            }
        }
        detail = detail.child(list);
        body = body.child(detail);
        Ok(root.child(body))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::num::NonZeroU64;
    struct Qualified {
        status: Qualification,
        trusted: bool,
    }
    impl Host<u64> for Qualified {
        fn restricted_action_qualified(&self, _: u64, _: &ActionIdentity) -> bool {
            self.trusted
        }
        fn qualification(&self, owner: u64, _: &ActionIdentity) -> Qualification {
            if owner == 7 { self.status } else { Qualification::Refused }
        }
    }
    fn host() -> Qualified {
        Qualified { status: Qualification::Ready, trusted: true }
    }
    fn nn(n: u64) -> Result<NonZeroU64, Error> {
        NonZeroU64::new(n).ok_or(Error::Stale)
    }
    fn ctx() -> Context<u64> {
        Context { owner: 7, generation: 3, document_open: true, editor_open: false, ready: true }
    }
    fn projection() -> Result<Projection<u64>, Error> {
        Ok(Projection {
            context: ctx(),
            focus_owner: OwnerEpoch(nn(9)?),
            scope: Scope::Workspace,
            geometry: Geometry::for_body(800, 700),
            editor: SearchEditor::Ready,
        })
    }
    fn action(id: &str, key: &str, label: &str, place: Place) -> ActionDescription {
        ActionDescription { key: format!("{id}.{key}"), label: label.into(), place }
    }
    fn plugin(id: &str, name: &str) -> Installed {
        Installed {
            id: id.into(),
            name: name.into(),
            description: "Art plugin".into(),
            version: "1.0.0".into(),
            publisher: "Example".into(),
            source: Source::File,
            parts: vec![Part::Hooks],
            api: 1,
            experimental: false,
            on: true,
            held_back: false,
            problem: None,
            permissions: vec![],
            network: Network::NotReported,
            settings: 2,
            brush_controls: 0,
            features: 1,
            artwork_kinds: 0,
            layer_kinds: 0,
            actions: vec![],
        }
    }
    fn command(name: &str, label: &str, group: &str) -> CommandDescription {
        CommandDescription { name: name.into(), label: label.into(), group: group.into(), args: vec![] }
    }
    fn input() -> Readout {
        let mut a = plugin("art.alpha", "Alpha");
        let mut b = plugin("art.beta", "Beta");
        b.parts = vec![Part::Filter, Part::Brushes];
        b.on = false;
        let card = action(&a.id, "stroke", "Make stroke", Place::Card);
        let layer = action(&a.id, "layer", "Layer command", Place::Layer);
        let old = action(&a.id, "old", "Cached action", Place::Card);
        let manifest = action(&a.id, "manifest", "Manifest card", Place::Card);
        a.actions = vec![card.clone(), layer.clone(), old, manifest.clone()];
        b.actions = vec![action(&b.id, "off", "Off action", Place::Card)];
        Readout {
            before: 3,
            after: 3,
            restricted: false,
            safe_mode_pending: false,
            plugins: vec![b, a],
            live: vec![
                LiveAction {
                    description: card,
                    evidence: Evidence::Registered(Registration { menu: 11, command: 12 }),
                },
                LiveAction {
                    description: layer,
                    evidence: Evidence::Registered(Registration { menu: 14, command: 15 }),
                },
                LiveAction { description: manifest, evidence: Evidence::Manifest },
            ],
            commands: vec![
                command("art.alpha:stroke", "Make stroke", "Illustration"),
                command("view.fit", "Fit", "View"),
                command("unmatched:tool", "Other", "Plugins"),
                command("art.alpha:duplicate", "Duplicate", "Illustration"),
                command("art.alpha:duplicate", "Duplicate newer", "Illustration"),
            ],
        }
    }
    fn actions_state() -> State {
        State { detail: Detail::Actions, ..State::default() }
    }
    fn ticket(view: &View<u64>) -> Result<Ticket<u64>, Error> {
        view.actions
            .iter()
            .find(|a| a.description.key == "art.alpha.stroke")
            .ok_or(Error::Missing)?
            .ticket
            .clone()
            .map_err(Error::Disabled)
    }
    fn disabled(view: &View<u64>, key: &str) -> Result<Disabled, Error> {
        match &view.actions.iter().find(|a| a.description.key == key).ok_or(Error::Missing)?.ticket {
            Err(reason) => Ok(*reason),
            Ok(_) => Err(Error::NoAction),
        }
    }

    #[test]
    fn exact_inventory_ownership_live_vs_cached_and_no_command_execution_route() -> Result<(), Error> {
        let inventory = Inventory::from_readout(input())?;
        assert_eq!(
            inventory.plugins().iter().map(|p| p.info.id.as_str()).collect::<Vec<_>>(),
            ["art.alpha", "art.beta"]
        );
        let a = inventory.plugin("art.alpha").ok_or(Error::Missing)?;
        assert_eq!(a.commands.len(), 3);
        assert_eq!(a.commands.iter().filter(|r| r.duplicate).count(), 2);
        assert_eq!(inventory.app_commands().len(), 1);
        assert_eq!(inventory.app_commands().first().map(|r| r.owner), Some(CommandOwner::Application));
        assert_eq!(inventory.unmatched_commands().len(), 1);
        let mut gate = Gate::default();
        let mut state = actions_state();
        let v = gate.project(&inventory, &mut state, projection()?, &host())?;
        assert!(ticket(&v).is_ok());
        assert_eq!(disabled(&v, "art.alpha.old")?, Disabled::NoLiveReceipt);
        assert_eq!(disabled(&v, "art.alpha.layer")?, Disabled::ContextualPlace);
        assert_eq!(disabled(&v, "art.alpha.manifest")?, Disabled::ManifestUnqualified);
        state.navigate(Navigation::Detail(Detail::Commands));
        let commands = gate.project(&inventory, &mut state, projection()?, &host())?;
        assert_eq!(commands.commands.len(), 3);
        assert!(commands.actions.is_empty());
        assert!(commands.controls().iter().all(|c| c.label_key != "plugin-inspector.registered-action"));
        state.navigate(Navigation::Category(Category::AppCommands));
        let app = gate.project(&inventory, &mut state, projection()?, &host())?;
        assert!(app.selected.is_none() && app.rows.is_empty());
        assert_eq!(app.commands.len(), 1);
        assert!(app.controls().iter().all(|c| c.label_key != "plugin-inspector.registered-action"));
        Ok(())
    }

    #[test]
    fn zero_target_card_is_readable_but_cannot_issue_or_redeem_an_action_ticket() -> Result<(), Error> {
        let mut raw = input();
        let zero = action("art.alpha", "zero", "App or missing target", Place::Card);
        let registration = Registration { menu: 17, command: 0 };
        raw.plugins.iter_mut().find(|p| p.id == "art.alpha").ok_or(Error::Missing)?.actions.push(zero.clone());
        raw.live.push(LiveAction { description: zero.clone(), evidence: Evidence::Registered(registration) });
        let inventory = Inventory::from_readout(raw)?;
        let plugin = inventory.plugin("art.alpha").ok_or(Error::Missing)?;
        assert!(plugin.actions.iter().any(|a| a.description == zero && a.route == Route::Registered(registration)));

        let mut gate = Gate::default();
        let mut state = actions_state();
        let view = gate.project(&inventory, &mut state, projection()?, &host())?;
        let row = view.actions.iter().find(|a| a.description == zero).ok_or(Error::Missing)?;
        assert_eq!(row.route, Route::Registered(registration));
        assert_eq!(row.ticket, Err(Disabled::NoRegisteredTarget));
        let id = view.action_id(row);
        assert!(!view.controls().iter().any(|c| c.id == id));
        assert_eq!(view.activate(id, Origin::Pointer), Err(Error::Hidden));
        assert_eq!(view.request_focus(id, Origin::Pointer), Err(Error::Hidden));

        // A malformed internal ticket must also fail the same requalification.
        let rejected = Ticket {
            stamp: view.stamp,
            identity: ActionIdentity {
                plugin: plugin.info.id.clone(),
                version: plugin.info.version.clone(),
                description: zero,
                registration,
            },
        };
        assert!(matches!(
            gate.admit(rejected, &inventory, ctx(), &host()),
            Err(Error::Disabled(Disabled::NoRegisteredTarget))
        ));
        assert!(matches!(gate.admit(ticket(&view)?, &inventory, ctx(), &host()), Err(Error::Stale)));

        let fresh = gate.project(&inventory, &mut state, projection()?, &host())?;
        let valid = ticket(&fresh)?;
        let accepted = gate.admit(valid.clone(), &inventory, ctx(), &host())?;
        assert_eq!(accepted.identity().registration, Registration { menu: 11, command: 12 });
        assert!(matches!(gate.admit(valid, &inventory, ctx(), &host()), Err(Error::Stale)));
        Ok(())
    }

    #[test]
    fn filter_order_and_selection_survive_query_and_category_without_inventing_plugins() -> Result<(), Error> {
        let inventory = Inventory::from_readout(input())?;
        let mut gate = Gate::default();
        let mut state = State::default();
        let first = gate.project(&inventory, &mut state, projection()?, &host())?;
        assert_eq!(first.selected.as_ref().map(|p| p.id.as_str()), Some("art.alpha"));
        state.navigate(Navigation::Select("art.beta".into()));
        state.navigate(Navigation::Query("art plugin".into()));
        let all = gate.project(&inventory, &mut state, projection()?, &host())?;
        assert_eq!(all.selected.as_ref().map(|p| p.id.as_str()), Some("art.beta"));
        assert_eq!(all.rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["Alpha", "Beta"]);
        state.navigate(Navigation::Category(Category::Filters));
        let filters = gate.project(&inventory, &mut state, projection()?, &host())?;
        assert_eq!(filters.rows.len(), 1);
        assert_eq!(filters.selected.as_ref().map(|p| p.id.as_str()), Some("art.beta"));
        state.navigate(Navigation::Category(Category::RegisteredCommands));
        state.navigate(Navigation::Query("ILLUSTRATION stroke".into()));
        let filtered = gate.project(&inventory, &mut state, projection()?, &host())?;
        assert_eq!(filtered.selected.as_ref().map(|p| p.id.as_str()), Some("art.alpha"));
        assert_eq!(filtered.detail, Detail::Commands);
        state.navigate(Navigation::Query("not a real plugin".into()));
        let empty = gate.project(&inventory, &mut state, projection()?, &host())?;
        assert!(empty.rows.is_empty() && empty.selected.is_none() && empty.actions.is_empty());
        Ok(())
    }

    #[test]
    fn duplicate_plugin_and_registration_ambiguity_fail_closed_and_changed_sample_rejected() -> Result<(), Error> {
        let mut raw = input();
        raw.after = 4;
        assert_eq!(Inventory::from_readout(raw), Err(Error::ChangedDuringRead));
        let mut raw = input();
        let duplicate = raw.plugins.first().cloned().ok_or(Error::Missing)?;
        raw.plugins.push(duplicate);
        assert_eq!(Inventory::from_readout(raw), Err(Error::DuplicatePlugin));
        let mut raw = input();
        let repeated = raw.live.first().cloned().ok_or(Error::Missing)?;
        raw.live.push(repeated);
        let inventory = Inventory::from_readout(raw)?;
        let mut gate = Gate::default();
        let mut state = actions_state();
        let v = gate.project(&inventory, &mut state, projection()?, &host())?;
        assert_eq!(disabled(&v, "art.alpha.stroke")?, Disabled::AmbiguousAction);
        let mut raw = input();
        raw.live.push(LiveAction {
            description: action("orphan", "act", "Unknown", Place::Card),
            evidence: Evidence::Manifest,
        });
        assert_eq!(Inventory::from_readout(raw), Err(Error::OrphanLiveAction));
        Ok(())
    }

    #[test]
    fn off_restricted_safe_mode_busy_editor_and_missing_document_are_precise() -> Result<(), Error> {
        let inventory = Inventory::from_readout(input())?;
        let mut gate = Gate::default();
        let mut state = actions_state();
        let mut p = projection()?;
        p.context.document_open = false;
        let no_doc = gate.project(&inventory, &mut state, p, &host())?;
        assert_eq!(disabled(&no_doc, "art.alpha.stroke")?, Disabled::NoArtwork);
        let mut p = projection()?;
        p.context.editor_open = true;
        let editor = gate.project(&inventory, &mut state, p, &host())?;
        assert_eq!(disabled(&editor, "art.alpha.stroke")?, Disabled::EditorOpen);
        let mut p = projection()?;
        p.context.ready = false;
        let busy = gate.project(&inventory, &mut state, p, &host())?;
        assert_eq!(disabled(&busy, "art.alpha.stroke")?, Disabled::InputOwned);
        let busy = gate.project(
            &inventory,
            &mut state,
            projection()?,
            &Qualified { status: Qualification::Busy, trusted: true },
        )?;
        assert_eq!(disabled(&busy, "art.alpha.stroke")?, Disabled::HostBusy);
        let unknown = gate.project(
            &inventory,
            &mut state,
            projection()?,
            &Qualified { status: Qualification::Unqualified, trusted: false },
        )?;
        assert_eq!(disabled(&unknown, "art.alpha.stroke")?, Disabled::HostUnqualified);
        let mut raw = input();
        raw.restricted = true;
        let restricted = Inventory::from_readout(raw)?;
        let no_trust = gate.project(
            &restricted,
            &mut state,
            projection()?,
            &Qualified { status: Qualification::Ready, trusted: false },
        )?;
        assert_eq!(disabled(&no_trust, "art.alpha.stroke")?, Disabled::RestrictedUnqualified);
        let mut raw = input();
        let p = raw.plugins.iter_mut().find(|p| p.id == "art.alpha").ok_or(Error::Missing)?;
        p.held_back = true;
        let held = Inventory::from_readout(raw)?;
        let disabled_view = gate.project(&held, &mut state, projection()?, &host())?;
        assert_eq!(disabled(&disabled_view, "art.alpha.stroke")?, Disabled::Restricted);
        let mut raw = input();
        raw.safe_mode_pending = true;
        let pending = Inventory::from_readout(raw)?;
        let safe = gate.project(&pending, &mut state, projection()?, &host())?;
        assert_eq!(disabled(&safe, "art.alpha.stroke")?, Disabled::SafeModePending);
        Ok(())
    }

    #[test]
    fn current_registration_owner_and_generation_revalidated_one_shot() -> Result<(), Error> {
        let inventory = Inventory::from_readout(input())?;
        let mut gate = Gate::default();
        let mut state = actions_state();
        let first = gate.project(&inventory, &mut state, projection()?, &host())?;
        let old = ticket(&first)?;
        let fresh = gate.project(&inventory, &mut state, projection()?, &host())?;
        assert!(matches!(gate.admit(old, &inventory, ctx(), &host()), Err(Error::Stale)));
        gate.admit(ticket(&fresh)?, &inventory, ctx(), &host())?;

        let mut updated = input();
        updated.before += 1;
        updated.after = updated.before;
        let updated = Inventory::from_readout(updated)?;
        for (current, context) in [
            (&inventory, Context { owner: 8, ..ctx() }),
            (&inventory, Context { generation: updated.generation(), ..ctx() }),
            (&updated, ctx()),
        ] {
            let view = gate.project(&inventory, &mut state, projection()?, &host())?;
            let t = ticket(&view)?;
            assert!(matches!(gate.admit(t.clone(), current, context, &host()), Err(Error::Stale)));
            assert!(matches!(gate.admit(t, &inventory, ctx(), &host()), Err(Error::Stale)));
        }

        let t = ticket(&gate.project(&inventory, &mut state, projection()?, &host())?)?;
        let mut raw = input();
        let row = raw.live.iter_mut().find(|r| r.description.key == "art.alpha.stroke").ok_or(Error::Missing)?;
        row.evidence = Evidence::Registered(Registration { menu: 99, command: 99 });
        let replaced = Inventory::from_readout(raw)?;
        assert!(matches!(gate.admit(t.clone(), &replaced, ctx(), &host()), Err(Error::Stale)));
        assert!(matches!(gate.admit(t, &inventory, ctx(), &host()), Err(Error::Stale)));
        let new = gate.project(&replaced, &mut state, projection()?, &host())?;
        let new_ticket = ticket(&new)?;
        let old_row = fresh.actions.iter().find(|r| r.description.key == "art.alpha.stroke").ok_or(Error::Missing)?;
        let new_row = new.actions.iter().find(|r| r.description.key == "art.alpha.stroke").ok_or(Error::Missing)?;
        assert_ne!(fresh.action_id(old_row), new.action_id(new_row), "new registration is a new focus identity");
        let admitted = gate.admit(new_ticket.clone(), &replaced, ctx(), &host())?;
        assert_eq!(admitted.identity().registration.menu, 99);
        assert!(matches!(gate.admit(new_ticket, &replaced, ctx(), &host()), Err(Error::Stale)));
        Ok(())
    }

    #[test]
    fn bounded_pagination_no_loss_and_stamped_focus_requests() -> Result<(), Error> {
        let mut raw = input();
        for i in 0..80 {
            raw.plugins.push(plugin(&format!("art.extra{i:03}"), &format!("Extra {i:03}")));
        }
        let inventory = Inventory::from_readout(raw)?;
        let mut gate = Gate::default();
        let mut state = State::default();
        let mut seen = BTreeSet::new();
        let mut old_request = None;
        loop {
            let v = gate.project(&inventory, &mut state, projection()?, &host())?;
            assert!(v.rows.len() <= PAGE);
            for row in &v.rows {
                assert!(seen.insert(row.id.clone()));
            }
            if let Some(old) = old_request.as_ref() {
                assert_eq!(v.validate(old), Err(Error::Stale));
            }
            if !v.plugin_page.has_next() {
                break;
            }
            let next = v.activate(v.id(41), Origin::Keyboard)?;
            assert_eq!(v.validate(&next), Ok(()));
            let Event::Navigate(n) = next.event() else { return Err(Error::NoAction) };
            state.navigate(n.clone());
            old_request = Some(next);
        }
        assert_eq!(seen.len(), 82);
        let mut unavailable = projection()?;
        unavailable.editor = SearchEditor::Unavailable("Native editor unavailable");
        let v = gate.project(&inventory, &mut state, unavailable, &host())?;
        assert_eq!(v.edit_query("filter"), Err(Error::Hidden));
        let mut tiny = projection()?;
        tiny.geometry = Geometry::for_body(100, 100);
        let v = gate.project(&inventory, &mut state, tiny, &host())?;
        assert!(v.controls().is_empty());
        Ok(())
    }

    #[test]
    fn actual_focus_owner_keyboard_receipt_and_no_unqualified_action_echo() -> Result<(), Error> {
        use crate::focus_accessibility::{Decision, FocusModel, Key, KeyDown, Modifiers};
        let inventory = Inventory::from_readout(input())?;
        let mut gate = Gate::default();
        let mut state = actions_state();
        let mut p = projection()?;
        p.scope = Scope::Modal(p.focus_owner);
        let v = gate.project(&inventory, &mut state, p, &host())?;
        let row = v.actions.iter().find(|r| r.description.key == "art.alpha.stroke").ok_or(Error::Missing)?;
        let id = v.action_id(row);
        let mut focus = FocusModel::default();
        focus.open_modal(v.focus_owner(), Some(v.search_id()));
        focus.replace_controls(1, v.controls()).map_err(|_| Error::Stale)?;
        assert_eq!(focus.request_focus(focus.stamp(), id, Origin::Keyboard), Decision::Focus(Some(id)));
        let event =
            KeyDown { key: Key::Enter, modifiers: Modifiers::default(), held: false, composing: false, shortcut: None };
        assert_eq!(focus.key_down(event, true), Decision::Handled);
        assert_eq!(focus.key_down(KeyDown { held: true, ..event }, true), Decision::Handled);
        assert_eq!(focus.key_up(Key::Enter, Modifiers::default()), Decision::Activate(id));
        assert_eq!(focus.key_up(Key::Enter, Modifiers::default()), Decision::Handled);
        assert_eq!(focus.activate(focus.stamp(), id, Origin::Keyboard), Decision::Handled);
        let req = v.activate(id, Origin::Keyboard)?;
        v.validate(&req)?;
        let Event::Action(t) = req.event() else { return Err(Error::NoAction) };
        let admitted = gate.admit(t.clone(), &inventory, ctx(), &host())?;
        assert_eq!(admitted.identity().plugin, "art.alpha");
        assert!(matches!(gate.admit(t.clone(), &inventory, ctx(), &host()), Err(Error::Stale)));
        Ok(())
    }
}
