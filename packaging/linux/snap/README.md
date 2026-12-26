# Private Menrva Snap qualification

Core24 strict confinement, native x86_64 or aarch64 release archive, admitted by
the same literal checksum and architecture parser as RPM, Arch and Flatpak.
No Snap Store registration or publication. The private unsigned snap uses the
normal snapd launcher naming rather than claiming an unmangled desktop ID,
which can require a store assertion. Artwork remains in the snap's private
revision-independent XDG data; the home interface permits the ordinary
non-hidden home files needed for painting import/export. No removable-media,
classic confinement, privileged system access or automatic migration.

This baseline stages common native window/GPU libraries and PDF/video helper
packages. The WebKitGTK native adapter and actual GPU driver, portal,
stylus and helper runtime behavior remain unqualified. Do not interpret native
version/ELF smoke tests as a complete application test.

Official references: [strict confinement](https://snapcraft.io/docs/explanation/security/snap-confinement/),
[desktop interface](https://snapcraft.io/docs/reference/interfaces/desktop-interface/),
[home interface](https://snapcraft.io/docs/home-interface/),
[environment](https://snapcraft.io/docs/reference/development/environment-variables/).
Native install/removal must be performed only in a disposable runner.
