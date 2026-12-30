"""Offline qualification for the independent GPUI experiment. Requires Python 3.11+."""
import argparse
from dataclasses import dataclass
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tomllib

PORT = Path(__file__).resolve().parent
ROOT = PORT.parents[1]
PACKAGE = "menrva-gpui-experiment"
REGISTRY = "registry+https://github.com/rust-lang/crates.io-index"
GPUI = ("gpui", "gpui_platform")
PLATFORM_FEATURES = {"font-kit", "wayland", "x11"}
FEATURE_EDGES = {
    "core-adapter": {"dep:menrva-core", "dep:image", "dep:png", "dep:rustix"},
    "native-viewport": {"core-adapter", "dep:menrva-engine", "dep:menrva-gpu", "dep:image"},
    "gpui-input": set(),
    "native-window-handle": {"dep:raw-window-handle"},
    "x11-tablet": {"native-window-handle", "dep:x11rb"},
    "wayland-tablet": {"dep:wayland-protocols"},
}
# Version, target, optional, defaults and requested features on the direct dependency.
PINS = {
    "image": ("0.25.10", None, True, False, set()),
    "unicode-segmentation": ("1.13.3", None, False, True, set()),
    "png": ("0.18.1", "cfg(unix)", True, True, set()),
    "rustix": ("1.1.5", "cfg(unix)", True, False, {"std", "fs"}),
    "raw-window-handle": ("0.6.2", None, True, True, set()),
    "x11rb": ("0.13.2", 'cfg(target_os = "linux")', True, True, {"xinput"}),
    "wayland-protocols": ("0.32.13", 'cfg(target_os = "linux")', True, True,
                          {"client", "staging", "unstable"}),
}


def require(ok, message):
    if not ok:
        raise ValueError(message)


def run(args):
    print("+", *args, flush=True)
    return subprocess.check_output(args, cwd=PORT, text=True)


def get_lock():
    path = PORT / "Cargo.lock"
    raw = path.read_bytes()
    index = tomllib.loads(raw.decode())["package"]
    print("Nested lock SHA-256", hashlib.sha256(raw).hexdigest())
    for name in GPUI:
        rows = [p for p in index if p["name"] == name]
        require(len(rows) == 1 and rows[0]["version"] == "0.3.0"
                and rows[0].get("source") == REGISTRY, f"unexpected {name} lock identity")
    return index


def integration_sources():
    sources = {path.resolve() for path in (PORT / "tests").glob("*.rs")}
    sources.update(path.resolve() for path in (PORT / "tests").glob("*/main.rs"))
    return sources


def inspect_test_targets(targets):
    sources = integration_sources()
    enabled = {Path(t["src_path"]).resolve() for t in targets if t["kind"] == ["test"] and t["test"]}
    require(sources, "no integration test sources")
    missing = sorted(sources - enabled)
    require(not missing, f"missing or disabled integration tests: {missing}")
    print("Integration tests:", ", ".join(sorted(str(p.relative_to(PORT)) for p in enabled)))


def inspect_port(data, lock):
    require(Path(data["workspace_root"]).resolve() == PORT, "wrong workspace root")
    members = data["workspace_members"]
    require(len(members) == 1, "unexpected nested workspace members")
    packages = {p["id"]: p for p in data["packages"]}
    p = packages[members[0]]
    require(p["name"] == PACKAGE and p["publish"] == [], "expected a private GPUI shell")
    require(Path(p["manifest_path"]).resolve() == PORT / "Cargo.toml", "wrong manifest")
    require(p["rust_version"] == "1.100", "unexpected experiment Rust requirement")
    deps = {d["name"]: d for d in p["dependencies"]}
    for name in GPUI:
        d = deps[name]
        require(d["req"] == "=0.3.0" and d["source"] == REGISTRY and not d["optional"],
                f"unreviewed source or version of {name}")
    platform = deps["gpui_platform"]
    require(not platform["uses_default_features"]
            and PLATFORM_FEATURES <= set(platform["features"]), "incomplete platform features")
    for feature, edges in FEATURE_EDGES.items():
        require(set(p["features"][feature]) == edges, f"wrong dependency edges for {feature}")
    for crate in ("core", "engine", "gpu"):
        d = deps[f"menrva-{crate}"]
        require(d["optional"] and d["target"] is None
                and Path(d["path"]).resolve() == ROOT / "crates" / crate,
                f"wrong path or gate for menrva-{crate}")
    for name, (version, target, optional, defaults, features) in PINS.items():
        d = deps[name]
        require(d["req"] == "=" + version and d["source"] == REGISTRY
                and d["target"] == target and d["optional"] == optional
                and d["uses_default_features"] == defaults and set(d["features"]) == features,
                f"unexpected dependency declaration for {name}")
        require(any(r["name"] == name and r["version"] == version
                    and r.get("source") == REGISTRY for r in lock), f"missing locked {name}")
    require(any(t["kind"] == ["bin"] and t["name"] == PACKAGE and t["test"] for t in p["targets"])
            and any(t["kind"] == ["lib"] and t["test"] for t in p["targets"]),
            "missing application or library test target")
    inspect_test_targets(p["targets"])
    require(any(r["name"] == PACKAGE and r["version"] == p["version"] for r in lock),
            "package absent from nested lock")
    return packages


