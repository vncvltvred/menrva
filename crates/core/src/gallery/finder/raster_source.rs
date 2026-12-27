//! Linux-only verified source ownership for the narrow detached raster loader.
//! No path, directory descriptor, or save capability is publicly exposed.
use super::*;
use std::collections::{BTreeMap, HashSet};

const MAX_ROOT_ENTRIES: usize = 64;
const MAX_LAYER_ENTRIES: usize = 384;
const MAX_LAYER_BYTES: usize = 16 * 1024 * 1024;
const MAX_COMPRESSED_PASS: usize = 128 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FinderSourceError {
    Stale,
    Refused,
    Unsupported,
    Limit,
    Cancelled,
}

type SourceResult<T> = Result<T, FinderSourceError>;

/// This is a read lease, not an editable project owner. A held descriptor
/// pins the selected inode; it does not prevent an external rename.
pub(crate) struct FinderReadLease<'a> {
    index: &'a FinderIndex,
    row: &'a FinderRow,
    root: File,
    stack: Option<File>,
    artwork: File,
    manifest: Vec<u8>,
}

impl<'a> FinderReadLease<'a> {
    pub(super) fn new(
        index: &'a FinderIndex,
        row: &'a FinderRow,
        root: File,
        stack: Option<File>,
        artwork: File,
        manifest: Vec<u8>,
    ) -> Self {
        Self { index, row, root, stack, artwork, manifest }
    }

    pub(crate) fn manifest(&self) -> &[u8] {
        &self.manifest
    }
    pub(super) fn into_manifest(self) -> Vec<u8> {
        self.manifest
    }
    fn current(&self) -> bool {
        self.index.is_current()
    }

    fn check_cancel(&self, cancelled: &impl Fn() -> bool) -> SourceResult<()> {
        if !self.current() {
            return Err(FinderSourceError::Stale);
        }
        let stop = cancelled();
        // The callback itself may revoke the generation. Check again before
        // accepting its answer, especially at the final receipt boundary.
        if !self.current() {
            Err(FinderSourceError::Stale)
        } else if stop {
            Err(FinderSourceError::Cancelled)
        } else {
            Ok(())
        }
    }

    // This lexical key is used ONLY for the in-process ownership registry,
    // never for a file read or a destination. The existing registry checks
    // opening/saved sessions and the native writer's active-save marker.
    // It is a cooperative idle check, not an inter-process lock or a freeze.
    fn owner_idle(&self) -> bool {
        let mut key = self.index.root.clone();
        if let Some(stack) = &self.row.identity.stack {
            key.push(&stack.component);
        }
        key.push(&self.row.identity.directory);
        crate::folders::unless_in_use(&key, || !crate::project::being_saved(&key)).unwrap_or(false)
    }

