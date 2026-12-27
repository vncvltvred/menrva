# Menrva AppImage registration identity

New AppImage launches register the distinct
`hex.vncvltvred.menrva-appimage.desktop` user entry instead of writing
`procraft.desktop`, which may belong to a native package or an earlier
portable install. The portable registration includes an explicit ownership
marker; unknown files and symlinks at that new path are left untouched.

Existing legacy registrations, chosen MIME defaults and system desktop files
are never removed or rewritten. A user with an obsolete old AppImage launcher
may still see it until they choose to remove that specific entry. No automatic
legacy cleanup guesses another file's ownership or rewrites associations.

The temporary XDG test uses the real GLib desktop parser and launcher, exact
file arguments, repeat-idempotent registration, unchanged default association,
old desktop content and foreign modern-entry controls.
