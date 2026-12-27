# Menrva local Flatpak qualification

This first private qualification recipe uses the official Freedesktop 25.08
runtime and SDK. It admits a checksum-verified native release archive, not a
new download from within the build. One modern desktop entry, icon identity,
AppStream component, legacy artwork MIME and exact release binary are installed.
Native qualification verifies the exact exported and installed app ref/commit
against the selected architecture and branch, and records the matching
Freedesktop runtime and SDK refs/commits. Runtime tests explicitly launch the
admitted app and Platform commits instead of an unqualified current app.

The manifest requests GPU render nodes, Wayland/fallback X11, shared IPC for
X11, sound and network for the existing plugin catalogue. It requests no
blanket host or home filesystem, or unrestricted session/system bus. File
access must be checked through the actual portal and application file chooser.
The core app's native Gallery uses its private XDG data. Migration is not
automatic.

The prebuilt WebKitGTK 4.1 adapter is intentionally **not installed** into this
baseline recipe: the matching runtime ABI has not been qualified. The existing
application fallback must honestly report that feature as unavailable. PDF,
video, feedback sound and external plugin helper tools also require actual
runtime closure checks; this is not yet a full-feature release.

Official references: [sandbox permissions](https://docs.flatpak.org/en/latest/sandbox-permissions.html),
[manifest](https://docs.flatpak.org/en/latest/manifests.html),
[identity and AppStream](https://docs.flatpak.org/en/latest/conventions.html),
[25.08 first build](https://docs.flatpak.org/en/latest/first-build.html).
No Flathub submission or remote publication. Only run install/remove tests in
a disposable native runner.