def enabled_features(requested):
    expected = set(requested)
    if "native-viewport" in expected:
        expected.add("core-adapter")
    if "x11-tablet" in expected:
        expected.add("native-window-handle")
    return expected


def inspect_graph(data, packages, requested, host, cfg):
    resolved = data["resolve"]
    require(resolved and resolved["root"] == data["workspace_members"][0], "missing root graph")
    nodes = {n["id"]: n for n in resolved["nodes"]}
    root = nodes[resolved["root"]]
    viewport = "native-viewport" in requested
    expected = enabled_features(requested)
    require(set(root["features"]) == expected, "unexpected feature activation")
    enabled = "core-adapter" in expected
    # GPUI and the core can pull in the same crates transitively even with a direct gate off.
    direct = {packages[d["pkg"]]["name"]: d["pkg"] for d in root["deps"]}
    require(set(GPUI) <= direct.keys(), "missing direct GPUI dependency")
    gates = {
        "menrva-core": enabled,
        "menrva-engine": viewport,
        "menrva-gpu": viewport,
        "image": enabled,
        "png": enabled and "unix" in cfg,
        "rustix": enabled and "unix" in cfg,
        "wayland-protocols": "wayland-tablet" in expected and 'target_os="linux"' in cfg,
        "raw-window-handle": "native-window-handle" in expected,
        "x11rb": "x11-tablet" in expected and 'target_os="linux"' in cfg,
        "unicode-segmentation": True,
    }
    for name, active in gates.items():
        require((name in direct) == active, f"unexpected direct dependency on {name}")
        if active and name in PINS:
            dep = packages[direct[name]]
            require(dep["source"] == REGISTRY and dep["version"] == PINS[name][0],
                    f"unexpected resolved identity for {name}")
    if enabled:
        require(direct["image"] in nodes[direct["gpui"]]["dependencies"],
                "GPUI and the experiment must share the same image package")
    visited = set()
    remaining = [root["id"]]
    while remaining:
        key = remaining.pop()
        if key in visited:
            continue
        visited.add(key)
        remaining.extend(nodes[key]["dependencies"])
    names = {packages[key]["name"] for key in visited}
    require("menrva-desktop" not in names, "shipping desktop entered the graph")
    for name in ("menrva-core", "menrva-engine", "menrva-gpu"):
        require((name in names) == enabled, f"unexpected reachability of {name}")
    for key in visited:
        p = packages[key]
        if p["name"] in GPUI:
            require(p["version"] == "0.3.0" and p["source"] == REGISTRY,
                    "unexpected resolved GPUI origin")
    require(set(GPUI) <= names, "GPUI dependencies missing")
    if "linux" in host:
        require({"gpui_platform_linux", "gpui_renderer_wgpu"} <= names, "Linux backend missing")
    elif "darwin" in host:
        require({"gpui_platform_macos", "gpui_platform_apple"} <= names, "Apple backend missing")
    elif "windows" in host:
        require({"gpui_platform_windows", "gpui_renderer_d3d11"} <= names, "Windows backend missing")
    wgpu = sorted(packages[key]["version"] for key in visited if packages[key]["name"] == "wgpu")
    print("Resolved host", host, "features", sorted(expected), "direct", sorted(direct),
          "reachable", len(visited), "wgpu", wgpu)


@dataclass(frozen=True)
class Suite:
    require_pass: bool
    deferred: str | None = None
    named_pass: str | None = None
    required_passes: tuple[str, ...] = ()
    required_ignored: tuple[str, ...] = ()
    closed_cases: tuple[str, ...] = ()


