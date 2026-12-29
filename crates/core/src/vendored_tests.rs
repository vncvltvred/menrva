//! Shared crate copies retain their original sync receipts. The host alone carries a reviewed,
//! exactly enumerated Menrva delta, reconstructible from the original changed-file snapshots.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const CRATES: [(&str, &str); 2] =
    [("craft-plugin-sdk", "sdk/procraft-plugin"), ("craft-plugin-host", "crates/craft-plugin-host")];
const FORK_RECEIPT_SHA256: &str = "cbda9e494815b3f4b68c109c7d3b591813aa5d49b74b75fd46c02e88b999de9b";
type Inventory = BTreeMap<String, Vec<u8>>;

fn files(folder: &Path, at: &str, found: &mut Inventory, originals: bool) -> std::io::Result<()> {
    for entry in std::fs::read_dir(folder.join(at))? {
        let entry = entry?;
        let name = entry.file_name().into_string().map_err(|_| std::io::Error::other("non-UTF8 vendor filename"))?;
        if !originals && (name.starts_with('.') || name == "VENDORED" || name == "target") {
            continue;
        }
        let path = if at.is_empty() { name } else { format!("{at}/{name}") };
        let kind = entry.file_type()?;
        if kind.is_dir() {
            files(folder, &path, found, originals)?;
        } else {
            assert!(kind.is_file(), "nonregular vendor payload: {path}");
            assert!(found.insert(path, std::fs::read(entry.path())?).is_none());
        }
    }
    Ok(())
}

fn inventory(folder: &Path, originals: bool) -> std::io::Result<Inventory> {
    let mut found = Inventory::new();
    files(folder, "", &mut found, originals)?;
    Ok(found)
}

/// Original upstream sync algorithm: path, size, and LF-normalized file bytes, sorted by path.
fn digest(found: &Inventory) -> String {
    let mut all = Vec::new();
    for (path, text) in found {
        let mut data = Vec::with_capacity(text.len());
        let mut bytes = text.iter().peekable();
        while let Some(&b) = bytes.next() {
            if b == b'\r' && bytes.peek() == Some(&&b'\n') {
                continue;
            }
            data.push(b);
        }
        all.extend_from_slice(format!("{path}\n{}\n", data.len()).as_bytes());
        all.extend_from_slice(&data);
    }
    crate::plugin_file::sha256(&all)
}