    /// Reopen only named ancestry, never enumerate the Gallery on selection.
    /// Both the held descriptors and the current directory names must match.
    fn check_ancestry(&self) -> SourceResult<()> {
        let stale = |_| FinderSourceError::Stale;
        if !self.current() || Identity::of(&self.root).map_err(|_| FinderSourceError::Stale)? != self.index.root_id {
            return Err(FinderSourceError::Stale);
        }
        let root = open_root(&self.index.root).map_err(stale)?;
        if Identity::of(&root).map_err(|_| FinderSourceError::Stale)? != self.index.root_id {
            return Err(FinderSourceError::Stale);
        }
        let stack = if let Some(expected) = &self.row.identity.stack {
            let held = self.stack.as_ref().ok_or(FinderSourceError::Stale)?;
            let current = open_directory(&root, OsStr::new(&expected.component)).map_err(stale)?;
            if Identity::of(held).map_err(|_| FinderSourceError::Stale)? != expected.id
                || Identity::of(&current).map_err(|_| FinderSourceError::Stale)? != expected.id
                || stamp(&pin(held, STACK_FILE).map_err(stale)?).map_err(stale)? != expected.descriptor.stamp
                || stamp(&pin(&current, STACK_FILE).map_err(stale)?).map_err(stale)? != expected.descriptor.stamp
                || being_imported(held)
                || being_imported(&current)
            {
                return Err(FinderSourceError::Stale);
            }
            Some(current)
        } else {
            if self.stack.is_some() {
                return Err(FinderSourceError::Stale);
            }
            None
        };
        let parent = stack.as_ref().unwrap_or(&root);
        let current = open_directory(parent, OsStr::new(&self.row.identity.directory)).map_err(stale)?;
        let expected = self.row.identity.manifest.stamp;
        if Identity::of(&self.artwork).map_err(|_| FinderSourceError::Stale)? != self.row.identity.id
            || Identity::of(&current).map_err(|_| FinderSourceError::Stale)? != self.row.identity.id
            || stamp(&pin(&self.artwork, ARTWORK_FILE).map_err(stale)?).map_err(stale)? != expected
            || stamp(&pin(&current, ARTWORK_FILE).map_err(stale)?).map_err(stale)? != expected
            || being_imported(&self.artwork)
            || being_imported(&current)
        {
            return Err(FinderSourceError::Stale);
        }
        if !self.current() {
            return Err(FinderSourceError::Stale);
        }
        if !self.owner_idle() {
            return Err(FinderSourceError::Refused);
        }
        Ok(())
    }

    fn late_read_error(&self, error: ReadFailure) -> FinderSourceError {
        match error {
            ReadFailure::Cancelled if self.current() => FinderSourceError::Cancelled,
            ReadFailure::Limit => FinderSourceError::Limit,
            _ => FinderSourceError::Stale,
        }
    }

    /// Compare complete current manifest/stack bytes to the indexed evidence.
    /// The bytes used by the typed loader are the originally leased manifest.
    fn confirm_manifest(&self, cancelled: &impl Fn() -> bool) -> SourceResult<()> {
        self.check_cancel(cancelled)?;
        self.check_ancestry()?;
        let stop = || self.check_cancel(cancelled).is_err();
        let mut remaining = MAX_STACK + MAX_MANIFEST;
        if let Some(expected) = &self.row.identity.stack {
            let stack = self.stack.as_ref().ok_or(FinderSourceError::Stale)?;
            let (_, evidence) = bounded_read(stack, STACK_FILE, MAX_STACK, &mut remaining, &stop)
                .map_err(|e| self.late_read_error(e))?;
            if evidence != expected.descriptor {
                return Err(FinderSourceError::Stale);
            }
        }
        let (bytes, evidence) = bounded_read(&self.artwork, ARTWORK_FILE, MAX_MANIFEST, &mut remaining, &stop)
            .map_err(|e| self.late_read_error(e))?;
        if evidence != self.row.identity.manifest || bytes != self.manifest {
            return Err(FinderSourceError::Stale);
        }
        self.check_ancestry()?;
        self.check_cancel(cancelled)
    }