REQUIRED = Suite(True)
GATED = Suite(False)
# Exact same-crate witnesses and the formerly duplicated shell tests.
FOCUS_MODEL_CASES = (
    "native_focus::focus_editor_integration::ime_preview_does_not_publish_query_and_committed_edit_invalidates_old_rows",
    "native_focus::focus_editor_integration::keyboard_release_and_pointer_assistive_echo_invoke_at_most_one_palette_target",
    "native_focus::focus_editor_integration::disabled_row_and_unmounted_editor_do_not_admit_focus_activation_or_query",
    "native_focus::focus_editor_integration::menu_palette_same_catalog_id_has_distinct_modal_owner_and_consumes_one_route",
    "native_focus::focus_editor_integration::stale_editor_event_after_close_or_owner_replacement_cannot_publish_query",
    "native_focus::focus_editor_integration::composing_search_admits_no_hardware_undo_and_old_typing_release_never_reaches_canvas_owner",
    "native_focus::focus_editor_integration::alternative_shortcut_gate_native_click_claim_is_once_and_revoked_across_owners",
    "native_focus::focus_editor_integration::real_native_input_and_dispatcher_drain_old_pen_hold_before_editor_and_decision",
    "native_focus::focus_editor_integration::reviewed_discard_receipt_cannot_be_remapped_to_a_new_document_or_menu_command",
    "native_focus::focus_editor_integration::search_key_down_repeats_tab_escape_and_modal_restore_never_retarget_an_editor_press",
    "native_focus::connected_focus_contract::connected_owner_reset_retires_old_chooser_keyboard_and_preserves_workspace",
    "native_focus::connected_focus_contract::workspace_switch_revokes_pen_and_requires_fresh_worker_and_scene_witnesses",
    "native_focus::connected_focus_contract::fixture_features_refuse_unmounted_owners_and_settings_traps_only_real_focus",
    "native_focus::connected_focus_contract::close_during_resize_cannot_overtake_frame_release_or_accept_foreign_review",
    "native_focus::panel_focus_integration::real_toolbar_and_plugin_controls_have_disjoint_owner_epochs_and_one_activation",
    "native_focus::panel_focus_integration::plugin_registration_replacement_cancels_held_key_and_old_one_shot_ticket",
    "native_focus::panel_focus_integration::query_editor_owns_ime_and_blocks_pen_while_panel_qualification_is_absent",
    "native_focus::panel_focus_integration::detached_layer_property_and_reorder_never_gain_authority_from_panel_focus",
    "native_focus::panel_focus_integration::material_channel_replacement_rejects_old_property_despite_same_row_number_and_label",
)
# The XI2 ingress model and axis checks are ordinary library tests on every host.
XI2_MODEL_CASES = (
    "native_input::backend_contract::tests::device_identity_is_unique_within_each_discovery_reply",
    "native_input::backend_contract::tests::physical_source_and_tool_identity_are_both_required",
    "native_input::backend_contract::tests::held_pen_lands_at_the_first_real_pressure_and_lifts_once",
    "native_input::backend_contract::tests::only_a_continuous_primary_press_on_the_same_canvas_can_wait",
    "native_input::backend_contract::tests::seat_rejects_competing_tip_and_held_motion_after_rearm",
    "native_input::platform_pen::tests::xi2_validates_lone_tilt_even_on_a_pressureless_lift",
)
XI2_HOST_CASES = (
    "native_input::backend_contract::x11::host::tests::late_close_and_resize_cannot_retire_a_refocused_canvas_on_the_same_document",
    "native_input::backend_contract::x11::host::tests::exact_device_set_and_paired_tilt_are_rechecked",
    "native_input::backend_contract::x11::host::tests::swapping_stylus_and_eraser_ids_requires_new_approval",
    "native_input::backend_contract::x11::host::tests::overlapping_tablet_cannot_supply_the_active_erasers_lift",
    "native_input::backend_contract::x11::host::tests::real_dispatcher_retries_only_busy_and_keeps_equal_time_order",
    "native_input::backend_contract::x11::host::tests::disconnect_dropped_packet_or_blur_cancel_once_even_under_pressure",
    "native_input::backend_contract::x11::host::tests::close_and_resize_defer_to_the_original_worker_barrier",
)
XI2_HOST_CORE_CASES = (
    "native_input::backend_contract::x11::host::tests::only_a_returned_matching_busy_contact_can_be_retried",
    "native_input::backend_contract::x11::host::tests::offered_contacts_and_pending_cancellation_hold_the_draw_slot",
    "native_input::backend_contract::x11::host::timing::clock_checks::wrapped_xi2_lift_on_draw_and_hold_deadline_precedes_tick",
)
STUDIO_SHELL_CASES = (
    "studio_shell::tests::exact_modal_ids_and_availability_survive_rerender",
    "studio_shell::tests::narrow_status_prioritizes_stop_wait_and_settings_without_dropping_details",
    "studio_shell::tests::a_wider_sibling_reveals_the_same_header_command_once",
    "studio_shell::tests::collapsed_inspector_and_disconnected_canvas_are_not_focus_targets",
    "studio_shell::tests::connecting_from_gallery_retires_old_feature_intents_without_resetting_workspace",
    "studio_shell::tests::explicit_layout_commit_retains_the_shared_inspector",
    "studio_shell::tests::canvas_directory_rechecks_every_feature_and_refuses_stale_activation",
    "studio_shell::tests::use_logical_size_once_at_dock_thresholds",
    "studio_shell::tests::real_publisher_rejects_cancelled_old_job_without_constructing_an_image",
    "studio_shell::tests::closing_withdraws_the_layout_but_keeps_the_exact_outstanding_ticket",
    "studio_shell::tests::a_fatal_view_can_finish_close_review_but_cannot_restore_pixels",
    "studio_shell::tests::resize_keeps_the_canvas_handle_without_preserving_input_or_stealing_focus",
    "studio_shell::tests::panel_device_loss_replaces_the_canvas_binding_and_status_together",
    "studio_shell::tests::blocked_or_fatal_actions_never_enable_admission",
    "studio_shell::tests::repeated_resizes_and_close_do_not_overtake_resumption",
    "studio_shell::tests::resume_requires_fresh_bounds_and_scene_receipt",
    "studio_shell::tests::focus_gates_contacts_and_preserves_eraser_axes_without_promoted_mouse",
    "studio_shell::tests::native_owner_retires_exactly_one_contact_across_cancelled_close",
    "studio_shell::tests::all_disabled_features_leave_close_focusable",
    "studio_shell::developer::tests::normal_start_and_unrelated_args_do_not_request_new_artwork",
    "studio_shell::settings_tests::default_chrome_has_no_file_owner_and_no_hidden_resize_controls",
    "studio_shell::terminal_tests::abandoning_an_unreviewed_session_requires_fresh_explicit_consent",
    "studio_shell::panel_tests::mounted_panels_cannot_alias_the_workspace_or_activate_stale_handles",
    "studio_shell::commands::tests::single_typed_menu_route_opens_the_real_workspace_chooser_once",
    "studio_shell::commands::tests::committed_query_keeps_disabled_targets_inert_and_checks_row_revision",
    "studio_shell::failed_bind_tests::review_must_still_be_current_and_abandonment_needs_its_own_answer",
    "studio_shell::waiting_tests::only_elapsed_changes_are_reported_until_the_actual_receipt",
    "studio_shell::study_dock_tests::only_the_actual_visible_study_docks_are_mounted",
    "studio_shell::study_dock_tests::chooser_explains_collapsed_primary_and_secondary_studies",
    "studio_shell::study_dock_tests::modal_and_full_screen_drawer_cannot_authorize_reads",
    "studio_shell::property_reveal_tests::late_missing_and_duplicate_readings_cannot_move_a_later_frame",
    "studio_shell::property_reveal_tests::inner_choice_already_shifted_by_the_child_needs_only_outer_overflow",
    "studio_shell::property_reveal_tests::clipped_viewport_oversized_row_and_both_limits",
    "studio_shell::property_reveal_tests::invalid_measurements_and_stale_scroll_ranges_are_rejected",
    "studio_shell::layer_key_tests::only_unmodified_single_navigation_presses_address_opacity",
    "studio_shell::toolbar_observations::only_matching_ready_observations_distinguish_on_off_and_unknown",
    "studio_shell::failure_dialog_tests::refusal_requires_its_own_current_failure_and_a_single_fresh_answer",
    "studio_shell::failure_dialog_tests::cancel_is_initial_tab_is_trapped_and_escape_keeps_the_session",
    "studio_shell::failure_dialog_tests::fresh_explicit_failure_action_is_the_only_exit_and_is_spent_before_return",
    "studio_shell::failure_dialog_tests::a_held_enter_cannot_cross_into_the_modal_and_fresh_enter_keeps_the_window",
)
STUDIO_SHELL_UNIX_CASES = (
    "studio_shell::launch::tests::import_and_gallery_have_distinct_accessible_labels",
    "studio_shell::launch::tests::launch_requires_the_current_workspace_and_no_session",
    "studio_shell::launch::tests::unclaimed_and_replaced_folders_never_receive_a_session",
    "studio_shell::launch::tests::explicit_paths_are_read_only_until_private_session_reservation",
    "studio_shell::developer::tests::private_fixture_never_adopts_an_existing_store",
    "studio_shell::settings_tests::unknown_selection_is_adopted_only_by_explicit_save",
    "studio_shell::settings_tests::save_theme_follows_its_identity_when_the_previous_index_changes_meaning",
    "studio_shell::settings_tests::explicit_fields_survive_reload_and_malformed_files_are_not_repaired",
)
# The worker cases run with the adapter. Their editable GPU counterparts remain opt-in.
LAYER_WORKER_CASES = (
    "layer_controller::worker_tests::actual_worker_sibling_move_redeems_original_direction_and_requires_fresh_selection_snapshot",
    "layer_controller::worker_tests::actual_worker_opacity_step_keeps_selected_row_and_retires_old_owner_even_at_same_stamp",
    "layer_controller::worker_tests::actual_worker_clip_unclip_locked_paint_refuses_stale_owner_and_base_or_mask",
    "layer_controller::worker_tests::actual_worker_group_hidden_child_toggle_preserves_own_visibility_and_exact_owner",
    "layer_controller::worker_tests::actual_worker_add_mask_preserves_original_paint_and_refuses_duplicate_or_stale_owner",
)
LAYER_DEVICE_CASES = (
    "layer_controller::worker_tests::actual_native_worker_sibling_move_is_one_history_step_with_retained_selection",
    "layer_controller::worker_tests::actual_native_worker_opacity_step_is_one_history_step_on_original_selected_row",
    "layer_controller::worker_tests::actual_native_worker_clip_and_unclip_each_own_one_history_step",
    "layer_controller::worker_tests::actual_native_worker_group_visibility_changes_each_own_one_history_step",
    "layer_controller::worker_tests::actual_native_worker_add_mask_and_reselect_paint_own_two_exact_history_steps",
)
# This panel test requires an editable GPU canvas during the ordinary native run.
SIBLING_HISTORY = "layers_panel::actual_sibling_move_has_one_native_history_step"
# Document contracts are library tests. The two reviewed Gallery cases also require Unix.
DOCUMENT_CASES = (
    "document_worker::paint_requires_a_live_stage_and_both_settled_hosts",
    "document_worker::an_open_selection_is_insufficient_to_enable_automatic_options",
    "document_worker::queue::tests::stalled_consumer_keeps_credit_and_barrier_is_reserved",
    "document_worker::queue::tests::cancellation_claims_only_unstarted_work_and_returns_exact_payload",
    "document_worker::queue::tests::exclusive_cancellation_and_failure_stay_sealed_through_the_unread_reply",
    "document_worker::queue::tests::review_rotates_generation_and_rejects_forged_or_duplicate_reply",
    "document_worker::queue::tests::stop_seals_until_acknowledged_and_epoch_is_not_recycled",
    "document_worker::queue::tests::input_cannot_overtake_an_unread_receipt_and_frames_stay_single_flight",
    "document_worker::queue::tests::cancelled_stop_does_not_terminate_the_owner",
    "document_worker::queue::tests::drop_cancels_unclaimed_requests_without_joining_the_waiting_worker",
    "document_worker::queue::tests::limits_are_checked_before_allocation_and_sequence_cannot_wrap",
    "document_worker::document_tests::resumed_owner_rejects_obsolete_history_before_spending_a_fresh_ticket",
    "document_worker::document_tests::history_refuses_a_lost_action_host_before_querying_or_moving_history",
    "document_worker::document_tests::layers_are_issued_on_the_owner_and_one_request_spends_the_view",
    "document_worker::document_tests::queued_input_revokes_layer_tickets_even_when_no_pixel_changed",
    "document_worker::document_tests::stop_cannot_discard_and_cancelled_review_keeps_the_exact_session",
    "document_worker::document_tests::refusal_preserves_input_and_bad_replacement_preserves_review",
    "document_session::tests::desktop_lease_is_exclusive_and_non_truncating",
    "document_session::tests::cancellation_drains_before_review_and_rejects_old_timers",
    "document_session::tests::replacement_requires_fresh_consent_and_preserves_old_session_on_failure",
    "document_session::tests::real_gallery_save_as_reopen_and_checked_close",
    "document_session::tests::stale_gallery_request_and_failed_reservation_never_rebind",
    "document_session::tests::lost_host_at_history_claim_preserves_guide_and_stamp_in_both_directions",
    "document_session::tests::guide_history_is_owned_by_the_current_core_editor",
    "document_session::tests::brush_studio_owns_the_session_until_explicit_end",
    "document_session::tests::view_study_keeps_request_suspension_and_colour_eligibility_distinct",
    "document_session::tests::view_study_foreign_or_unmounted_refusals_preserve_legacy_grey",
    "document_session::tests::settled_studio_work_does_not_attest_deselect_lifecycle",
    "document_session::tests::deselect_rejects_foreign_sources_and_an_unbound_canvas",
    "document_session::tests::handoff_refuses_each_independent_busy_reason",
    "document_session::tests::package_admission_preserves_native_paths_and_exact_choice",
    "document_session::tests::cancelled_package_and_failed_import_retain_the_active_document",
    "document_session::tests::material_claim_requires_the_original_target_and_exact_change",
    "document_session::direct_clear_needs_explicit_closure_and_no_installed_tool",
)
DOCUMENT_DEVICE_CASES = (
    "document_worker::document_tests::active_material_flags_use_one_bound_review_and_real_history",
    "document_worker::document_tests::mounted_paint_studies_expire_on_input_and_detach",
    "document_session::tests::view_study_normal_clears_legacy_grey_and_lost_readback_spends_review",
    "document_session::tests::deselect_spends_the_review_once_and_keeps_uncertain_writes_terminal",
    "document_session::tests::material_preclaim_loses_actual_studio_owner_with_live_renderer",
)
DOCUMENT_GALLERY_OPEN = "document_worker::document_tests::reviewed_gallery_open_replaces_only_the_clean_retired_owner"
DOCUMENT_STUDY_SCENE = "document_worker::scene::study_scene_requires_the_exact_paint_and_acknowledgement"
DOCUMENT_GALLERY_DEVICE = "document_worker::document_tests::reviewed_gallery_replacement_waits_for_staging_and_worker_credit"
VIEWPORT_RUNTIME_CASES = (
    "viewport_runtime::tests::only_the_latest_deadline_or_a_single_progress_retry_can_fire",
    "viewport_runtime::tests::retirement_waits_for_the_exact_reply_and_does_not_republish_without_credit",
    "viewport_runtime::tests::coalesced_wake_retains_front_and_rejects_late_or_failed_replacements",
)
VIEWPORT_DEVICE = "viewport_runtime::worker_tests::owner_to_native_viewport"
GALLERY_PREVIEW = "gallery_view::tests::completed_preview_cannot_follow_a_reordered_or_restored_browse_row"
GALLERY_RECENT = "gallery_view::tests::recent_sort_keeps_saved_ties_selection_and_preview_identity"
GALLERY_PAGING = "gallery_view::tests::paging_releases_ready_rows_and_reads_each_thumbnail_again"
# The chooser exercises the shared header even without a connected Gallery.
GALLERY_FOCUS = (
    "native_focus::connected_focus_contract::gallery_header_chooser_cancel_and_back_restore_before_a_fresh_editor_owner"
)
# Only the two shared-button session tests require the native viewport.
SCIENCE_STUDIO_CASES = (
    "science_studio::evidence::tests::every_split_partitions_an_odd_or_even_extent_exactly_once",
    "science_studio::evidence::tests::no_partial_comparison_when_one_side_is_absent",
    "science_studio::evidence::tests::display_receipt_keeps_encoding_and_origin_through_centre_crop",
    "science_studio::evidence::tests::atlas_context_keeps_the_exact_row_and_a_real_missing_opposite",
    "science_studio::evidence::tests::receipt_samples_exact_550_nm_slot_order_and_excludes_binder",
    "science_studio::evidence::tests::same_number_never_reopens_an_unrelated_inspector",
    "science_studio::palette_tests::absent_age_book_is_distinct_from_a_retained_zero_clock",
    "science_studio::palette_tests::palette_admission_excludes_flat_canvas_and_mismatched_routes",
    "science_studio::palette_tests::palette_options_keep_the_reviewed_side_and_ground",
    "science_studio::reading_tests::black_means_are_undefined_but_rounded_black_can_have_defined_contrast",
    "science_studio::reading_tests::disconnected_samples_and_opaque_backing_keep_different_weights",
    "science_studio::reading_tests::backing_only_requires_zero_stock_in_every_actual_pigment_slot",
    "science_studio::session_tests::regional_press_readback_does_not_claim_a_verified_proof",
    "science_studio::session_tests::shadow_stays_with_the_staged_row_and_original_issue",
    "science_studio::session_tests::only_the_matching_host_can_acknowledge_a_request",
    "science_studio::session_tests::reference_replacement_between_click_and_capture_refuses_the_old_request",
)
SCIENCE_VIEWPORT_CASES = (
    "science_studio::session_tests::reference_widgets_are_shared_buttons_without_worker_requests",
    "science_studio::session_tests::context_choices_need_a_local_staged_chip_and_never_request_samples",
)
SCIENCE_TARGETS = {
    "science_panel_custody_contract": Suite(
        True,
        required_passes=(
            "foreign_staged_atlas_cannot_be_published_as_active_document_source",
            "current_profile_layer_and_brush_are_required_before_republish_or_fresh_open",
            "stale_colour_source_invalidates_pending_region_request_without_touching_reference_or_brush",
            "inspector_replacement_revokes_same_session_same_counter_publication_without_mock_device_loss",
            "unshown_real_core_has_no_spectral_cell_or_material_activation_evidence",
        ),
        required_ignored=(
            "prepared_spectral_source_blocks_legacy_modes_but_does_not_supply_a_captured_cell",
        ),
    ),
    "science_parity_contract": Suite(True, required_passes=(
        "numerical::exact_atlas_source_hash_and_all_raw_rows_round_trip_without_invented_chips",
        "numerical::gamut_flags_lower_chroma_and_target_vs_display_reference_are_exact",
        "numerical::discrete_harmony_and_distinct_layer_context_leave_atlas_and_reference_identity_unchanged",
        "numerical::public_display_cam16_matches_independent_vectors_and_preserves_condition_semantics",
        "numerical::published_ciede2000_pairs_and_object_measurement_condition_custody",
        "numerical::actual_canvas_study_math_coverage_alpha_rank_and_immutable_source",
        "numerical::unsupported_profile_invalid_numeric_roi_alpha_and_length_refuse_without_mutation",
        "full_core_session::actual_signature_and_builtin_canvas_reference_profile_and_brush_custody",
        "full_core_session::actual_reference_proxy_palette_reads_refuse_tampering_foreign_and_stale_identity",
    )),
}
# All other integration targets, the library and the binary are always required.
CORE_ONLY = {
    "colour_pipeline_contract", "core_adapter_contract", "document_io_contract",
    "layer_history_contract", "material_parity_contract", *SCIENCE_TARGETS,
}
# Each native target records its Unix restriction and the open-gate expectations.
NATIVE_FIXTURES = {
    "direct_selection_contract": (
        False, Suite(False, "closed_tool_deselect_has_one_undo_step_and_preserves_exact_layer_bytes")),
    "failed_bind_close_contract": (
        True, Suite(False, "failed_canvas_close_refuses_twice_and_retains_the_same_session")),
    "native_material_gallery_contract": (
        True, Suite(True, "native_aged_material_history_survives_gallery_reopen_but_not_compatible_copy",
                    "native_pixel_witness_pads_only_clear_right_and_bottom")),
    "paint_study_receipt_contract": (
        True, Suite(False, "cross_panel_same_stamp_and_turn_cannot_deliver_a_previous_client_receipt")),
}