fn hex(value: &str, len: usize) -> bool {
    value.len() == len && value.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn verify_host_fork(
    current: &Inventory,
    originals: &Inventory,
    note: &[&str],
    receipt: &str,
) -> Result<(String, String), String> {
    if crate::plugin_file::sha256(receipt.as_bytes()) != FORK_RECEIPT_SHA256 {
        return Err("reviewed host receipt changed".into());
    }
    let mut lines = receipt.lines();
    let header: Vec<_> = lines.next().unwrap_or_default().split('\t').collect();
    let [tag, app, shared, upstream, fork] = header.as_slice() else {
        return Err("invalid host receipt header".into());
    };
    if *tag != "menrva-host-fork-v1"
        || !hex(app, 40)
        || !hex(shared, 40)
        || !hex(upstream, 64)
        || !hex(fork, 64)
        || note != ["craft-plugins", "craft-plugin-host", *shared, *upstream]
    {
        return Err("host receipt does not match original sync receipt".into());
    }
    let mut restored = current.clone();
    let mut consumed = 0;
    let mut previous = "";
    for line in lines {
        let fields: Vec<_> = line.split('\t').collect();
        let [path, blob, original_hash, derived_hash, reason] = fields.as_slice() else {
            return Err("invalid host fork row".into());
        };
        if *path <= previous
            || path.split('/').any(|part| part.is_empty() || part.starts_with('.'))
            || path.contains('\\')
            || reason.is_empty()
            || !hex(derived_hash, 64)
        {
            return Err(format!("invalid host fork path: {path}"));
        }
        previous = path;
        let actual = current.get(*path).ok_or_else(|| format!("missing changed file: {path}"))?;
        if crate::plugin_file::sha256(actual) != *derived_hash {
            return Err(format!("changed Menrva payload: {path}"));
        }
        if *blob == "-" && *original_hash == "-" {
            if originals.contains_key(*path) {
                return Err(format!("unexpected snapshot for new file: {path}"));
            }
            restored.remove(*path);
        } else {
            let original = originals.get(*path).ok_or_else(|| format!("missing original: {path}"))?;
            // The Python verifier additionally checks the original Git blob identity; this native
            // test independently anchors exact original bytes to the pinned receipt and VENDORED.
            if !hex(blob, 40)
                || !hex(original_hash, 64)
                || original_hash == derived_hash
                || crate::plugin_file::sha256(original) != *original_hash
            {
                return Err(format!("invalid original snapshot: {path}"));
            }
            restored.insert((*path).to_owned(), original.clone());
            consumed += 1;
        }
    }
    if consumed != originals.len() || digest(&restored) != *upstream || digest(current) != *fork {
        return Err("original or derived host inventory mismatch".into());
    }
    Ok(((*upstream).to_owned(), (*fork).to_owned()))
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn each_shared_crate_s_copy_is_as_it_was_synced() {
    let root = root();
    for (name, here) in CRATES {
        let copy = root.join(here);
        let noted = std::fs::read_to_string(copy.join("VENDORED")).unwrap();
        let fields: Vec<&str> = noted.split_whitespace().collect();
        assert_eq!(fields.get(1).copied(), Some(name), "{noted}");
        let current = inventory(&copy, false).unwrap();
        let upstream = if name == "craft-plugin-host" {
            let proof = root.join("tools/provenance/craft-plugin-host");
            let receipt = std::fs::read_to_string(proof.join("fork.tsv")).unwrap();
            let (original, _) =
                verify_host_fork(&current, &inventory(&proof.join("upstream"), true).unwrap(), &fields, &receipt)
                    .unwrap();
            original
        } else {
            let made = digest(&current);
            assert_eq!(fields.get(3).copied(), Some(made.as_str()), "{here} differs from its sync receipt");
            made
        };
        if let Some(shared) = std::env::var_os("CRAFT_PLUGINS").map(PathBuf::from) {
            assert_eq!(
                digest(&inventory(&shared.join(name), false).unwrap()),
                upstream,
                "{here} differs from craft-plugins baseline"
            );
        }
    }
}

#[test]
fn reviewed_host_fork_rejects_inventory_changes() {
    let root = root();
    let host = root.join("crates/craft-plugin-host");
    let proof = root.join("tools/provenance/craft-plugin-host");
    let current = inventory(&host, false).unwrap();
    let originals = inventory(&proof.join("upstream"), true).unwrap();
    let receipt = std::fs::read_to_string(proof.join("fork.tsv")).unwrap();
    let noted = std::fs::read_to_string(host.join("VENDORED")).unwrap();
    let fields: Vec<_> = noted.split_whitespace().collect();
    assert!(verify_host_fork(&current, &originals, &fields, &receipt).is_ok());
    let changed = "src/lib.rs";
    let unchanged =
        current.keys().find(|path| !originals.contains_key(*path) && path.as_str() != "src/import_staging.rs").unwrap();
    for path in [changed, unchanged.as_str(), "src/import_staging.rs"] {
        let mut edited = current.clone();
        edited.get_mut(path).unwrap().push(b'x');
        assert!(verify_host_fork(&edited, &originals, &fields, &receipt).is_err());
        let mut missing = current.clone();
        let moved = missing.remove(path).unwrap();
        assert!(verify_host_fork(&missing, &originals, &fields, &receipt).is_err());
        missing.insert("renamed.rs".into(), moved);
        assert!(verify_host_fork(&missing, &originals, &fields, &receipt).is_err());
    }
    let mut extra = current.clone();
    extra.insert("extra.rs".into(), vec![1]);
    assert!(verify_host_fork(&extra, &originals, &fields, &receipt).is_err());
    let mut changed_original = originals.clone();
    changed_original.get_mut(changed).unwrap().push(b'x');
    assert!(verify_host_fork(&current, &changed_original, &fields, &receipt).is_err());
    let mut missing_original = originals.clone();
    let moved = missing_original.remove(changed).unwrap();
    assert!(verify_host_fork(&current, &missing_original, &fields, &receipt).is_err());
    missing_original.insert("renamed.rs".into(), moved);
    assert!(verify_host_fork(&current, &missing_original, &fields, &receipt).is_err());
    let mut extra_original = originals.clone();
    extra_original.insert("extra.rs".into(), vec![1]);
    assert!(verify_host_fork(&current, &extra_original, &fields, &receipt).is_err());
    assert!(verify_host_fork(&current, &originals, &fields, &(receipt + "\n")).is_err());
}
