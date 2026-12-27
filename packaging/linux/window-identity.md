# Native desktop identity qualification

The locked winit Wayland backend forwards the general name to
`xdg_toplevel.set_app_id`. Both Wayland and X11 builders share this name, so
the explicit, bounded package-selector mapping sets matching values in both.
Legacy native DEB and unqualified command-line launch retain the previous
identity. The AppImage registration and modern package entries have distinct
launcher IDs and matching StartupWMClass. Strict unsigned Snap retains snapd's
normal generated launcher ID, without claiming a store assertion.

The temporary GLib launcher fixture verifies the portable StartupWMClass and
the actual AppRun child environment. The full compositor/wire identity remains
unqualified on this machine. In a disposable native Wayland session with
actual package and AppImage installed, launch from each actual launcher with
`WAYLAND_DEBUG=client`, then confirm the emitted `set_app_id` values are
distinct and match the registered desktop basename. Test each launch alone
and both present, then check the actual dock grouping. In an X11 test session,
inspect actual WM_CLASS using xprop and require the registered class matches.
Do not infer compositor grouping from a source string or a successful GLib
file launch alone.