def suite_plan(mode, unix, linux=False):
    features = set() if mode == "default" else set(mode.split(","))
    require(features <= FEATURE_EDGES.keys(), f"unknown features in {mode}")
    native = "native-viewport" in features
    core = native or "core-adapter" in features
    xi2_host = linux and {"x11-tablet", "gpui-input"} <= features
    targets = {p.relative_to(PORT).as_posix() for p in integration_sources()}
    require(targets, "no integration test sources")
    plan = dict.fromkeys(targets | {"src/lib.rs", "src/main.rs"}, REQUIRED)
    lib_passes, lib_ignored, lib_closed = [], [], []
    for enabled, expected, names in (
        (core, lib_passes, DOCUMENT_CASES),
        (core and unix, lib_passes, (DOCUMENT_GALLERY_OPEN,)),
        (native, lib_passes, (DOCUMENT_STUDY_SCENE,)),
        (native, lib_ignored, DOCUMENT_DEVICE_CASES),
        (native and unix, lib_ignored, (DOCUMENT_GALLERY_DEVICE,)),
        (native, lib_passes, VIEWPORT_RUNTIME_CASES),
        (native, lib_ignored, (VIEWPORT_DEVICE,)),
        (core and unix, lib_passes, (GALLERY_PREVIEW, GALLERY_RECENT, GALLERY_PAGING)),
        (unix, lib_passes, (GALLERY_FOCUS,)),
        (True, lib_passes, XI2_MODEL_CASES),
        (xi2_host, lib_passes, XI2_HOST_CASES),
        (xi2_host and core, lib_passes, XI2_HOST_CORE_CASES),
        (core, lib_passes, SCIENCE_STUDIO_CASES),
        (native, lib_passes, SCIENCE_VIEWPORT_CASES),
    ):
        (expected if enabled else lib_closed).extend(names)
    plan["src/lib.rs"] = Suite(
        True,
        required_passes=FOCUS_MODEL_CASES + STUDIO_SHELL_CASES
        + (STUDIO_SHELL_UNIX_CASES if unix else ()) + (LAYER_WORKER_CASES if core else ())
        + ((SIBLING_HISTORY,) if native else ()) + tuple(lib_passes),
        required_ignored=(LAYER_DEVICE_CASES if native else ()) + tuple(lib_ignored),
        closed_cases=(() if core else LAYER_WORKER_CASES)
        + (() if native else (*LAYER_DEVICE_CASES, SIBLING_HISTORY)) + tuple(lib_closed),
    )
    plan["src/main.rs"] = Suite(True, required_passes=(
        "launch_options_tests::dedicated_settings_and_new_fixture_keep_distinct_launch_ownership",
    ) + (("native::session::gallery_handoff::opened_worker_transfers_with_or_without_an_unread_retirement",)
         if native and unix and linux else ()))
    workspace = "tests/workspace_integration_contract.rs"
    require(workspace in targets, f"missing workspace target {workspace}")
    plan[workspace] = Suite(True, required_passes=(
        "reset_collapsed_studio_sizes_preserves_other_presets_and_reconciles_focus",
    ))
    pen = "tests/pen_history_contract.rs"
    require(pen in targets, f"missing pen target {pen}")
    editable = ("editable_gpu::editable_pen_pressure_tilt_eraser_and_one_undo_per_press",)
    plan[pen] = Suite(True, required_ignored=editable if native else (), closed_cases=() if native else editable)
    for name in CORE_ONLY:
        path = f"tests/{name}.rs"
        require(path in targets, f"missing adapter target {path}")
        plan[path] = SCIENCE_TARGETS.get(name, REQUIRED) if core else GATED
    for name, (unix_only, fixture) in NATIVE_FIXTURES.items():
        path = f"tests/{name}.rs"
        require(path in targets, f"missing opt-in target {path}")
        plan[path] = fixture if native and (unix or not unix_only) else GATED
    return plan


