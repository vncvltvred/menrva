# Menrva application identities and plugin compatibility

Installed application identifiers and native source namespaces now follow the
Menrva product identity. Full Android, iPad and macOS use
hex.vncvltvred.menrva; Mini on Android and iPhone uses
hex.vncvltvred.menrva.mini. Native Kotlin bindings are
hex.vncvltvred.menrva.core; both Android editions use the same
hex.vncvltvred.menrva.canvas.NativeWindows JNI owner.

This is an **application identity change**, not a migration of private
app storage. The platform can treat Menrva and an old ProCraft installation
as separate applications. It must not attempt to read the other app's
sandbox, copy another app's security bookmarks, restore old signing
entitlements, or silently take permission to access user files. Before
uninstalling the old app, export the artwork, palettes, brushes, and other
data the old app already allows to be exported, and import these into
Menrva with its ordinary user-mediated import actions. Old app-local settings
and folder grants may need to be set anew. Old file extension/mime identifiers
and stored artwork format remain compatible; new platform UTI identifiers
also explicitly admit their legacy types.

## Do not change these persisted or wire identities

- The shared plugin host app selector is procraft. The human-facing
  application name is Menrva. Version 1's compat.procraft,
  "procraft" imported module and procraft_* hook exports remain supported.
- Version 2's procraft@1 and neutral craft@1 import families and
  corresponding exports remain the same. Old manifests' apps.procraft
  remain eligible. A new public Rust source alias may use menrva-plugin,
  but that is not a new package or manifest/ABI identity.
- Built-in identifiers such as io.github.artcraftandroid.krita-brushes
  are the upstream extension's own identities, not Android application
  IDs. Their saved controls, plugin layer/brush kinds, storage folders,
  palette and texture references, and the existing binary archives must
  retain those IDs. They are not relabelled wholesale to this fork's
  reverse-DNS namespace.
- Existing .procraft artwork, .procraft-plugin/.craft-plugin archives,
  historical compatibility fixtures and attribution retain their original
  names and meaning. A URI grant belongs to the installed provider's
  actual authority; the new app issues its own provider grants. An old
  content:// link is not rewritten to pretend permission is still valid.
- menrva://recent is the new installed app's recent-artwork URL. The
  old procraft://recent may still be recognised by the new app as a URL
  alias, but if both apps claim it, the OS may select either. It never
  grants access to the old app's private artwork.

## Qualification

Run the repository's android_native_namespace_and_ids_are_a_single_contract
test alongside the existing every_build_logs_the_same_lines test, plus
new_android_application_ids_keep_private_paths_redacted and
installed_package_identity_does_not_change_driver_crash_classification.
The latter use historical and synthetic package strings, not new device
crash evidence.

After the ordinary APK identity/inventory gate, run
python3 packaging/android-native-symbols.py DIST [--readelf PATH].
The gate reads the actual packaged stripped ELF's dynamic exports,
requires both new JNI methods and refuses stale names. On real Full and
Mini Android devices, install the fresh package, open an actual artwork,
acquire/attach/release a surface, and verify painting, plugin restricted
mode/import consent, and that generated bindings and R8 release classes
resolve. A successful static source test or synthetic readelf fixture
alone is not a platform build or runtime proof.

On iPad, iPhone and macOS, verify the new bundle identifier and the old
and new document-type registrations on the actual built Info.plist.
Open known-good legacy artwork, plugin, palette and brush files via
the actual native document chooser/open-in UI; verify a fresh install
does not claim filesystem access to the old app's private storage.
