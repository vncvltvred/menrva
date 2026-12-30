//! Cross-owner GPUI workspace model integration. No native window, renderer,
//! input device, artwork session, real preferences path or simulated widget.

use menrva_gpui_experiment::studio_shell as shell;

use menrva_gpui_experiment::{
    command_palette_model::{self as palette, Host, Receipt, Target},
    dock_panel_host::{DockError, DockPlan, Slot, SlotContent},
    focus_accessibility::{Decision, FocusModel, Origin, OwnerEpoch, Scope},
    layout::{Inspector, Layout, Panel, ShellLayout},
    native_focus::{workspace_choice_id, workspace_intent, workspace_trigger_id},
    panel_chrome::{DisclosureState, Section},
    studio_status::{CanvasHealth, SaveActivity, StatusSample, StatusStamp, StudioStatus, Tool},
    studio_theme::{SurfaceRole, Theme},
    studio_toolbar::{Admission, ToolbarAction, ToolbarDisabled, ToolbarGeometry, ToolbarHost, ToolbarObservation},
    workspace_controls::{Availability, Choice, ControlIntent},
    workspace_prefs::{PrefsError, WorkspacePrefs},
    workspace_splitter::{BeginResize, DockTarget, ResizeContext, ResizeError, ResizeGesture, ResizeStamp, Step},
};
use shell::{Navigation, Page};
use std::{
    collections::BTreeSet,
    fs, io,
    num::NonZeroU64,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

type Check<T = ()> = Result<T, Box<dyn std::error::Error>>;
const PREF_FILE: &str = "gpui-workspace.prefs";
const OWNER: OwnerEpoch = OwnerEpoch(NonZeroU64::MIN);

fn checked<T, E: std::fmt::Debug>(result: Result<T, E>) -> Check<T> {
    result.map_err(|err| format!("{err:?}").into())
}

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        for _ in 0..32 {
            let path = std::env::temp_dir().join(format!(
                "menrva-workspace-integration-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(err) => return Err(err),
            }
        }
        Err(io::Error::new(io::ErrorKind::AlreadyExists, "Workspace fixture names exhausted"))
    }

    fn bytes(&self) -> io::Result<Option<Vec<u8>>> {
        match fs::read(self.0.join(PREF_FILE)) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(err),
        }
    }

    fn sentinels(&self) -> io::Result<()> {
        fs::write(self.0.join("workspaces-v1"), b"shipping workspace sentinel")?;
        fs::write(self.0.join("artwork-sentinel"), b"opaque unrelated artwork sentinel")
    }

    fn verify_sentinels(&self) -> io::Result<()> {
        assert_eq!(fs::read(self.0.join("workspaces-v1"))?, b"shipping workspace sentinel");
        assert_eq!(fs::read(self.0.join("artwork-sentinel"))?, b"opaque unrelated artwork sentinel");
        Ok(())
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn available(_: Panel) -> Availability {
    Availability::Available
}

fn context(layout: ShellLayout, generation: u64, width: u32, height: u32) -> ResizeContext {
    ResizeContext { stamp: ResizeStamp { document: 1, layout: generation, geometry: 1 }, shell: layout, width, height }
}

fn unique_focus_ids(controls: &[menrva_gpui_experiment::focus_accessibility::Control]) {
    let ids: BTreeSet<_> = controls.iter().map(|control| control.id).collect();
    assert_eq!(ids.len(), controls.len());
    assert!(controls.iter().all(|control| !control.label.is_empty() && !control.label_key.is_empty()));
}

/// Use the actual staged shell Navigation and focus model rather than
/// emulating its decisions with a synthetic layout switch.
fn select_preset(
    nav: &mut Navigation,
    focus: &mut FocusModel,
    owner: OwnerEpoch,
    modal: OwnerEpoch,
    layout: Layout,
) -> Check {
    let (plan, _) = nav.plan(1600.0, 800.0);
    let workspace = nav.controls(owner, Scope::Workspace, plan, false, &[], available);
    unique_focus_ids(&workspace);
    checked(focus.replace_controls(focus.frame() + 1, workspace))?;
    let trigger = workspace_trigger_id(owner, true);
    assert_eq!(focus.activate(focus.stamp(), trigger, Origin::Pointer), Decision::Activate(trigger));
    let intent = workspace_intent(trigger, owner, None, nav.chooser, available).ok_or("workspace trigger")?;
    assert_eq!(intent, ControlIntent::OpenPresets);
    assert!(nav.apply(intent, available));
    focus.open_modal(modal, None);
    let controls = nav.controls(owner, Scope::Modal(modal), plan, false, &[], available);
    unique_focus_ids(&controls);
    checked(focus.replace_controls(focus.frame() + 1, controls))?;
    assert!(focus.exposed_controls().all(|control| control.scope == Scope::Modal(modal)));
    let id = workspace_choice_id(modal, Choice::Preset(layout));
    let modal_stamp = focus.stamp();
    assert_eq!(focus.activate(modal_stamp, id, Origin::Pointer), Decision::Activate(id));
    let intent = workspace_intent(id, owner, Some(modal), nav.chooser, available).ok_or("preset choice")?;
    assert_eq!(intent, ControlIntent::SelectPreset(layout));
    assert!(nav.apply(intent, available));
    focus.close_modal(modal);
    assert_eq!(nav.page(), Page::Work);
    assert_eq!(focus.scope(), Scope::Workspace);
    assert_eq!(focus.activate(modal_stamp, id, Origin::Pointer), Decision::Handled);
    assert_eq!(workspace_intent(id, owner, None, nav.chooser, available), None);
    Ok(())
}

#[test]
fn all_ten_real_navigation_save_restore_theme_and_distinct_dock_wishes() -> Check {
    let scratch = Scratch::new()?;
    scratch.sentinels()?;
    let mut prefs = WorkspacePrefs::load(&scratch.0)?;
    assert_eq!(scratch.bytes()?, None);
    let mut nav = Navigation::new(prefs.state());
    let mut focus = FocusModel::default();
    assert!(prefs.save_theme(Some(Theme::NeutralLight))?.is_some());
    let mut all_wishes = Vec::new();
    for (index, layout) in Layout::ALL.into_iter().enumerate() {
        let generation = u64::try_from(index)? + 2;
        let modal = OwnerEpoch(NonZeroU64::new(generation).ok_or("owner generation")?);
        let before = scratch.bytes()?;
        select_preset(&mut nav, &mut focus, OWNER, modal, layout)?;
        assert_eq!(scratch.bytes()?, before); // navigation is not persistence
        assert_eq!(nav.layout.layout, layout);
        prefs.save_if_changed(nav.layout)?;

        // Studio must retain all three distinct inspector-specific dock wishes.
        let inspectors: &[Inspector] = if layout == Layout::Studio { &Inspector::ALL } else { &[nav.layout.inspector] };
        for &inspector in inspectors {
            if layout == Layout::Studio {
                assert!(nav.inspect(inspector));
                prefs.save_if_changed(nav.layout)?;
            }
            let ctx = context(nav.layout, generation, 1600, 800);
            let mut sizes = prefs.sizes(layout);
            let plan = checked(DockPlan::for_preferences(ctx, sizes))?;
            let mut seen = BTreeSet::new();
            let binding = checked(plan.bind(|request| {
                // Just a typed identity receipt; no fake native widget.
                if let Some(panel) = request.slot.panel() {
                    assert!(seen.insert(panel.label()));
                }
                Some(SlotContent::Available(request.slot))
            }))?;
            assert_eq!(binding.slots().len(), plan.slots().len());
            for slot in plan.slots() {
                if let Slot::Dock(target) = slot.slot {
                    let before = scratch.bytes()?;
                    let commit = checked(ctx.step(sizes, target, Step::Grow, true))?.projection();
                    assert_eq!(scratch.bytes()?, before);
                    sizes = commit.preferences;
                    prefs.save_sizes(sizes)?;
                    let actual = checked(DockPlan::for_preferences(ctx, sizes))?;
                    assert_eq!(actual.layout_plan(), commit.plan);
                }
            }
            let reread = WorkspacePrefs::load(&scratch.0)?;
            assert_eq!(reread.state(), nav.layout);
            assert_eq!(reread.theme(), Some(Theme::NeutralLight));
            assert_eq!(reread.sizes(layout), sizes);
        }
        all_wishes.push((layout, prefs.sizes(layout)));
    }
    let snapshot = scratch.bytes()?;
    let restored = WorkspacePrefs::load(&scratch.0)?;
    for (layout, sizes) in all_wishes {
        assert_eq!(restored.sizes(layout), sizes);
    }
    assert_eq!(restored.theme(), Some(Theme::NeutralLight));
    assert_eq!(restored.theme().map(|theme| theme.tokens().surface(SurfaceRole::Panel).hex()), Some(0xe8e8e8));
    assert_eq!(scratch.bytes()?, snapshot);
    scratch.verify_sentinels()?;
    Ok(())
}

#[derive(Default)]
struct ReadOnlyHost {
    context: palette::Context,
    attempted: usize,
}
impl Host<u64> for ReadOnlyHost {
    fn context(&self, _: u64) -> palette::Context {
        self.context
    }
    fn supports(&self, _: u64, _: Target) -> bool {
        true
    }
    fn invoke(&mut self, _: u64, _: Target) -> Receipt {
        self.attempted += 1;
        Receipt::Refused
    }
}
impl ToolbarHost<u64> for ReadOnlyHost {}

#[test]
fn narrow_collapsed_drawers_focus_ids_and_exact_toolbar_intents_are_disjoint() -> Check {
    let scratch = Scratch::new()?;
    scratch.sentinels()?;
    let prefs = WorkspacePrefs::load(&scratch.0)?;
    let host = ReadOnlyHost::default();
    let stamp = StatusStamp { generation: 1, sequence: 1 };
    let admission = Admission {
        expected: Some(stamp),
        observed: Some(ToolbarObservation { stamp, tool: Some(Tool::Paint) }),
        ready: true,
    };
    let rows = admission.rows(1, &host);
    for (index, layout) in Layout::ALL.into_iter().enumerate() {
        let modal = OwnerEpoch(NonZeroU64::new(u64::try_from(index)? + 2).ok_or("modal")?);
        let mut nav = Navigation::new(ShellLayout { layout, inspector: Inspector::Layers });
        for (width, height) in [(0, 0), (320, 240), (1600, 800), (u32::MAX, u32::MAX)] {
            let ctx = context(nav.layout, 1, width, height);
            let plan = checked(DockPlan::for_preferences(ctx, prefs.sizes(layout)))?;
            let mut ids = BTreeSet::new();
            for request in plan.slots() {
                assert!(ids.insert(request.slot.label()));
            }
            let controls = nav.controls(OWNER, Scope::Workspace, plan.layout_plan(), false, &rows, available);
            unique_focus_ids(&controls);
            let geometry = ToolbarGeometry::for_width(width);
            let commands =
                geometry.inline(&rows).chain(geometry.hidden(&rows)).map(|row| row.action).collect::<Vec<_>>();
            assert_eq!(commands, ToolbarAction::ALL);
            if width == 320 || width == 0 || layout == Layout::Canvas {
                assert_eq!(plan.slots().len(), 1);
                assert_eq!(plan.slots().first().map(|slot| slot.slot), Some(Slot::Canvas));
            }
        }
        let (plan, _) = nav.plan(320.0, 240.0);
        let mut focus = FocusModel::default();
        checked(focus.replace_controls(1, nav.controls(OWNER, Scope::Workspace, plan, false, &rows, available)))?;
        assert!(nav.apply(ControlIntent::OpenFeatures, available));
        focus.open_modal(modal, None);
        let missing = |panel| {
            if panel == Panel::Reference { Availability::Unavailable("No controller") } else { Availability::Available }
        };
        let controls = nav.controls(OWNER, Scope::Modal(modal), plan, false, &rows, missing);
        unique_focus_ids(&controls);
        checked(focus.replace_controls(2, controls))?;
        let exposed: Vec<_> = focus.exposed_controls().collect();
        assert_eq!(exposed.len(), Panel::ALL.len() + 1);
        assert!(exposed.iter().all(|control| control.scope == Scope::Modal(modal)));
        let disabled = workspace_choice_id(modal, Choice::Feature(Panel::Reference));
        assert_eq!(focus.activate(focus.stamp(), disabled, Origin::Pointer), Decision::Handled);
        assert_eq!(workspace_intent(disabled, OWNER, Some(modal), nav.chooser, missing), None);
        let chosen = workspace_choice_id(modal, Choice::Feature(Panel::Layers));
        let old_stamp = focus.stamp();
        assert_eq!(focus.activate(old_stamp, chosen, Origin::Pointer), Decision::Activate(chosen));
        let intent = workspace_intent(chosen, OWNER, Some(modal), nav.chooser, missing).ok_or("feature choice")?;
        assert!(nav.apply(intent, missing));
        assert_eq!(nav.page(), Page::Drawer(Panel::Layers));
        focus.close_modal(modal);
        let drawer_controls = nav.controls(OWNER, Scope::Workspace, plan, false, &rows, available);
        unique_focus_ids(&drawer_controls);
        assert!(!drawer_controls.iter().any(|control| control.id == shell::canvas(OWNER)));
        assert!(!drawer_controls.iter().any(|control| control.id == shell::tool_id(OWNER, ToolbarAction::Paint)));
        assert!(drawer_controls.iter().any(|control| control.id == shell::back(OWNER)));
        checked(focus.replace_controls(3, drawer_controls))?;
        assert_eq!(focus.activate(old_stamp, chosen, Origin::Pointer), Decision::Handled);
        assert!(nav.apply(ControlIntent::Dismiss, available));
        assert_eq!(nav.page(), Page::Work);
        assert_eq!(nav.layout.layout, layout);
        assert_eq!(scratch.bytes()?, None);
    }
    assert_eq!(host.attempted, 0);
    scratch.verify_sentinels()?;
    Ok(())
}

#[test]
fn transient_disclosure_splitter_and_stale_admission_never_write_or_change_document() -> Check {
    let scratch = Scratch::new()?;
    scratch.sentinels()?;
    let mut prefs = WorkspacePrefs::load(&scratch.0)?;
    prefs.save(ShellLayout::default())?;
    let snapshot = scratch.bytes()?;
    let mut nav = Navigation::new(prefs.state());
    let ctx = context(nav.layout, 1, 1600, 800);
    let mut disclosure = DisclosureState::default();
    disclosure.set_expanded(Panel::Layers, Section::Advanced, true);
    let target = DockTarget { side: menrva_gpui_experiment::workspace_splitter::DockSide::Right, panel: Panel::Layers };
    let mut gesture = ResizeGesture::default();
    let ticket = checked(gesture.begin(BeginResize {
        context: ctx,
        preferences: prefs.sizes(Layout::Studio),
        target,
        pointer: 77,
        coordinate: 120.0,
        admitted: true,
    }))?;
    let preview = checked(gesture.preview(ticket, 77, ctx, 60.0))?;
    let projected = checked(DockPlan::for_preview(ctx, preview))?;
    assert_ne!(projected.layout_plan(), ctx.shell.plan(ctx.width, ctx.height));
    assert_eq!(scratch.bytes()?, snapshot);
    // A real UI selection changes the layout generation. No terminal receipt
    // may escape from the old captured document/body/layout.
    assert!(nav.apply(ControlIntent::OpenPresets, available));
    assert!(nav.apply(ControlIntent::SelectPreset(Layout::Canvas), available));
    let changed = context(nav.layout, 2, 1600, 800);
    assert_eq!(gesture.release(ticket, 77, changed, 60.0), Err(ResizeError::Stale));
    assert_eq!(DockPlan::for_preview(changed, preview), Err(DockError::StalePreview));
    assert!(!gesture.active());
    assert!(disclosure.expanded(Panel::Layers, Section::Advanced));
    assert!(!disclosure.expanded(Panel::Brush, Section::Advanced));

    let old = StatusStamp { generation: 1, sequence: 1 };
    let current = StatusStamp { generation: 2, sequence: 1 };
    let sample = StatusSample {
        stamp: old,
        dimensions: None,
        zoom: None,
        tool: Some(Tool::Erase),
        save_read: None,
        save_activity: SaveActivity::Unknown,
        health: CanvasHealth::Unknown,
    };
    assert_eq!(StudioStatus::present(Some(current), Some(sample)).tool, None);
    let host = ReadOnlyHost::default();
    let old_admission = Admission {
        expected: Some(old),
        observed: Some(ToolbarObservation { stamp: old, tool: Some(Tool::Erase) }),
        ready: true,
    };
    let intent = checked(old_admission.row(ToolbarAction::Paint, 1, &host).availability)?;
    let stale_admission = Admission { expected: Some(current), ..old_admission };
    assert_eq!(stale_admission.admit(intent, 1, &host), Err(ToolbarDisabled::Stale));
    assert_eq!(host.attempted, 0);
    assert_eq!(scratch.bytes()?, snapshot);
    assert_eq!(WorkspacePrefs::load(&scratch.0)?.state(), ShellLayout::default());
    scratch.verify_sentinels()?;
    Ok(())
}

#[test]
fn stale_window_and_reset_are_explicit_only_no_op_does_not_migrate() -> Check {
    let scratch = Scratch::new()?;
    scratch.sentinels()?;
    let path = scratch.0.join(PREF_FILE);
    let old = b"menrva-gpui-workspace:1\nlayout=studio\ninspector=layers\n";
    fs::write(&path, old)?;
    let mut first = WorkspacePrefs::load(&scratch.0)?;
    let mut second = WorkspacePrefs::load(&scratch.0)?;
    assert_eq!(first.save_if_changed(first.state())?, None);
    assert_eq!(first.save_theme(None)?, None);
    assert_eq!(first.save_sizes(first.sizes(Layout::Studio))?, None);
    assert_eq!(fs::read(&path)?, old);
    assert!(first.save_theme(Some(Theme::NeutralLight))?.is_some());
    let published = fs::read(&path)?;
    assert!(matches!(second.save_theme(None), Err(PrefsError::Conflict)));
    assert!(matches!(second.save_if_changed(second.state()), Err(PrefsError::Conflict)));
    assert_eq!(fs::read(&path)?, published);
    scratch.verify_sentinels()?;
    Ok(())
}

#[test]
fn reset_collapsed_studio_sizes_preserves_other_presets_and_reconciles_focus() -> Check {
    use menrva_gpui_experiment::workspace_splitter::DockSide;
    use shell::settings::{Edit, Field, Row, Workspace};

    // Match Studio's Settings frame, including the workspace controls ahead of the settings rows.
    fn settings_frame(
        workspace: &Workspace,
        nav: &Navigation,
        focus: &mut FocusModel,
        stamp: ResizeStamp,
        width: f32,
    ) -> Check<(DockPlan, Vec<Row>)> {
        assert_eq!(nav.page(), Page::Drawer(Panel::Settings));
        let dock = workspace.plan(nav.layout, stamp, width, 400.).ok_or("body plan")?;
        let rows = workspace.rows(OWNER, &dock);
        let mut controls = nav.controls(OWNER, Scope::Workspace, dock.layout_plan(), false, &[], available);
        controls.extend(rows.iter().map(|row| row.control.clone()));
        checked(focus.replace_controls(focus.frame() + 1, controls))?;
        Ok((dock, rows))
    }

    let (mut workspace, initial, _) = Workspace::restore(None);
    let mut nav = Navigation::new(initial);
    let mut focus = FocusModel::default();
    let mut stamp = ResizeStamp { document: OWNER.0.get(), layout: 1, geometry: 1 };
    let layers = DockTarget { side: DockSide::Right, panel: Panel::Layers };

    // Both presets use the same dock target. Reset must be scoped to the current preset.
    for (epoch, preset) in [(2, Layout::Animation), (3, Layout::Studio)] {
        select_preset(&mut nav, &mut focus, OWNER, OwnerEpoch(NonZeroU64::new(epoch).ok_or("epoch")?), preset)?;
        assert!(nav.apply(ControlIntent::OpenFeatures, available));
        assert!(nav.apply(ControlIntent::RevealFeature(Panel::Settings), available));
        stamp.layout += 1;
        let (dock, rows) = settings_frame(&workspace, &nav, &mut focus, stamp, 1280.)?;
        let grow =
            rows.iter().find(|r| r.edit == Edit::Resize(layers, Step::Grow) && r.control.enabled).ok_or("grow")?;
        let id = grow.control.id;
        assert_eq!(focus.activate(focus.stamp(), id, Origin::Pointer), Decision::Activate(id));
        assert!(workspace.apply(grow.edit, &dock));
        stamp.layout += 1;
        if preset == Layout::Animation {
            assert!(nav.apply(ControlIntent::Dismiss, available));
        }
    }
    let animation = workspace.sizes(Layout::Animation);
    assert_eq!(animation.get(layers).ok_or("Animation size")?.extent, 304);
    let (wide, rows) = settings_frame(&workspace, &nav, &mut focus, stamp, 1280.)?;
    assert_eq!(wide.layout_plan().right.ok_or("Studio dock")?.extent, 336);
    let id = rows.iter().find(|r| r.edit == Edit::Reset).ok_or("reset")?.control.id;
    assert_eq!(focus.request_focus(focus.stamp(), id, Origin::Keyboard), Decision::Focus(Some(id)));
    let before = focus.stamp();

    // One point below the 600 + 56 + 320 threshold. The stored size still offers Reset.
    stamp.geometry += 1;
    let (narrow, rows) = settings_frame(&workspace, &nav, &mut focus, stamp, 975.)?;
    assert_eq!(workspace.sizes(Layout::Studio).get(layers).ok_or("hidden size")?.extent, 336);
    assert!(narrow.slot(Slot::Dock(layers)).is_none());
    assert!(!rows.iter().any(|r| matches!(r.edit, Edit::Resize(..))));
    let reset = rows.iter().find(|r| r.control.id == id && r.control.enabled).ok_or("collapsed reset")?;
    assert_eq!(reset.edit, Edit::Reset);
    assert_eq!(focus.focused(), Some(id));
    assert_eq!(focus.activate(before, id, Origin::Assistive), Decision::Handled);
    let current = focus.stamp();
    assert_eq!(focus.activate(current, id, Origin::Assistive), Decision::Activate(id));
    assert!(workspace.apply(reset.edit, &narrow));

    stamp.layout += 1;
    let (_, rows) = settings_frame(&workspace, &nav, &mut focus, stamp, 975.)?;
    assert!(!rows.iter().any(|r| r.edit == Edit::Reset));
    assert_eq!(focus.focused(), Some(workspace_trigger_id(OWNER, true)));
    assert_eq!(focus.activate(current, id, Origin::Assistive), Decision::Handled);
    stamp.geometry += 1;
    let (restored, _) = settings_frame(&workspace, &nav, &mut focus, stamp, 1280.)?;
    assert_eq!(restored.layout_plan().right.ok_or("restored Studio dock")?.extent, 320);
    assert_eq!(workspace.sizes(Layout::Animation), animation);
    assert!(!workspace.can_save());
    assert!(workspace.publish(Field::Sizes, nav.layout).is_none());
    Ok(())
}

#[test]
fn disconnected_actual_shell_exposes_no_canvas_input_or_fake_connected_status() -> Check {
    let disconnected = shell::Status::Disconnected;
    assert!(disconnected.label().contains("Disconnected"));
    assert!(!disconnected.detail().is_empty());
    let gate = shell::Gate::default();
    assert!(!gate.has_job());
    assert!(!gate.can_begin());
    let nav = Navigation::default();
    let (plan, _) = nav.plan(1600.0, 800.0);
    let controls = nav.controls(OWNER, Scope::Workspace, plan, false, &[], available);
    assert!(!controls.iter().any(|control| control.id == shell::canvas(OWNER)));
    assert_eq!(
        StudioStatus::present(None, None).fields().first().map(|field| field.value.as_str()),
        Some("No document")
    );
    Ok(())
}