def verify_report(text, plan):
    """Check the merged, uncolored Cargo and libtest output for one ordinary run."""
    pending = dict(plan)
    current = None
    total = None
    passed, ignored = set(), set()
    for line in text.splitlines():
        header = re.fullmatch(r"\s*Running (?:unittests )?((?:tests|src)/.+\.rs) \(.+\)", line.replace("\\", "/"))
        if header:
            require(current is None, f"missing summary for {current}")
            current = header[1]
            require(current in pending, f"unexpected or duplicate target {current}")
            total = None
            passed.clear()
            ignored.clear()
            continue
        start = re.fullmatch(r"running (\d+) tests?", line)
        if start:
            require(current is not None and total is None, "unexpected test count")
            total = int(start[1])
            continue
        case = re.fullmatch(r"test (\S+)( - should panic)? \.\.\. (ok|ignored)(?:, .*)?", line)
        if case:
            require(current is not None, "test outside a target")
            name, panic, result = case.groups()
            require(name not in passed and name not in ignored, f"duplicate test in {current}: {name}")
            if panic and result == "ok":
                rule = pending[current]
                require(name != rule.named_pass and name not in rule.required_passes,
                        f"{current}: expected panic cannot satisfy ordinary pass {name}")
            (passed if result == "ok" else ignored).add(name)
        elif line.startswith("test result:"):
            require(current is not None, "unexpected test summary")
            counts = re.fullmatch(
                r"test result: ok\. (\d+) passed; 0 failed; (\d+) ignored; 0 measured; 0 filtered out;.*", line)
            require(counts and total == len(passed) + len(ignored)
                    and (int(counts[1]), int(counts[2])) == (len(passed), len(ignored)),
                    f"{current}: failed, filtered or inconsistent summary: {line}")
            expected = pending.pop(current)
            unexpected = set(expected.closed_cases) & (passed | ignored)
            require(not unexpected, f"{current}: cases behind closed gates {sorted(unexpected)}")
            missing_ignored = set(expected.required_ignored) - ignored
            require(not missing_ignored, f"{current}: missing pending cases {sorted(missing_ignored)}")
            if expected.require_pass:
                require(passed, f"{current}: no ordinary tests passed")
                if expected.named_pass:
                    require(expected.named_pass in passed, f"{current}: missing pass {expected.named_pass}")
                missing = set(expected.required_passes) - passed
                require(not missing, f"{current}: missing required passes {sorted(missing)}")
            else:
                require(not passed, f"{current}: unexpected ordinary cases")
            if expected.deferred:
                require(ignored == {expected.deferred}, f"{current}: expected ignored fixture {expected.deferred}")
                status = f"opt-in pending: {expected.deferred}"
            elif expected == GATED:
                require(not ignored, f"{current}: unexpected ignored cases behind a closed gate")
                status = "gated"
            else:
                status = "required"
            print(current, f"passed={len(passed)} ignored={len(ignored)}", status)
            current = None
    require(not pending, f"missing target results: {sorted(pending)}")