    /// The caller supplies the typed document's layer IDs and own-pixel flag,
    /// never arbitrary relative paths. Pin every admitted dependency before
    /// returning preparation control to the caller.
    pub(crate) fn raster_source(self, layer_ids: &[(u64, bool)]) -> SourceResult<FinderRasterSource<'a>> {
        self.check_ancestry()?;
        let artwork_stamp = directory_stamp(&self.artwork)?;
        let root_entries = Dir::read_from(&self.artwork).map_err(|_| FinderSourceError::Refused)?;
        let mut seen_root = HashSet::new();
        let mut root_count = 0;
        for entry in root_entries {
            self.check_cancel(&|| false)?;
            root_count += 1;
            if root_count > MAX_ROOT_ENTRIES {
                return Err(FinderSourceError::Limit);
            }
            let entry = entry.map_err(|_| FinderSourceError::Refused)?;
            let name = entry.file_name().to_str().map_err(|_| FinderSourceError::Refused)?;
            if matches!(name, "." | "..") {
                continue;
            }
            if !seen_root.insert(name.to_owned()) {
                return Err(FinderSourceError::Refused);
            }
            match name {
                ARTWORK_FILE => {}
                "layers" => {}
                // These are not inputs to detached ordinary pixels. They are
                // deliberately NOT read or copied. A linked entry still refuses.
                "thumbnail.png" => {
                    stamp(&pin(&self.artwork, name).map_err(initial_failure)?).map_err(initial_failure)?;
                }
                "about" | "previous" | "timelapse" => {
                    open_directory(&self.artwork, OsStr::new(name)).map_err(initial_failure)?;
                }
                // History, reference, model, plugins, legacy repair/unfinished
                // saves, or unknown resources are not silently discarded.
                _ => return Err(FinderSourceError::Unsupported),
            }
        }
        if !seen_root.contains(ARTWORK_FILE) || !seen_root.contains("layers") {
            return Err(FinderSourceError::Refused);
        }
        let layers = open_directory(&self.artwork, OsStr::new("layers")).map_err(initial_failure)?;
        let layer_stamp = directory_stamp(&layers)?;
        let mut allowed = BTreeMap::new();
        for &(id, pixel) in layer_ids {
            if allowed.insert(format!("{id}.thumb.png"), None).is_some() {
                return Err(FinderSourceError::Refused);
            }
            if pixel && allowed.insert(format!("{id}.png"), Some(id)).is_some() {
                return Err(FinderSourceError::Refused);
            }
        }
        let mut pinned = BTreeMap::new();
        let mut layer_entries = 0;
        let mut total = 0usize;
        let entries = Dir::read_from(&layers).map_err(|_| FinderSourceError::Refused)?;
        let mut seen = HashSet::new();
        for entry in entries {
            self.check_cancel(&|| false)?;
            layer_entries += 1;
            if layer_entries > MAX_LAYER_ENTRIES {
                return Err(FinderSourceError::Limit);
            }
            let entry = entry.map_err(|_| FinderSourceError::Refused)?;
            let name = entry.file_name().to_str().map_err(|_| FinderSourceError::Refused)?;
            if matches!(name, "." | "..") {
                continue;
            }
            if !seen.insert(name.to_owned()) {
                return Err(FinderSourceError::Refused);
            }
            // Even a .store or .layerdata next to a valid PNG refuses; we
            // must not pretend that the raster alone is the complete owner.
            let id = allowed.get(name).ok_or(FinderSourceError::Unsupported)?;
            let file = pin(&layers, name).map_err(initial_failure)?;
            let pinned_stamp = stamp(&file).map_err(initial_failure)?;
            if let Some(id) = id {
                let len = usize::try_from(pinned_stamp.len).map_err(|_| FinderSourceError::Limit)?;
                total = total.checked_add(len).ok_or(FinderSourceError::Limit)?;
                if len > MAX_LAYER_BYTES || total > MAX_COMPRESSED_PASS {
                    return Err(FinderSourceError::Limit);
                }
                if pinned
                    .insert(
                        *id,
                        PinnedLayer { id: *id, name: name.to_owned(), file, stamp: pinned_stamp, evidence: None },
                    )
                    .is_some()
                {
                    return Err(FinderSourceError::Refused);
                }
            }
        }
        // The native save writer ensures every own-pixel layer has a PNG.
        // The legacy reader tolerates absent files as empty, but this strict
        // lane refuses missing bytes rather than inventing transparent pixels.
        let files: Vec<_> = layer_ids
            .iter()
            .filter(|(_, pixel)| *pixel)
            .map(|(id, _)| pinned.remove(id).ok_or(FinderSourceError::Refused))
            .collect::<SourceResult<_>>()?;
        if !pinned.is_empty() || files.is_empty() {
            return Err(FinderSourceError::Refused);
        }
        let prepared = FinderRasterSource {
            lease: self,
            artwork_stamp,
            layers,
            layer_stamp,
            files,
            next: 0,
            remaining: MAX_COMPRESSED_PASS,
        };
        prepared.check_structure()?;
        Ok(prepared)
    }
}

