# Android app identity migration

Android Full (Menrva) uses `hex.vncvltvred.menrva` and Mini uses
`hex.vncvltvred.menrva.mini`. These are new installed identities, not an
in-place update of the former ProCraft packages. The new Gradle flavor is
`mini`; it produces `assembleMiniRelease` and `app-mini-release.apk`.

Before installing, keep the prior app installed and export representative
native artworks, custom brush libraries and palettes using the app's Share
commands. Copy any original font, profile, plugin and other imported source
files to a separate backup. Import into the new edition and verify editability,
layers, time-lapse and 3D source materials as appropriate. Preferences, gallery
arrangement, retained previous revisions, permissions and other private state
may need separate recreation; the migration does not transfer or remove the
old app's private storage. Native `.procraft` artwork and plugin formats remain
recognized. Do not delete the original app or backup before checking results.

The release uses the new installed IDs and validates the packaged manifest and
native JNI export symbols, with distinct Full/Mini artifact names. Existing
signed distribution identities do not become the new apps automatically.
Verify both packages on their supported Android hardware; Linux source and
synthetic checks do not prove device behavior or release signing.