def verify_link(mode, records, metadata):
    """Require the application binary itself, independently of libtest harnesses."""
    require(Path(metadata["workspace_root"]).resolve() == PORT, "unexpected link workspace")
    package, = metadata["packages"]
    require(package["name"] == PACKAGE and metadata["workspace_members"] == [package["id"]]
            and Path(package["manifest_path"]) == PORT / "Cargo.toml", "unexpected link package")
    target, = [t for t in package["targets"] if t["name"] == PACKAGE and t["kind"] == ["bin"]
               and Path(t["src_path"]) == PORT / "src/main.rs"]
    finished = [r for r in records if r["reason"] == "build-finished"]
    require(len(finished) == 1 and finished[0] is records[-1] and finished[0]["success"] is True,
            "missing or failed Cargo build completion")
    matches = [r for r in records if r["reason"] == "compiler-artifact" and r["target"] == target
               and r["package_id"] == package["id"] and r["manifest_path"] == package["manifest_path"]
               and r["profile"]["test"] is False]
    require(len(matches) == 1, f"expected one linked application, found {len(matches)}")
    artifact = matches[0]
    requested = [] if mode == "default" else mode.split(",")
    require(set(requested) <= FEATURE_EDGES.keys()
            and set(artifact["features"]) == enabled_features(requested), "wrong application features")
    path = artifact["executable"]
    require(path and path in artifact["filenames"], "no linked executable")
    binary = Path(path)
    require(binary.is_absolute() and binary.is_file() and os.access(binary, os.X_OK)
            and binary.resolve().is_relative_to(Path(metadata["target_directory"]).resolve()),
            "invalid linked executable")
    with binary.open("rb") as f:
        print("Linked", mode, binary, "SHA-256", hashlib.file_digest(f, "sha256").hexdigest())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("preflight", "graph", "link", "report"))
    parser.add_argument("report", nargs="*", metavar="ARG")
    args = parser.parse_args()
    if args.mode == "link":
        if len(args.report) != 2:
            parser.error("link requires MODE and a Cargo JSON stream")
        mode, log = args.report
        data = json.loads(run(["cargo", "metadata", "--frozen", "--no-deps", "--format-version", "1"]))
        records = [json.loads(line) for line in Path(log).read_text(encoding="utf-8").splitlines()]
        verify_link(mode, records, data)
        return
    if args.mode == "report":
        if len(args.report) != 2:
            parser.error("report requires MODE and a combined Cargo log")
        mode, log = args.report
        cfg = run(["rustc", "--print", "cfg"]).splitlines()
        verify_report(Path(log).read_text(encoding="utf-8"), suite_plan(mode, "unix" in cfg, 'target_os="linux"' in cfg))
        return
    if args.report:
        parser.error("unexpected arguments")
    rust = run(["rustc", "-Vv"])
    print(rust.strip(), run(["cargo", "-V"]).strip(), sep="\n")
    host = next(line.removeprefix("host: ") for line in rust.splitlines() if line.startswith("host: "))
    pin = tomllib.loads((PORT / "rust-toolchain.toml").read_text(encoding="utf-8"))["toolchain"]
    require(pin["channel"] == "1.100.0" and {"clippy", "rustfmt"} <= set(pin["components"]),
            "unexpected GPUI toolchain or missing qualification components")
    release = next(line.split()[1] for line in rust.splitlines() if line.startswith("release: "))
    require(tuple(map(int, release.split(".")[:2])) >= (1, 100), "GPUI requires Rust 1.100+")
    manifest = str(PORT / "Cargo.toml")
    lock = get_lock()
    cfg = set(run(["rustc", "--print", "cfg", "--target", host]).splitlines())
    cases = [(), ("core-adapter",)]
    if args.mode == "graph":
        cases += [("native-viewport",), ("gpui-input",), ("wayland-tablet",),
                  ("native-window-handle",), ("x11-tablet",),
                  ("gpui-input", "wayland-tablet", "x11-tablet"),
                  ("native-viewport", "gpui-input", "wayland-tablet"),
                  ("native-viewport", "gpui-input", "wayland-tablet", "x11-tablet")]
    for requested in cases:
        command = ["cargo", "metadata", "--manifest-path", manifest, "--frozen", "--format-version", "1"]
        command += ["--filter-platform", host] if args.mode == "graph" else ["--no-deps"]
        if requested:
            command += ["--features", ",".join(requested)]
        data = json.loads(run(command))
        packages = inspect_port(data, lock)
        if args.mode == "graph":
            inspect_graph(data, packages, requested, host, cfg)
    if args.mode == "preflight":
        fmt = ["cargo", "fmt", "--manifest-path", manifest, "--package", PACKAGE, "--", "--check"]
        print("+", *fmt, flush=True)
        subprocess.run(fmt, cwd=PORT, check=True)
        print("Manifest and formatting passed. Dependency closure and native behavior are untested.")
    else:
        print("Offline host graphs resolved. Compile, link and native behavior are untested.")


if __name__ == "__main__":
    try:
        main()
    except (KeyError, OSError, StopIteration, ValueError, subprocess.CalledProcessError) as exc:
        print(f"GPUI qualification failed: {exc}", file=sys.stderr)
        sys.exit(1)
