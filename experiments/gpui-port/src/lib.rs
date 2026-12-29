//! Toolkit-independent contracts for the experimental native viewport.

pub mod viewport;

pub mod staging;

pub mod input_bridge;

pub mod dispatch;

#[cfg(feature = "core-adapter")]
pub mod canvas_adapter;

#[cfg(feature = "core-adapter")]
pub mod app_actions;

pub mod command_palette_model;

pub mod layout;

pub mod workspace_prefs;

pub mod layers_panel;

pub mod focus_accessibility;

pub mod parity_contract;

pub mod workspace_controls;

pub mod panel_chrome;

pub mod shortcut_binding;

pub mod frame_publisher;

pub mod model_layers_panel;

pub mod studio_status;

pub mod native_input;

pub mod parity_fixtures;

pub mod native_focus;

pub mod studio_toolbar;

pub mod platform_services;

#[cfg(feature = "core-adapter")]
pub mod document_session;

pub mod layer_inspector_view;

pub mod command_palette_view;

pub mod studio_theme;

pub mod workspace_splitter;

#[cfg(feature = "core-adapter")]
pub mod colour_panel;

#[cfg(feature = "core-adapter")]
pub mod brush_panel;

#[cfg(feature = "core-adapter")]
#[path = "colour_panel/controls.rs"]
pub mod paint_controls;

pub mod layer_property_editor;

pub mod studio_menu;

#[cfg(feature = "native-viewport")]
pub mod native_viewport;

#[cfg(all(feature = "core-adapter", unix))]
pub mod gallery_model;

#[cfg(all(feature = "core-adapter", unix))]
pub mod gallery_view;

pub mod search_editor;

#[cfg(feature = "core-adapter")]
pub mod document_worker;

pub mod dock_panel_host;

pub mod decision_dialog;

pub mod layer_reorder_view;

pub mod plugin_inspector_view;

#[cfg(feature = "native-viewport")]
pub mod viewport_runtime;

#[cfg(feature = "core-adapter")]
pub mod science_studio;

#[cfg(all(target_os = "linux", feature = "core-adapter"))]
pub mod gallery_finder;

#[cfg(feature = "core-adapter")]
pub mod plugin_command_admission;

#[cfg(feature = "core-adapter")]
pub mod studio_action_host;

pub mod selection_tool_view;

pub mod workspace_pointer_owner;

#[cfg(feature = "core-adapter")]
pub mod gallery_open_bridge;

pub mod panel_focus_contribution;

pub mod selection_tool_focus;

pub mod layer_focus_bridge;

#[cfg(feature = "core-adapter")]
pub mod paint_study_worker;

#[cfg(feature = "core-adapter")]
pub mod layer_controller;

pub mod workspace_pointer_bridge;

pub mod mounted_panel_focus;

#[cfg(all(feature = "core-adapter", target_os = "linux"))]
pub mod gallery_owner;

#[cfg(feature = "core-adapter")]
pub mod view_study_reference;

/// Renderer-free navigation and launch model shared by the application and contracts.
pub mod studio_shell;
