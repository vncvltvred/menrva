# Menrva plugin SDK

The public Menrva SDK name is available as the Rust dependency alias
`menrva-plugin` (imported as `menrva_plugin`). It is the same shared,
vendored `procraft-plugin` package, used under an alias. Existing ProCraft
and Craft plugins and native API clients remain compatible.

## Start a plugin

Copy the template under `sdk/template` to a project of your own, rename
its package and choose a globally unique manifest ID. The template uses:

```toml
[dependencies]
menrva-plugin = { package = "procraft-plugin", path = "../procraft-plugin" }
```

Adjust the path to point to the actual SDK checkout. An existing project
may continue using `procraft-plugin` and `procraft_plugin` without changing
its dependency, source or binary.

```rust
use menrva_plugin::{commands, ui, Plugin, Result};
use menrva_plugin::serde_json::Value;

#[derive(Default)]
struct Hello;

impl Plugin for Hello {
    fn start(&mut self) -> Result<()> {
        commands::register("hello", "Say hello")?;
        ui::menu_item("hello", "Say hello", "hello", ui::Place::Card)?;
        Ok(())
    }

    fn command(&mut self, name: &str, _args: Value) {
        if name == "hello" {
            let _ = ui::notice("Hello from your plugin");
        }
    }
}

menrva_plugin::export!(Hello);
```

Use the existing packer to build the plugin when the WebAssembly Rust
target is installed:

```sh
python tools/pack_plugin_v2.py sdk/template --out target/menrva-plugins
```

Import the file emitted by the packer in the Plugins page and review its
trust/permissions. Existing `.procraft-plugin` and neutral
`.craft-plugin` archives remain supported. A locally branded filename
does not change the package format or make a new wire API; for the
existing shared plugin registry, publish a supported canonical archive.

The Hello panel example under `sdk/examples/hello-panel` shows a real
command, panel, settings and event handler. Its original author and
upstream repository in the example manifest are retained.

## Compatibility is not a branding choice

- Version 1 modules still import `procraft` and export `procraft_*`
  symbols, with `craft-extension.json` and `compat.procraft`.
- Version 2 still uses `manifest.json`, API 1, and `procraft@1` (or the
  shared `craft@1` interface). Their existing export families and
  signatures are unchanged.
- Keep the manifest ID, controls/settings keys, compatibility flags,
  author, and storage paths when updating an installed plugin. The
  app/registry compatibility ID is still `procraft`, not `menrva`.
- The shared SDK and host are vendored. Do not edit the vendor receipt
  or repackage old compatibility fixtures as part of this rebrand.
  Actual changes to the shared interface require the upstream
  compatibility implementation and the documented synchronization.

See [the complete version 2 API](v2.md), the [original version 1
interface](../plugins.md), and the [plugin store](../plugin-store.md).

## Qualify a rebrand or a package change

The following static receipt verifier reads the current 15 bundled
packages, their source manifests/assets, archive and module bytes,
import/export signatures, and both vendor receipts. It compares an
unchanged baseline without executing WASM, building Rust or accessing
the network:

```sh
python -B tools/verify_menrva_plugin_receipt.py --repo .
```

An intentional subsequent bundle update requires reviewing a new
receipt, not blindly accepting a changed digest. The static verifier
does not replace native host loading tests, the frozen compatibility
tests, platform import tests or a locked WebAssembly build of these
examples.
