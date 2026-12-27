# Menrva AppImage registration identity

New AppImage launches register the distinct
`hex.vncvltvred.menrva-appimage.desktop` user entry instead of writing
`procraft.desktop`, which may belong to a native package or an earlier
portable install. The portable registration includes an explicit ownership
marker; unknown files and symlinks at that new path are left untouched.

The MIME definition and both icon names are shared user-data paths without
an ownership marker. Each is installed only when absent, independently of
its siblings: existing regular files, symlinks (including dangling links)
and directories stay untouched even when the portable menu belongs to
Menrva. A completed new asset is linked into its absent name without
replacement; unsupported publication leaves it missing rather than
overwriting a user file. Previous unmarked assets, including old AppImage
icons, are not automatically replaced. The MIME cache is refreshed for a
newly installed or byte-identical regular definition, never on the
assumption that a custom file or symlink belongs to this app.

Existing legacy registrations, chosen MIME defaults and system desktop files
are never removed or rewritten. A user with an obsolete old AppImage launcher
may still see it until they choose to remove that specific entry. No automatic
legacy cleanup guesses another file's ownership or rewrites associations.

The temporary XDG test uses the real GLib desktop parser and launcher, exact
file arguments, repeat-idempotent registration, unchanged default association,
old desktop content and foreign modern-entry controls. It also exercises
preserved independent custom and linked asset paths, missing sibling
installation, a late occupant, failed publication, and direct launching
when auxiliary registration cannot finish.
