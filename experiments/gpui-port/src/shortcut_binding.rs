//! Qualified hardware-shortcut admission for the experimental native shell.
//! This module models key ownership/intent only. It neither binds GPUI events
//! nor installs an action host, and never synthesizes a core touch command.

use crate::command_palette_model::{self as palette, CommandId, Disabled, Host, Receipt, Target};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Apple,
    Other,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub control: bool,
    pub platform: bool,
    pub shift: bool,
    pub alt: bool,
    pub function: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    B,
    C,
    E,
    K,
    L,
    N,
    O,
    P,
    R,
    S,
    U,
    V,
    X,
    Y,
    Z,
    Zero,
    Enter,
    Space,
    Escape,
    Up,
    Down,
    Other,
}

impl Key {
    /// GPUI Keystroke.key names, not key_char (which may be composed text).
    pub fn from_key(key: &str, shift: bool) -> Self {
        match key.to_ascii_lowercase().as_str() {
            "b" => Self::B,
            "c" => Self::C,
            "e" => Self::E,
            "k" => Self::K,
            "l" => Self::L,
            "n" => Self::N,
            "o" => Self::O,
            "p" => Self::P,
            "r" => Self::R,
            "s" => Self::S,
            "u" => Self::U,
            "v" => Self::V,
            "x" => Self::X,
            "y" => Self::Y,
            "z" => Self::Z,
            "0" => Self::Zero,
            ")" if shift => Self::Zero,
            "enter" => Self::Enter,
            "space" => Self::Space,
            "escape" => Self::Escape,
            "up" => Self::Up,
            "down" => Self::Down,
            _ => Self::Other,
        }
    }

    /// A release may be reported after Shift was let go. The two zero
    /// spellings clear the same held key but only a shifted down can bind ).
    pub fn from_release_key(key: &str) -> Self {
        if key == ")" { Self::Zero } else { Self::from_key(key, false) }
    }