fn initial_failure(error: ReadFailure) -> FinderSourceError {
    match error {
        ReadFailure::Limit => FinderSourceError::Limit,
        ReadFailure::Cancelled => FinderSourceError::Cancelled,
        _ => FinderSourceError::Refused,
    }
}

fn directory_stamp(dir: &File) -> SourceResult<Stamp> {
    let meta = dir.metadata().map_err(|_| FinderSourceError::Stale)?;
    if !meta.is_dir() {
        return Err(FinderSourceError::Stale);
    }
    Ok(Stamp::from(&meta))
}

struct PinnedLayer {
    id: u64,
    name: String,
    file: File,
    stamp: Stamp,
    evidence: Option<Evidence>,
}

pub(crate) struct FinderRasterSource<'a> {
    lease: FinderReadLease<'a>,
    artwork_stamp: Stamp,
    layers: File,
    layer_stamp: Stamp,
    files: Vec<PinnedLayer>,
    next: usize,
    remaining: usize,
}

impl FinderRasterSource<'_> {
    /// Ensure the current named directory is still the very one pinned. Its
    /// mtime/ctime also catches an unsupported new sibling/dependency.
    fn check_structure(&self) -> SourceResult<()> {
        self.lease.check_ancestry()?;
        let current =
            open_directory(&self.lease.artwork, OsStr::new("layers")).map_err(|_| FinderSourceError::Stale)?;
        if directory_stamp(&self.lease.artwork)? != self.artwork_stamp
            || directory_stamp(&self.layers)? != self.layer_stamp
            || directory_stamp(&current)? != self.layer_stamp
        {
            return Err(FinderSourceError::Stale);
        }
        Ok(())
    }

    /// Read a layer from the O_PATH inode acquired by begin, not a pathname
    /// freshly consulted for content. Name checks only establish identity.
    pub(crate) fn read_next(&mut self, cancelled: &impl Fn() -> bool) -> SourceResult<Option<(u64, Vec<u8>)>> {
        self.lease.check_cancel(cancelled)?;
        self.check_structure()?;
        let Some(layer) = self.files.get_mut(self.next) else {
            return Ok(None);
        };
        let lease = &self.lease;
        let stop = || lease.check_cancel(cancelled).is_err();
        let (bytes, evidence) = read_pinned(
            &self.layers,
            &layer.name,
            &layer.file,
            layer.stamp,
            MAX_LAYER_BYTES,
            &mut self.remaining,
            &stop,
        )
        .map_err(|e| lease.late_read_error(e))?;
        layer.evidence = Some(evidence);
        let id = layer.id;
        self.next += 1;
        self.check_structure()?;
        Ok(Some((id, bytes)))
    }

    /// Second bounded digest pass over every exact pinned input; ensures
    /// same-size late content mutation is refused even if mtime is restored.
    /// No fresh input path escapes this source owner.
    pub(crate) fn confirm(self, cancelled: &impl Fn() -> bool) -> SourceResult<()> {
        if self.next != self.files.len() {
            return Err(FinderSourceError::Refused);
        }
        self.lease.check_cancel(cancelled)?;
        self.check_structure()?;
        let mut remaining = MAX_COMPRESSED_PASS;
        let stop = || self.lease.check_cancel(cancelled).is_err();
        for layer in &self.files {
            self.lease.check_cancel(cancelled)?;
            let (_, evidence) = read_pinned(
                &self.layers,
                &layer.name,
                &layer.file,
                layer.stamp,
                MAX_LAYER_BYTES,
                &mut remaining,
                &stop,
            )
            .map_err(|e| self.lease.late_read_error(e))?;
            if Some(evidence) != layer.evidence {
                return Err(FinderSourceError::Stale);
            }
        }
        self.lease.confirm_manifest(cancelled)?;
        self.check_structure()?;
        self.lease.check_cancel(cancelled)
    }
}