    fn activation(self) -> bool {
        matches!(self, Self::Enter | Self::Space)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gesture {
    pub key: Key,
    pub command: bool,
    pub shift: bool,
    pub alt: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    CharacterInput,
    ForeignModifier,
    Uncatalogued,
    AltRequiresHost,
    ReservedNativeDrag,
    ReservedNativeInput,
    CatalogMissing,
    NotReady,
    WrongScope,
    KeymapUnqualified,
    PluginOwned,
    RemapConflict,
    TargetDisabled(Disabled),
    RouteUnavailable,
    RepeatSuppressed,
    UnownedRepeat,
    DuplicateDown,
    StalePress,
}

impl Reason {
    pub fn label(self) -> &'static str {
        match self {
            Self::CharacterInput => "Character input owns this press",
            Self::ForeignModifier => "Modifier is not the platform command key",
            Self::Uncatalogued => "Shortcut not in the qualified catalog",
            Self::AltRequiresHost => "Alt chord requires qualified plugin/character routing",
            Self::ReservedNativeDrag => "Reserved native tap/drag key",
            Self::ReservedNativeInput => "Reserved native window input key",
            Self::CatalogMissing => "Catalog identity absent",
            Self::NotReady => "Input owner is not ready",
            Self::WrongScope => "Another input scope owns the press",
            Self::KeymapUnqualified => "Plugin keymap has not been qualified",
            Self::PluginOwned => "Plugin owns or consumed this press",
            Self::RemapConflict => "Held press changed its binding",
            Self::TargetDisabled(reason) => reason.label(),
            Self::RouteUnavailable => "Exact hardware route unavailable",
            Self::RepeatSuppressed => "Shortcut takes one press",
            Self::UnownedRepeat => "Initial press was not admitted",
            Self::DuplicateDown => "Duplicate initial down",
            Self::StalePress => "Focus or session changed during a press",
        }
    }
}

/// Mac Command is GPUI platform, elsewhere Ctrl is control. A foreign
/// modifier/function chord must not collapse into an unmodified tool key.
pub fn normalize(
    platform: Platform,
    key: Key,
    mods: Modifiers,
    prefer_character_input: bool,
) -> Result<Gesture, Reason> {
    if prefer_character_input {
        return Err(Reason::CharacterInput);
    }
    let (command, foreign) = match platform {
        Platform::Apple => (mods.platform, mods.control),
        Platform::Other => (mods.control, mods.platform),
    };
    if foreign || mods.function {
        return Err(Reason::ForeignModifier);
    }
    Ok(Gesture { key, command, shift: mods.shift, alt: mods.alt })
}

/// Hardware Ctrl+0 is the desktop's direct view-fit route, *not* the palette
/// FitView shortcut's plugin AppCommand dispatch. Route identity matters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    CoreKey,
    DesktopFile,
    DirectFit,
    DirectReset,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Binding {
    id: CommandId,
    target: Target,
    route: Route,
    repeat: bool,
}

impl Binding {
    pub fn id(self) -> CommandId {
        self.id
    }
    pub fn target(self) -> Target {
        self.target
    }
    pub fn route(self) -> Route {
        self.route
    }
    pub fn repeats(self) -> bool {
        self.repeat
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Intent {
    Command(Binding),
    OpenPalette,
}

fn bind(id: &str, route: Route, repeat: bool) -> Result<Intent, Reason> {
    let row = palette::CATALOG.iter().find(|c| c.id.as_str() == id).ok_or(Reason::CatalogMissing)?;
    Ok(Intent::Command(Binding { id: row.id, target: row.target, route, repeat }))
}

/// Shipping default subset only, after the qualified host applies plugin
/// precedence. The unsupported result never falls through to another action.
pub fn resolve_default(platform: Platform, g: Gesture) -> Result<Intent, Reason> {
    use Key as K;
    use Route as R;
    if g.key == Key::Escape {
        return Err(Reason::ReservedNativeInput);
    }
    if g.alt {
        return Err(Reason::AltRequiresHost);
    }
    if g.command {
        return match g.key {
            K::P if g.shift => Ok(Intent::OpenPalette),
            K::S if g.shift => bind("file.save-as", R::DesktopFile, false),
            K::S => bind("file.save", R::DesktopFile, false),
            K::N => bind("file.new", R::DesktopFile, false),
            K::O => bind("file.open", R::DesktopFile, false),
            K::Zero if g.shift => bind("view.reset-rotation", R::DirectReset, false),
            K::Zero => bind("view.fit", R::DirectFit, false),
            K::Z if g.shift => bind("history.redo", R::CoreKey, true),
            K::Z => bind("history.undo", R::CoreKey, true),
            K::Y if !g.shift && platform == Platform::Other => bind("history.redo", R::CoreKey, true),
            K::B => bind("adjust.balance", R::CoreKey, false),
            K::U => bind("adjust.hsb", R::CoreKey, false),
            K::K => bind("panel.actions", R::CoreKey, false),
            K::Space => Err(Reason::ReservedNativeDrag),
            _ => Err(Reason::Uncatalogued),
        };
    }
    match g.key {
        K::B => bind("tool.paint", R::CoreKey, false),
        K::E => bind("tool.erase", R::CoreKey, false),
        K::C => bind("panel.color", R::CoreKey, false),
        K::L => bind("panel.layers", R::CoreKey, false),
        K::S => bind("tool.selection", R::CoreKey, false),
        K::V => bind("tool.transform", R::CoreKey, false),
        K::U => bind("adjust.hsb", R::CoreKey, false),
        K::X => bind("color.swap", R::CoreKey, false),
        K::K => bind("panel.actions", R::CoreKey, false),
        K::R | K::Space => Err(Reason::ReservedNativeDrag),
        _ => Err(Reason::Uncatalogued),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Canvas,
    CropOrGuide,
    Lighting,
    Typing,
    Modal,
    PluginCapture,
    PaletteSearch,
    PaletteButton,
    Outside,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Focus<Owner> {
    pub owner: Owner,
    /// The focus owner's monotone generation; never reuse after transfer.
    pub generation: u64,
    pub scope: Scope,
    /// Real serialized input readiness, sampled by the native owner.
    pub ready: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyAdmission {
    /// Verified no plugin remap or capture for this press.
    Default,
    /// Verified exact transformed chord, including plugin-first arbitration.
    Mapped(Gesture),
    /// Already consumed by the qualified plugin route; never dispatch twice.
    Consumed,
    /// No qualified plugin/keymap route available.
    Unqualified,
}

/// Real shortcut execution is deliberately distinct from palette invocation.
/// The host owns plugin interception, editor/session checks and file/view
/// semantics. A palette support check is required as well as hardware route
/// support, conservatively refusing until both are qualified.
pub trait ShortcutHost<Owner>: Host<Owner> {
    fn admit_key(&mut self, focus: Focus<Owner>, gesture: Gesture, repeated: bool) -> KeyAdmission;
    fn supports_shortcut(&self, focus: Focus<Owner>, binding: Binding) -> bool;
    fn invoke_shortcut(&mut self, focus: Focus<Owner>, binding: Binding) -> Receipt;
    fn supports_palette_open(&self, focus: Focus<Owner>) -> bool;
    fn open_palette(&mut self, focus: Focus<Owner>) -> Receipt;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaletteKey {
    Enter,
    Up,
    Down,
    Escape,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    PassThrough,
    /// Only the separately qualified native input owner may handle this.
    DelegateNative(Reason),
    Consume(Reason),
    /// Modal search/navigation only; the actual palette owns invocation.
    Palette(PaletteKey),
    Invoked {
        intent: Intent,
        receipt: Receipt,
    },
}

impl Decision {
    pub fn consumed(self) -> bool {
        !matches!(self, Self::PassThrough | Self::DelegateNative(_))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HeldRoute {
    Passed,
    Native(Reason),
    Owned,
    Button,
    Navigation(PaletteKey),
    Repeat { gesture: Gesture, binding: Binding },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Held<Owner> {
    key: Key,
    focus: Focus<Owner>,
    route: HeldRoute,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ButtonRelease<Owner> {
    key: Key,
    focus: Focus<Owner>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyDown {
    pub platform: Platform,
    pub key: Key,
    pub mods: Modifiers,
    pub repeated: bool,
    pub prefer_character_input: bool,
}

/// The same long-lived instance must receive capture down/up and the
/// keyboard-click callback. No timers or global or physical pen hooks.
pub struct ShortcutGate<Owner> {
    held: Vec<Held<Owner>>,
    button_release: Option<ButtonRelease<Owner>>,
}

impl<Owner: Copy + Eq> Default for ShortcutGate<Owner> {
    fn default() -> Self {
        Self { held: Vec::new(), button_release: None }
    }
}

fn scope_allows(scope: Scope, intent: Intent) -> bool {
    match scope {
        Scope::Canvas => true,
        Scope::CropOrGuide | Scope::Lighting => match intent {
            Intent::OpenPalette => false,
            Intent::Command(binding) => match binding.id.as_str() {
                "view.fit" | "view.reset-rotation" | "file.save" | "file.save-as" => true,
                "history.undo" | "history.redo" => scope == Scope::CropOrGuide,
                _ => false,
            },
        },
        _ => false,
    }
}

fn same_focus<Owner: Copy + Eq>(a: Focus<Owner>, b: Focus<Owner>) -> bool {
    a.owner == b.owner && a.generation == b.generation && a.scope == b.scope
}

impl<Owner: Copy + Eq> ShortcutGate<Owner> {
    fn invoke(focus: Focus<Owner>, intent: Intent, host: &mut impl ShortcutHost<Owner>) -> Decision {
        if !focus.ready {
            return Decision::Consume(Reason::NotReady);
        }
        if !scope_allows(focus.scope, intent) {
            return Decision::Consume(Reason::WrongScope);
        }
        let receipt = match intent {
            Intent::OpenPalette => {
                if !host.supports_palette_open(focus) {
                    return Decision::Consume(Reason::RouteUnavailable);
                }
                host.open_palette(focus)
            }
            Intent::Command(binding) => {
                let Some(row) = palette::command(binding.id) else {
                    return Decision::Consume(Reason::CatalogMissing);
                };
                if let Err(reason) = palette::availability(host, focus.owner, row) {
                    return Decision::Consume(Reason::TargetDisabled(reason));
                }
                if !host.supports_shortcut(focus, binding) {
                    return Decision::Consume(Reason::RouteUnavailable);
                }
                host.invoke_shortcut(focus, binding)
            }
        };
        Decision::Invoked { intent, receipt }
    }

    fn resolve(
        focus: Focus<Owner>,
        platform: Platform,
        g: Gesture,
        repeated: bool,
        host: &mut impl ShortcutHost<Owner>,
    ) -> Result<Intent, Reason> {
        if !focus.ready {
            return Err(Reason::NotReady);
        }
        // R tap/drag and Space tap/drag are fixed by native input ownership,
        // not keyboard shortcuts. PluginCapture scope is handled outside.
        if g.key == Key::Escape {
            return Err(Reason::ReservedNativeInput);
        }
        if (g.key == Key::R && !g.command && !g.alt) || g.key == Key::Space {
            return Err(Reason::ReservedNativeDrag);
        }
        let mapped = match host.admit_key(focus, g, repeated) {
            KeyAdmission::Default => g,
            KeyAdmission::Mapped(mapped) => mapped,
            KeyAdmission::Consumed => return Err(Reason::PluginOwned),
            KeyAdmission::Unqualified => return Err(Reason::KeymapUnqualified),
        };
        resolve_default(platform, mapped)
    }

    pub fn key_down(&mut self, focus: Focus<Owner>, input: KeyDown, host: &mut impl ShortcutHost<Owner>) -> Decision {
        let KeyDown { platform, key, mods, repeated, prefer_character_input } = input;
        self.button_release = None;
        // GPUI only synthesizes a click for a clean down/up pair; do not
        // retain a button activation across an intervening key event.
        for h in &mut self.held {
            if h.key != key && h.route == HeldRoute::Button {
                h.route = HeldRoute::Owned;
            }
        }
        if let Some(index) = self.held.iter().position(|h| h.key == key) {
            let Some(held) = self.held.get(index).copied() else {
                return Decision::Consume(Reason::StalePress);
            };
            if !same_focus(held.focus, focus) {
                return Decision::Consume(Reason::StalePress);
            }
            if !repeated {
                return match held.route {
                    HeldRoute::Passed => Decision::PassThrough,
                    HeldRoute::Native(reason) => Decision::DelegateNative(reason),
                    _ => Decision::Consume(Reason::DuplicateDown),
                };
            }
            return match held.route {
                HeldRoute::Passed => Decision::PassThrough,
                HeldRoute::Native(reason) => Decision::DelegateNative(reason),
                HeldRoute::Owned | HeldRoute::Button => Decision::Consume(Reason::RepeatSuppressed),
                HeldRoute::Navigation(nav) if mods == Modifiers::default() && !prefer_character_input => {
                    Decision::Palette(nav)
                }
                HeldRoute::Navigation(_) => Decision::Consume(Reason::RepeatSuppressed),
                HeldRoute::Repeat { gesture, binding } => {
                    let decision = match normalize(platform, key, mods, prefer_character_input) {
                        Ok(g) if g == gesture => match Self::resolve(focus, platform, g, true, host) {
                            Ok(Intent::Command(next)) if next == binding => {
                                Self::invoke(focus, Intent::Command(binding), host)
                            }
                            Ok(_) => Decision::Consume(Reason::RemapConflict),
                            Err(e) => Decision::Consume(e),
                        },
                        _ => Decision::Consume(Reason::RemapConflict),
                    };
                    if !matches!(decision, Decision::Invoked { receipt: Receipt::Applied, .. })
                        && let Some(h) = self.held.get_mut(index)
                    {
                        h.route = HeldRoute::Owned;
                    }
                    decision
                }
            };
        }
        // Never store unknown key names under a shared Other identity. They
        // remain outside this bounded subset and must not become commands.
        if key == Key::Other {
            return Decision::PassThrough;
        }
        if repeated {
            return if matches!(focus.scope, Scope::Typing | Scope::Modal | Scope::PluginCapture | Scope::Outside)
                || matches!(focus.scope, Scope::PaletteSearch | Scope::PaletteButton)
                    && !matches!(key, Key::Enter | Key::Escape | Key::Up | Key::Down | Key::Space)
            {
                Decision::PassThrough
            } else {
                Decision::Consume(Reason::UnownedRepeat)
            };
        }
        let plain = mods == Modifiers::default() && !prefer_character_input;
        let (route, decision) = match focus.scope {
            Scope::Typing | Scope::Modal | Scope::PluginCapture | Scope::Outside => {
                (HeldRoute::Passed, Decision::PassThrough)
            }
            Scope::PaletteSearch | Scope::PaletteButton => {
                if plain && key == Key::Escape {
                    (HeldRoute::Owned, Decision::Palette(PaletteKey::Escape))
                } else if plain && key.activation() && focus.scope == Scope::PaletteButton {
                    (HeldRoute::Button, Decision::PassThrough)
                } else if plain && focus.scope == Scope::PaletteSearch {
                    match key {
                        Key::Enter => (HeldRoute::Owned, Decision::Palette(PaletteKey::Enter)),
                        Key::Up => (HeldRoute::Navigation(PaletteKey::Up), Decision::Palette(PaletteKey::Up)),
                        Key::Down => (HeldRoute::Navigation(PaletteKey::Down), Decision::Palette(PaletteKey::Down)),
                        _ => (HeldRoute::Passed, Decision::PassThrough),
                    }
                } else {
                    (HeldRoute::Passed, Decision::PassThrough)
                }
            }
            Scope::Canvas | Scope::CropOrGuide | Scope::Lighting => {
                match normalize(platform, key, mods, prefer_character_input) {
                    Err(Reason::CharacterInput) => (HeldRoute::Passed, Decision::PassThrough),
                    Err(reason) => (HeldRoute::Owned, Decision::Consume(reason)),
                    Ok(g) => match Self::resolve(focus, platform, g, false, host) {
                        Ok(intent) => {
                            let result = Self::invoke(focus, intent, host);
                            let route = match (intent, result) {
                                (Intent::Command(binding), Decision::Invoked { receipt: Receipt::Applied, .. })
                                    if binding.repeat =>
                                {
                                    HeldRoute::Repeat { gesture: g, binding }
                                }
                                _ => HeldRoute::Owned,
                            };
                            (route, result)
                        }
                        Err(reason @ (Reason::ReservedNativeDrag | Reason::ReservedNativeInput)) => {
                            (HeldRoute::Native(reason), Decision::DelegateNative(reason))
                        }
                        Err(reason) => (HeldRoute::Owned, Decision::Consume(reason)),
                    },
                }
            }
        };
        self.held.push(Held { key, focus, route });
        decision
    }

    /// Run in capture phase; if consumed, stop the matching bubble keyup.
    /// Only an admitted native button down can arm a keyboard-click ticket.
    pub fn key_up(&mut self, focus: Focus<Owner>, key: Key, mods: Modifiers) -> Decision {
        self.button_release = None;
        for h in &mut self.held {
            if h.key != key && h.route == HeldRoute::Button {
                h.route = HeldRoute::Owned;
            }
        }
        let Some(index) = self.held.iter().position(|h| h.key == key) else {
            return Decision::PassThrough;
        };
        let held = self.held.remove(index);
        match held.route {
            HeldRoute::Passed => Decision::PassThrough,
            // The native owner must see release even after focus transfer to
            // cancel drags/held keys. It owns gesture generation validation.
            HeldRoute::Native(reason) => Decision::DelegateNative(reason),
            HeldRoute::Button if same_focus(held.focus, focus) && mods == Modifiers::default() => {
                self.button_release = Some(ButtonRelease { key, focus });
                Decision::PassThrough
            }
            _ if !same_focus(held.focus, focus) => Decision::Consume(Reason::StalePress),
            _ => Decision::Consume(Reason::RepeatSuppressed),
        }
    }

    /// Claim only from GPUI's actual ClickEvent::Keyboard on the matched
    /// focused element in this same release turn. Pointer clicks are separate.
    /// No raw activation and synthesized event can both claim a single press.
    pub fn claim_keyboard_click(&mut self, focus: Focus<Owner>, key: Key) -> bool {
        self.button_release
            .take()
            .is_some_and(|r| r.key == key && same_focus(r.focus, focus) && focus.scope == Scope::PaletteButton)
    }

    /// A modifier chord during a pending plain button press spoils the
    /// release; it cannot silently turn back into an activation.
    pub fn modifiers_changed(&mut self, mods: Modifiers) {
        self.button_release = None;
        if mods != Modifiers::default() {
            for h in &mut self.held {
                if h.route == HeldRoute::Button {
                    h.route = HeldRoute::Owned;
                }
            }
        }
    }

    /// Focus loss/window replacement invalidates all press and click custody.
    /// A subsequently delivered held/repeat event may not start a new action.
    pub fn revoke(&mut self) {
        self.held.clear();
        self.button_release = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use palette::{Context, KeyIntent};

    #[derive(Default)]
    struct Recorder {
        context: Context,
        qualified: bool,
        hw_supported: bool,
        mapping: Option<KeyAdmission>,
        receipt: Option<Receipt>,
        seen: Vec<Intent>,
        plugin_checks: usize,
        palette_invocations: usize,
    }

    impl Host<u64> for Recorder {
        fn context(&self, _: u64) -> Context {
            self.context
        }
        fn supports(&self, owner: u64, _: Target) -> bool {
            self.qualified && owner == 7
        }
        fn invoke(&mut self, _: u64, _: Target) -> Receipt {
            self.palette_invocations += 1;
            Receipt::Refused
        }
    }

    impl ShortcutHost<u64> for Recorder {
        fn admit_key(&mut self, _: Focus<u64>, _: Gesture, _: bool) -> KeyAdmission {
            self.plugin_checks += 1;
            self.mapping.unwrap_or(KeyAdmission::Unqualified)
        }
        fn supports_shortcut(&self, focus: Focus<u64>, _: Binding) -> bool {
            self.hw_supported && focus.owner == 7
        }
        fn invoke_shortcut(&mut self, _: Focus<u64>, binding: Binding) -> Receipt {
            self.seen.push(Intent::Command(binding));
            self.receipt.unwrap_or(Receipt::Applied)
        }
        fn supports_palette_open(&self, focus: Focus<u64>) -> bool {
            self.hw_supported && focus.owner == 7
        }
        fn open_palette(&mut self, _: Focus<u64>) -> Receipt {
            self.seen.push(Intent::OpenPalette);
            self.receipt.unwrap_or(Receipt::Applied)
        }
    }
    fn host() -> Recorder {
        Recorder {
            context: Context { can_undo: true, can_redo: true, ..Context::default() },
            qualified: true,
            hw_supported: true,
            mapping: Some(KeyAdmission::Default),
            ..Recorder::default()
        }
    }
    fn focus(scope: Scope) -> Focus<u64> {
        Focus { owner: 7, generation: 1, scope, ready: true }
    }
    fn ctrl(shift: bool) -> Modifiers {
        Modifiers { control: true, shift, ..Modifiers::default() }
    }
    fn press(key: Key, mods: Modifiers, repeated: bool) -> KeyDown {
        KeyDown { platform: Platform::Other, key, mods, repeated, prefer_character_input: false }
    }
    fn intent(platform: Platform, key: Key, command: bool, shift: bool) -> Result<Intent, Reason> {
        resolve_default(platform, Gesture { key, command, shift, alt: false })
    }
    fn binding(platform: Platform, key: Key, command: bool, shift: bool) -> Result<Binding, Reason> {
        match intent(platform, key, command, shift)? {
            Intent::Command(b) => Ok(b),
            Intent::OpenPalette => Err(Reason::CatalogMissing),
        }
    }

    #[test]
    fn thirteen_core_palette_targets_and_actual_desktop_routes() -> Result<(), Reason> {
        let table = [
            (Key::Z, true, false, "history.undo", KeyIntent::Undo),
            (Key::Z, true, true, "history.redo", KeyIntent::Redo),
            (Key::Zero, true, false, "view.fit", KeyIntent::FitView),
            (Key::B, false, false, "tool.paint", KeyIntent::Paint),
            (Key::E, false, false, "tool.erase", KeyIntent::Erase),
            (Key::C, false, false, "panel.color", KeyIntent::Colours),
            (Key::L, false, false, "panel.layers", KeyIntent::Layers),
            (Key::S, false, false, "tool.selection", KeyIntent::Selection),
            (Key::V, false, false, "tool.transform", KeyIntent::Transform),
            (Key::U, false, false, "adjust.hsb", KeyIntent::HueSaturationBrightness),
            (Key::B, true, false, "adjust.balance", KeyIntent::ColourBalance),
            (Key::X, false, false, "color.swap", KeyIntent::SwapColours),
            (Key::K, false, false, "panel.actions", KeyIntent::Actions),
        ];
        for (key, command, shift, id, expected) in table {
            let b = binding(Platform::Other, key, command, shift)?;
            assert_eq!(b.id().as_str(), id);
            assert_eq!(b.target(), Target::Key(expected));
            assert_eq!(palette::command(b.id()).map(|r| r.target), Some(b.target()));
            assert_eq!(b.route(), if key == Key::Zero { Route::DirectFit } else { Route::CoreKey });
            assert_eq!(b.repeats(), key == Key::Z);
        }
        assert_eq!(binding(Platform::Other, Key::K, true, false)?.id().as_str(), "panel.actions");
        assert_eq!(binding(Platform::Other, Key::U, true, false)?.id().as_str(), "adjust.hsb");
        let save = binding(Platform::Other, Key::S, true, false)?;
        let as_new = binding(Platform::Other, Key::S, true, true)?;
        assert_eq!(save.id().as_str(), "file.save");
        assert_eq!(as_new.id().as_str(), "file.save-as");
        assert_eq!(save.route(), Route::DesktopFile);
        assert_ne!(save, as_new);
        assert_eq!(binding(Platform::Other, Key::Zero, true, true)?.route(), Route::DirectReset);
        assert_eq!(binding(Platform::Other, Key::N, true, false)?.id().as_str(), "file.new");
        assert_eq!(binding(Platform::Other, Key::O, true, false)?.id().as_str(), "file.open");
        assert_eq!(intent(Platform::Other, Key::P, true, true), Ok(Intent::OpenPalette));
        assert_eq!(intent(Platform::Other, Key::R, false, false), Err(Reason::ReservedNativeDrag));
        Ok(())
    }

    #[test]
    fn alternate_platform_modifiers_and_character_input() -> Result<(), Reason> {
        let cmd = Modifiers { platform: true, shift: true, ..Modifiers::default() };
        let mac = normalize(Platform::Apple, Key::S, cmd, false)?;
        assert_eq!(resolve_default(Platform::Apple, mac)?, intent(Platform::Other, Key::S, true, true)?);
        assert_eq!(normalize(Platform::Other, Key::S, cmd, false), Err(Reason::ForeignModifier));
        assert_eq!(normalize(Platform::Apple, Key::B, ctrl(false), false), Err(Reason::ForeignModifier));
        assert_eq!(
            normalize(Platform::Other, Key::B, Modifiers { function: true, ..Modifiers::default() }, false),
            Err(Reason::ForeignModifier)
        );
        assert_eq!(
            normalize(Platform::Other, Key::B, Modifiers { control: true, alt: true, ..Modifiers::default() }, true),
            Err(Reason::CharacterInput)
        );
        assert_eq!(intent(Platform::Other, Key::Y, true, false), intent(Platform::Other, Key::Z, true, true));
        assert_eq!(intent(Platform::Apple, Key::Y, true, false), Err(Reason::Uncatalogued));
        assert_eq!(intent(Platform::Other, Key::Y, true, true), Err(Reason::Uncatalogued));
        assert_eq!(Key::from_key("S", false), Key::S);
        assert_eq!(Key::from_key(")", true), Key::Zero);
        assert_eq!(Key::from_key(")", false), Key::Other);
        assert_eq!(Key::from_release_key(")"), Key::Zero);
        assert_eq!(
            resolve_default(Platform::Other, Gesture { key: Key::B, command: true, shift: false, alt: true }),
            Err(Reason::AltRequiresHost)
        );
        Ok(())
    }

    #[test]
    fn file_chords_do_not_conflict_with_selection_redo_or_repeat() -> Result<(), Reason> {
        let mut g = ShortcutGate::default();
        let mut h = host();
        let f = focus(Scope::Canvas);
        let save_as = intent(Platform::Other, Key::S, true, true)?;
        assert_eq!(
            g.key_down(f, press(Key::S, ctrl(true), false), &mut h),
            Decision::Invoked { intent: save_as, receipt: Receipt::Applied }
        );
        assert_eq!(g.key_down(f, press(Key::S, ctrl(true), false), &mut h), Decision::Consume(Reason::DuplicateDown));
        assert_eq!(g.key_down(f, press(Key::S, ctrl(true), true), &mut h), Decision::Consume(Reason::RepeatSuppressed));
        assert!(g.key_up(f, Key::S, Modifiers::default()).consumed());
        let redo = intent(Platform::Other, Key::Z, true, true)?;
        for repeated in [false, true, true] {
            assert_eq!(
                g.key_down(f, press(Key::Z, ctrl(true), repeated), &mut h),
                Decision::Invoked { intent: redo, receipt: Receipt::Applied }
            );
        }
        assert!(g.key_up(f, Key::Z, ctrl(true)).consumed());
        let select = intent(Platform::Other, Key::S, false, false)?;
        assert_eq!(
            g.key_down(f, press(Key::S, Modifiers::default(), false), &mut h),
            Decision::Invoked { intent: select, receipt: Receipt::Applied }
        );
        assert_eq!(h.seen, [save_as, redo, redo, redo, select]);
        assert_eq!(h.palette_invocations, 0);
        Ok(())
    }

    #[test]
    fn typing_modal_and_editor_ownership_avoid_hardware_fallthrough() {
        let mut g = ShortcutGate::default();
        let mut h = host();
        for scope in [Scope::Typing, Scope::Modal, Scope::PluginCapture, Scope::Outside, Scope::PaletteSearch] {
            let f = focus(scope);
            assert_eq!(g.key_down(f, press(Key::S, ctrl(true), false), &mut h), Decision::PassThrough);
            assert_eq!(g.key_down(f, press(Key::S, ctrl(true), true), &mut h), Decision::PassThrough);
            assert_eq!(g.key_up(f, Key::S, ctrl(true)), Decision::PassThrough);
        }
        assert_eq!(h.plugin_checks, 0);
        assert!(h.seen.is_empty());
        let f = focus(Scope::Lighting);
        assert_eq!(g.key_down(f, press(Key::Z, ctrl(false), false), &mut h), Decision::Consume(Reason::WrongScope));
        g.key_up(f, Key::Z, ctrl(false));
        let f = focus(Scope::CropOrGuide);
        assert_eq!(g.key_down(f, press(Key::N, ctrl(false), false), &mut h), Decision::Consume(Reason::WrongScope));
        g.key_up(f, Key::N, ctrl(false));
        assert!(matches!(g.key_down(f, press(Key::Z, ctrl(false), false), &mut h), Decision::Invoked { .. }));
    }

    #[test]
    fn host_disabled_and_keymap_unknown_never_invoke() {
        let mut g = ShortcutGate::default();
        let mut h = host();
        let f = focus(Scope::Canvas);
        h.context.can_undo = false;
        assert_eq!(
            g.key_down(f, press(Key::Z, ctrl(false), false), &mut h),
            Decision::Consume(Reason::TargetDisabled(Disabled::NoUndo))
        );
        h.context.can_undo = true;
        assert_eq!(
            g.key_down(f, press(Key::Z, ctrl(false), true), &mut h),
            Decision::Consume(Reason::RepeatSuppressed)
        );
        g.key_up(f, Key::Z, ctrl(false));
        h.qualified = false;
        assert_eq!(
            g.key_down(f, press(Key::S, ctrl(false), false), &mut h),
            Decision::Consume(Reason::TargetDisabled(Disabled::HostUnavailable))
        );
        g.key_up(f, Key::S, ctrl(false));
        h.qualified = true;
        h.hw_supported = false;
        assert_eq!(
            g.key_down(f, press(Key::Zero, ctrl(false), false), &mut h),
            Decision::Consume(Reason::RouteUnavailable)
        );
        g.key_up(f, Key::Zero, ctrl(false));
        h.hw_supported = true;
        h.mapping = Some(KeyAdmission::Unqualified);
        assert_eq!(
            g.key_down(f, press(Key::S, ctrl(false), false), &mut h),
            Decision::Consume(Reason::KeymapUnqualified)
        );
        g.key_up(f, Key::S, ctrl(false));
        h.mapping = Some(KeyAdmission::Consumed);
        assert_eq!(g.key_down(f, press(Key::S, ctrl(false), false), &mut h), Decision::Consume(Reason::PluginOwned));
        assert!(h.seen.is_empty());
    }

    #[test]
    fn plugin_remap_and_changed_binding_cannot_retarget_held_repeat() -> Result<(), Reason> {
        let mut g = ShortcutGate::default();
        let mut h = host();
        let f = focus(Scope::Canvas);
        let mapped = Gesture { key: Key::Z, command: true, shift: false, alt: false };
        h.mapping = Some(KeyAdmission::Mapped(mapped));
        let undo = intent(Platform::Other, Key::Z, true, false)?;
        assert_eq!(
            g.key_down(f, press(Key::B, Modifiers::default(), false), &mut h),
            Decision::Invoked { intent: undo, receipt: Receipt::Applied }
        );
        h.mapping = Some(KeyAdmission::Mapped(Gesture { shift: true, ..mapped }));
        assert_eq!(
            g.key_down(f, press(Key::B, Modifiers::default(), true), &mut h),
            Decision::Consume(Reason::RemapConflict)
        );
        h.mapping = Some(KeyAdmission::Mapped(mapped));
        assert_eq!(
            g.key_down(f, press(Key::B, Modifiers::default(), true), &mut h),
            Decision::Consume(Reason::RepeatSuppressed)
        );
        assert_eq!(h.seen, [undo]);
        Ok(())
    }

    #[test]
    fn uncertain_or_refused_repeat_never_replays_and_revoke_blocks_orphan() {
        let mut g = ShortcutGate::default();
        let mut h = host();
        let f = focus(Scope::Canvas);
        for receipt in [Receipt::Refused, Receipt::Uncertain] {
            h.receipt = Some(receipt);
            assert!(
                matches!(g.key_down(f,press(Key::Z,ctrl(false),false),&mut h),Decision::Invoked {receipt:r,..} if r==receipt)
            );
            assert_eq!(
                g.key_down(f, press(Key::Z, ctrl(false), true), &mut h),
                Decision::Consume(Reason::RepeatSuppressed)
            );
            g.key_up(f, Key::Z, ctrl(false));
        }
        assert_eq!(h.seen.len(), 2);
        g.revoke();
        assert_eq!(g.key_down(f, press(Key::Z, ctrl(false), true), &mut h), Decision::Consume(Reason::UnownedRepeat));
        assert_eq!(g.key_down(focus(Scope::Typing), press(Key::Z, ctrl(false), true), &mut h), Decision::PassThrough);
        assert_eq!(h.seen.len(), 2);
    }

    #[test]
    fn raw_palette_enter_and_keyup_click_have_mutually_exclusive_custody() {
        let mut g = ShortcutGate::default();
        let mut h = host();
        let search = focus(Scope::PaletteSearch);
        let button = Focus { generation: 2, scope: Scope::PaletteButton, ..search };
        let plain = Modifiers::default();
        assert_eq!(g.key_down(search, press(Key::Enter, plain, false), &mut h), Decision::Palette(PaletteKey::Enter));
        assert_eq!(
            g.key_down(search, press(Key::Enter, plain, true), &mut h),
            Decision::Consume(Reason::RepeatSuppressed)
        );
        assert!(g.key_up(button, Key::Enter, plain).consumed());
        assert!(!g.claim_keyboard_click(button, Key::Enter));
        for key in [Key::Enter, Key::Space] {
            assert_eq!(g.key_down(button, press(key, plain, false), &mut h), Decision::PassThrough);
            assert_eq!(
                g.key_down(button, press(key, plain, true), &mut h),
                Decision::Consume(Reason::RepeatSuppressed)
            );
            assert_eq!(g.key_up(button, key, plain), Decision::PassThrough);
            assert!(g.claim_keyboard_click(button, key));
            assert!(!g.claim_keyboard_click(button, key));
        }
        assert!(h.seen.is_empty());
        assert_eq!(h.plugin_checks, 0);
    }

    #[test]
    fn button_click_invalidated_by_focus_aba_other_key_and_revocation() {
        let mut g = ShortcutGate::default();
        let mut h = host();
        let plain = Modifiers::default();
        let f = focus(Scope::PaletteButton);
        assert_eq!(g.key_down(f, press(Key::Enter, plain, false), &mut h), Decision::PassThrough);
        let newer = Focus { generation: 3, ..f };
        assert!(g.key_up(newer, Key::Enter, plain).consumed());
        assert!(!g.claim_keyboard_click(newer, Key::Enter));
        assert_eq!(g.key_down(newer, press(Key::Enter, plain, false), &mut h), Decision::PassThrough);
        g.key_down(newer, press(Key::Other, plain, false), &mut h);
        assert!(g.key_up(newer, Key::Enter, plain).consumed());
        assert!(!g.claim_keyboard_click(newer, Key::Enter));
        g.key_down(newer, press(Key::Space, plain, false), &mut h);
        g.key_up(newer, Key::Space, plain);
        g.revoke();
        assert!(!g.claim_keyboard_click(newer, Key::Space));
        assert_eq!(g.key_down(newer, press(Key::Space, plain, true), &mut h), Decision::Consume(Reason::UnownedRepeat));
    }

    #[test]
    fn modifiers_and_reserved_native_keys_remain_explicit() {
        let mut g = ShortcutGate::default();
        let mut h = host();
        let plain = Modifiers::default();
        let button = focus(Scope::PaletteButton);
        g.key_down(button, press(Key::Enter, plain, false), &mut h);
        g.modifiers_changed(ctrl(false));
        g.modifiers_changed(plain);
        assert!(g.key_up(button, Key::Enter, plain).consumed());
        assert!(!g.claim_keyboard_click(button, Key::Enter));
        let canvas = Focus { generation: 2, scope: Scope::Canvas, ..button };
        for key in [Key::R, Key::Space] {
            assert_eq!(
                g.key_down(canvas, press(key, plain, false), &mut h),
                Decision::DelegateNative(Reason::ReservedNativeDrag)
            );
            assert_eq!(g.key_up(canvas, key, plain), Decision::DelegateNative(Reason::ReservedNativeDrag));
        }
        assert_eq!(
            g.key_down(canvas, press(Key::Escape, plain, false), &mut h),
            Decision::DelegateNative(Reason::ReservedNativeInput)
        );
        assert_eq!(g.key_up(canvas, Key::Escape, plain), Decision::DelegateNative(Reason::ReservedNativeInput));
        assert!(h.seen.is_empty());
    }

    #[test]
    fn scope_change_readiness_loss_and_palette_request_are_one_shot() -> Result<(), Reason> {
        let mut g = ShortcutGate::default();
        let mut h = host();
        let f = focus(Scope::Canvas);
        assert_eq!(
            g.key_down(f, press(Key::P, ctrl(true), false), &mut h),
            Decision::Invoked { intent: Intent::OpenPalette, receipt: Receipt::Applied }
        );
        assert_eq!(g.key_down(f, press(Key::P, ctrl(true), true), &mut h), Decision::Consume(Reason::RepeatSuppressed));
        let palette = Focus { generation: 2, scope: Scope::PaletteSearch, ..f };
        assert!(g.key_up(palette, Key::P, ctrl(true)).consumed());
        assert_eq!(
            g.key_down(palette, press(Key::Down, Modifiers::default(), false), &mut h),
            Decision::Palette(PaletteKey::Down)
        );
        assert_eq!(
            g.key_down(palette, press(Key::Down, Modifiers::default(), true), &mut h),
            Decision::Palette(PaletteKey::Down)
        );
        assert!(g.key_up(palette, Key::Down, Modifiers::default()).consumed());
        assert_eq!(
            g.key_down(f, press(Key::Z, ctrl(false), false), &mut h),
            Decision::Invoked { intent: intent(Platform::Other, Key::Z, true, false)?, receipt: Receipt::Applied }
        );
        let blocked = Focus { ready: false, ..f };
        assert_eq!(g.key_down(blocked, press(Key::Z, ctrl(false), true), &mut h), Decision::Consume(Reason::NotReady));
        assert_eq!(
            g.key_down(f, press(Key::Z, ctrl(false), true), &mut h),
            Decision::Consume(Reason::RepeatSuppressed)
        );
        assert_eq!(h.seen.len(), 2);
        Ok(())
    }

    #[cfg(feature = "core-adapter")]
    #[test]
    fn all_qualified_core_routes_match_actual_core_key_parser() -> Result<(), Reason> {
        use menrva_core::{AppCommand, KeyShortcut};
        let platform =
            if cfg!(any(target_os = "macos", target_os = "ios")) { Platform::Apple } else { Platform::Other };
        let keys = [
            ("b", Key::B),
            ("c", Key::C),
            ("e", Key::E),
            ("k", Key::K),
            ("l", Key::L),
            ("n", Key::N),
            ("o", Key::O),
            ("p", Key::P),
            ("r", Key::R),
            ("s", Key::S),
            ("u", Key::U),
            ("v", Key::V),
            ("x", Key::X),
            ("y", Key::Y),
            ("z", Key::Z),
            ("0", Key::Zero),
        ];
        let mut checked = 0;
        for (name, key) in keys {
            for command in [false, true] {
                for shift in [false, true] {
                    if let Ok(Intent::Command(binding)) = intent(platform, key, command, shift)
                        && binding.route() == Route::CoreKey
                    {
                        let Target::Key(ki) = binding.target() else { return Err(Reason::CatalogMissing) };
                        let AppCommand::Key { shortcut } = ki.app_command() else { return Err(Reason::CatalogMissing) };
                        assert_eq!(
                            menrva_core::key_shortcut(name.into(), command, shift, false, false),
                            Some(shortcut)
                        );
                        checked += 1;
                    }
                }
            }
        }
        assert!(checked >= 26);
        // A raw Ctrl+0 handed to core would toggle interface, not fit.
        assert_eq!(menrva_core::key_shortcut("0".into(), true, false, false, false), Some(KeyShortcut::Interface));
        assert_eq!(binding(platform, Key::Zero, true, false)?.route(), Route::DirectFit);
        Ok(())
    }
}
