//! Strict recovery of the pending time-lapse renumber journal. Legacy
//! journals remain readable only when their actual physical move state is
//! unambiguous; new and upgraded journals bind each logical file's bytes.

use super::{
    RENUMBERING, Segments, TIME_LAPSE_FORMAT, TimeLapse,
    cleanup::{Directory, ExactFile},
    mp4_frames_from,
};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

const MAX_JOURNAL: u64 = 16 << 20;
const MAX_MOVES: usize = 32_768;
const MAX_VIDEOS: usize = 4096;
type Hash = [u8; 32];
fn invalid() -> io::Error {
    io::Error::other("ambiguous or incomplete time-lapse renumbering")
}
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipts {
    pictures: Vec<Hash>,
    videos: Vec<Hash>,
    previous_note: Option<Hash>,
}
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Journal {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    version: Option<u32>,
    moves: Vec<(u32, u32)>,
    placing: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    videos: Option<Vec<(String, String)>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    note: Option<Segments>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    receipts: Option<Receipts>,
}

fn picture(dir: &Directory, i: u32) -> PathBuf {
    dir.path.join(format!("frame-{i:06}.jpg"))
}
fn staged(dir: &Directory, i: u32) -> PathBuf {
    dir.path.join(format!("frame-{i:06}.jpg.renumbered"))
}
fn present(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_file() && m.len() > 0 => Ok(true),
        Ok(_) => Err(invalid()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}
fn is_stage(name: &str) -> bool {
    name.starts_with("frame-") && name.ends_with(".jpg.renumbered")
}
fn no_unknown_stages(dir: &Path, known: &BTreeSet<String>) -> io::Result<()> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    for entry in entries {
        let name = entry?.file_name().to_string_lossy().into_owned();
        if is_stage(&name) && !known.contains(&name) {
            return Err(invalid());
        }
    }
    Ok(())
}
/// Cheap actual name check used under the common lock for every mutation;
/// the full orphan-stage inventory is checked on open/recovery, never per dab.
pub(super) fn journal_pending(dir: &Path) -> bool {
    !matches!(fs::symlink_metadata(dir.join(RENUMBERING)),Err(e) if e.kind()==io::ErrorKind::NotFound)
}
/// Rare destructive owners additionally refuse any unexplained staged leaf.
pub(super) fn unresolved(dir: &Path) -> bool {
    journal_pending(dir) || no_unknown_stages(dir, &BTreeSet::new()).is_err()
}
fn canonical_number(s: &str) -> Option<u32> {
    let n = s.parse::<u32>().ok()?;
    (n.to_string() == s).then_some(n)
}
fn segment(name: &str) -> Option<u32> {
    let n = canonical_number(name.strip_prefix("segment-")?.strip_suffix(".mp4")?)?;
    (n > 0).then_some(n)
}
fn source_name(name: &str) -> bool {
    if segment(name).is_some() {
        return true;
    }
    name.strip_prefix("set-aside-").and_then(|s| s.split_once("-segment-")).is_some_and(|(group, n)| {
        canonical_number(group).is_some() && n.strip_suffix(".mp4").and_then(canonical_number).is_some_and(|n| n > 0)
    })
}
fn note_frames(note: &Segments, target: &str) -> Option<u32> {
    let i = usize::try_from(segment(target)? - 1).ok()?;
    note.ends.get(i)?.checked_sub(if i == 0 { 0 } else { *note.ends.get(i - 1)? }).filter(|&v| v > 0)
}
impl Journal {
    fn validate(&self) -> io::Result<()> {
        if self.moves.len() > MAX_MOVES {
            return Err(invalid());
        }
        let sources: BTreeSet<_> = self.moves.iter().map(|&(a, _)| a).collect();
        let targets: BTreeSet<_> = self.moves.iter().map(|&(_, b)| b).collect();
        if sources.len() != self.moves.len() || targets.len() != self.moves.len() {
            return Err(invalid());
        }
        let videos = self.videos.as_deref().unwrap_or(&[]);
        match (&self.videos, &self.note) {
            (None, None) => (),
            (Some(v), Some(note)) => {
                if v.is_empty()
                    || v.len() > MAX_VIDEOS
                    || note.version != TIME_LAPSE_FORMAT
                    || note.ends.len() != v.len()
                {
                    return Err(invalid());
                }
                let from: BTreeSet<_> = v.iter().map(|(a, _)| a.as_str()).collect();
                let to: BTreeSet<_> = v.iter().map(|(_, b)| b.as_str()).collect();
                if from.len() != v.len()
                    || to.len() != v.len()
                    || v.iter().any(|(a, b)| a == b || !source_name(a) || note_frames(note, b).is_none())
                {
                    return Err(invalid());
                }
                for i in 1..=v.len() {
                    if !to.contains(format!("segment-{i}.mp4").as_str()) {
                        return Err(invalid());
                    }
                }
            }
            _ => return Err(invalid()),
        }
        match (self.version.unwrap_or(1), &self.receipts) {
            (1, None) => (),
            (2, Some(r))
                if r.pictures.len() == self.moves.len()
                    && r.videos.len() == videos.len()
                    && r.previous_note.is_some() == self.note.is_some() => {}
            _ => return Err(invalid()),
        }
        Ok(())
    }
    fn parse(bytes: &[u8]) -> io::Result<Self> {
        // Typed decoding refuses malformed, duplicate and unknown fields.
        // Raw presence also refuses null standing in for an optional field.
        let p: Self = serde_json::from_slice(bytes).map_err(|_| invalid())?;
        let raw: serde_json::Value = serde_json::from_slice(bytes).map_err(|_| invalid())?;
        for key in ["version", "videos", "note", "receipts"] {
            if raw.get(key).is_some_and(|v| v.is_null()) {
                return Err(invalid());
            }
        }
        if let Some(note) = &p.note
            && raw.get("note") != Some(&serde_json::to_value(note).map_err(|_| invalid())?)
        {
            return Err(invalid());
        }
        p.validate()?;
        Ok(p)
    }
}

struct Physical {
    pictures: Vec<(ExactFile, bool)>, // file's current path; true when staged
    video_prefix: usize,
    current_note: Option<ExactFile>,
    note_already_final: bool,
    receipts: Receipts,
}

/// Interpret a video rename sequence as a move graph. The old valid
/// segment-1 -> segment-3, aside-1 -> segment-1 restart may have both
/// "from" and "to" names present because they now name different logical
/// files. Match *exactly one* reachable ordered-prefix occupancy instead
/// of treating existence alone as evidence that that move happened.
fn video_positions(dir: &Directory, moves: &[(String, String)]) -> io::Result<(usize, Vec<String>)> {
    let universe: BTreeSet<_> = moves.iter().flat_map(|(a, b)| [a.clone(), b.clone()]).collect();
    let mut observed = BTreeSet::new();
    for name in &universe {
        if present(&dir.path.join(name))? {
            observed.insert(name.clone());
        }
    }
    let mut state: BTreeMap<String, usize> = moves.iter().enumerate().map(|(i, (a, _))| (a.clone(), i)).collect();
    let mut found = None;
    for prefix in 0..=moves.len() {
        if state.keys().eq(observed.iter()) {
            if found.is_some() {
                return Err(invalid());
            }
            let mut positions = vec![String::new(); moves.len()];
            for (name, &i) in &state {
                *positions.get_mut(i).ok_or_else(invalid)? = name.clone();
            }
            found = Some((prefix, positions));
        }
        if let Some((from, to)) = moves.get(prefix)
            && (state.remove(from) != Some(prefix) || state.insert(to.clone(), prefix).is_some())
        {
            return Err(invalid());
        }
    }
    found.ok_or_else(invalid)
}

fn exact_ends(v: &serde_json::Value) -> Option<Vec<u32>> {
    let mut last = 0;
    v.get("ends")?
        .as_array()?
        .iter()
        .map(|n| {
            let end = u32::try_from(n.as_u64()?).ok().filter(|&n| n > last)?;
            last = end;
            Some(end)
        })
        .collect()
}

/// A legacy video's note must describe either the original canonical
/// segment run or the exact planned final note. New plans pin the former
/// note bytes too. An already-published final note is only admitted if
/// every actual rename has reached its final place.
fn previous_note(
    dir: &Directory,
    p: &Journal,
    video_prefix: usize,
    staged_pictures: bool,
) -> io::Result<(Option<ExactFile>, Option<Hash>, bool)> {
    let Some(after) = &p.note else {
        return Ok((None, None, false));
    };
    let moves = p.videos.as_ref().ok_or_else(invalid)?;
    let file = match ExactFile::capture(dir.path.join("segments.json")) {
        Ok(file) => file,
        Err(e)
            if e.kind() == io::ErrorKind::NotFound
                && p.placing
                && !staged_pictures
                && video_prefix == moves.len()
                && p.receipts.as_ref().and_then(|r| r.previous_note).is_some() =>
        {
            // The new digest-bound plan's actual files are all final;
            // publication of its known note can safely retry at an
            // absent destination, never over an uncertain occupant.
            return Ok((None, p.receipts.as_ref().and_then(|r| r.previous_note), false));
        }
        Err(e) => return Err(e),
    };
    let bytes = file.bytes(MAX_JOURNAL)?;
    let digest: Hash = Sha256::digest(&bytes).into();
    let raw: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    if raw == serde_json::to_value(after).map_err(|_| invalid())? {
        if !p.placing || staged_pictures || video_prefix != moves.len() {
            return Err(invalid());
        }
        // Keep the original receipt if the final note is already durable.
        let before = p.receipts.as_ref().and_then(|r| r.previous_note).unwrap_or(digest);
        return Ok((Some(file), Some(before), true));
    }
    if let Some(receipts) = &p.receipts {
        if receipts.previous_note != Some(digest) {
            return Err(invalid());
        }
    } else {
        let mut old_sources: BTreeMap<u32, u32> = BTreeMap::new();
        for (from, to) in moves {
            if let Some(n) = segment(from) {
                old_sources.insert(n, note_frames(after, to).ok_or_else(invalid)?);
            }
        }
        if old_sources.is_empty() {
            return Err(invalid());
        }
        let mut expected = Vec::new();
        let mut end = 0u32;
        for (i, (n, count)) in old_sources.into_iter().enumerate() {
            if n as usize != i + 1 {
                return Err(invalid());
            }
            end = end.checked_add(count).ok_or_else(invalid)?;
            expected.push(end);
        }
        if exact_ends(&raw) != Some(expected.clone()) {
            return Err(invalid());
        }
        let mut old = Segments::read(std::str::from_utf8(&bytes).map_err(|_| invalid())?).ok_or_else(invalid)?;
        if old.ends != expected || old.version == 0 || old.version > TIME_LAPSE_FORMAT {
            return Err(invalid());
        }
        old.ends = after.ends.clone();
        old.version = after.version;
        if &old != after {
            return Err(invalid());
        }
    }
    Ok((Some(file), Some(digest), false))
}

/// All planned members are checked before the first operation. Missing
/// pairs, simultaneous source/stage, destinations outside the move set,
/// unknown staged originals and an ambiguous video prefix all refuse.
fn preflight(dir: &Directory, p: &Journal) -> io::Result<Physical> {
    dir.verify()?;
    p.validate()?;
    let sources: BTreeSet<_> = p.moves.iter().map(|&(a, _)| a).collect();
    let targets: BTreeSet<_> = p.moves.iter().map(|&(_, b)| b).collect();
    let stages = targets.iter().map(|i| format!("frame-{i:06}.jpg.renumbered")).collect();
    no_unknown_stages(&dir.path, &stages)?;
    let mut pictures = Vec::new();
    let mut picture_hashes = Vec::new();
    for &(from, to) in &p.moves {
        let source = picture(dir, from);
        let dest = picture(dir, to);
        let aside = staged(dir, to);
        let has_stage = present(&aside)?;
        let current = if p.placing {
            let placed = present(&dest)?;
            if placed == has_stage || (!targets.contains(&from) && present(&source)?) {
                return Err(invalid());
            }
            if has_stage { aside } else { dest }
        } else {
            let original = present(&source)?;
            if original == has_stage || (present(&dest)? && !sources.contains(&to)) {
                return Err(invalid());
            }
            if has_stage { aside } else { source }
        };
        let file = ExactFile::capture(current)?;
        if file.len() == 0 {
            return Err(invalid());
        }
        picture_hashes.push(file.digest(false)?);
        pictures.push((file, has_stage));
    }
    let moves = p.videos.as_deref().unwrap_or(&[]);
    let (video_prefix, positions) = video_positions(dir, moves)?;
    if !p.placing && video_prefix != 0 {
        return Err(invalid());
    }
    if video_prefix != 0 && pictures.iter().any(|(_, stage)| *stage) {
        return Err(invalid());
    }
    let mut video_hashes = Vec::new();
    for (i, name) in positions.iter().enumerate() {
        let file = ExactFile::capture(dir.path.join(name))?;
        let mut opened = file.opened(false)?;
        let actual = mp4_frames_from(&mut opened).ok_or_else(invalid)?;
        file.check_file(&opened)?;
        file.verify()?;
        let (_, target) = moves.get(i).ok_or_else(invalid)?;
        if Some(actual.frames) != p.note.as_ref().and_then(|n| note_frames(n, target)) {
            return Err(invalid());
        }
        video_hashes.push(file.digest(false)?);
    }
    let (current_note, previous, note_already_final) =
        previous_note(dir, p, video_prefix, pictures.iter().any(|(_, s)| *s))?;
    let receipts = Receipts { pictures: picture_hashes, videos: video_hashes, previous_note: previous };
    if let Some(expected) = &p.receipts
        && (expected.pictures != receipts.pictures
            || expected.videos != receipts.videos
            || expected.previous_note != receipts.previous_note)
    {
        return Err(invalid());
    }
    Ok(Physical { pictures, video_prefix, current_note, note_already_final, receipts })
}

/// New initial journals use create-new (no foreign replacement); a phase
/// checkpoint replaces only an observed exact prior journal. Existing
/// generic atomic-temp custody and strict flush are retained. A failed
/// first publication cannot authorize moving any original.
fn write_checked(dir: &Directory, path: &Path, bytes: &[u8], prior: Option<&ExactFile>) -> io::Result<ExactFile> {
    if bytes.len() as u64 > MAX_JOURNAL || path.parent() != Some(dir.path.as_path()) {
        return Err(invalid());
    }
    dir.verify()?;
    if let Some(prior) = prior {
        if prior.path.as_path() != path {
            return Err(invalid());
        }
        prior.verify()?;
        crate::project::write_atomically(path, |tmp| {
            let save = |e| crate::project::file_error(crate::message!("saving"), e);
            let mut file = crate::storage::create(tmp).map_err(save)?;
            file.write_all(bytes).map_err(save)?;
            file.sync_new(tmp).map_err(save)?;
            dir.verify().map_err(save)?;
            prior.verify().map_err(save)?;
            Ok(())
        })
        .map_err(|e| io::Error::other(e.to_string()))?;
    } else {
        // Stage before exclusive initial publication; failed/short writes
        // leave neither a partial canonical journal nor a truncated note.
        let tmp = dir.path.join(format!(".menrva-renumber-{}.tmp", crate::gallery::fresh_name()));
        let mut writer = crate::storage::create_new(&tmp)?;
        let result = writer.write_all(bytes).and_then(|()| writer.sync_new(&tmp));
        let owned = writer.owned_path(&tmp);
        if let Err(e) = result {
            if let Ok(receipt) = owned {
                let _ = receipt.remove();
            }
            return Err(e);
        }
        let owned = owned?;
        let publish = (|| -> io::Result<()> {
            owned.verify()?;
            let exact = ExactFile::capture(tmp)?;
            if exact.bytes(MAX_JOURNAL)? != bytes {
                return Err(invalid());
            }
            dir.move_exclusive(&exact, path)
        })();
        if let Err(e) = publish {
            let _ = owned.remove();
            return Err(e);
        }
    }
    let captured = ExactFile::capture(path.to_path_buf())?;
    if captured.bytes(MAX_JOURNAL)? != bytes {
        return Err(invalid());
    }
    dir.sync()?;
    Ok(captured)
}
fn checkpoint(dir: &Directory, p: &Journal, prior: Option<&ExactFile>) -> io::Result<ExactFile> {
    let bytes = serde_json::to_vec(p).map_err(|_| invalid())?;
    write_checked(dir, &dir.path.join(RENUMBERING), &bytes, prior)
}
fn move_member(dir: &Directory, file: &ExactFile, to: &Path, expected: Hash) -> io::Result<()> {
    if file.digest(true)? != expected {
        return Err(invalid());
    }
    dir.move_exclusive(file, to)?;
    let published = ExactFile::capture(to.to_path_buf())?;
    if published.digest(false)? != expected {
        return Err(invalid());
    }
    dir.sync()
}

fn finish_inner(lapse: &TimeLapse) -> io::Result<()> {
    if !journal_pending(&lapse.dir) {
        return no_unknown_stages(&lapse.dir, &BTreeSet::new());
    }
    let dir = Directory::capture(&lapse.dir)?;
    let mut journal = ExactFile::capture(dir.path.join(RENUMBERING))?;
    let mut p = Journal::parse(&journal.bytes(MAX_JOURNAL)?)?;
    let mut physical = preflight(&dir, &p)?;
    // Bind the uniquely admitted legacy state before further renaming.
    if p.receipts.is_none() {
        p.version = Some(2);
        p.receipts = Some(physical.receipts.clone());
        journal = checkpoint(&dir, &p, Some(&journal))?;
    }
    if !p.placing {
        for (i, ((file, is_staged), &(_, to))) in physical.pictures.iter().zip(&p.moves).enumerate() {
            journal.verify()?;
            if !*is_staged {
                let expected = *physical.receipts.pictures.get(i).ok_or_else(invalid)?;
                move_member(&dir, file, &staged(&dir, to), expected)?;
            }
        }
        dir.sync()?;
        p.placing = true;
        journal = checkpoint(&dir, &p, Some(&journal))?;
        physical = preflight(&dir, &p)?;
    }
    for (i, ((file, is_staged), &(_, to))) in physical.pictures.iter().zip(&p.moves).enumerate() {
        journal.verify()?;
        if *is_staged {
            let expected = *physical.receipts.pictures.get(i).ok_or_else(invalid)?;
            move_member(&dir, file, &picture(&dir, to), expected)?;
        }
    }
    if let Some(moves) = &p.videos {
        for (i, (from, to)) in moves.iter().enumerate().skip(physical.video_prefix) {
            journal.verify()?;
            let file = ExactFile::capture(dir.path.join(from))?;
            let expected = *physical.receipts.videos.get(i).ok_or_else(invalid)?;
            if file.digest(false)? != expected {
                return Err(invalid());
            }
            move_member(&dir, &file, &dir.path.join(to), expected)?;
        }
    }
    let final_state = preflight(&dir, &p)?;
    if final_state.pictures.iter().any(|(_, stage)| *stage)
        || final_state.video_prefix != p.videos.as_ref().map_or(0, Vec::len)
    {
        return Err(invalid());
    }
    journal.verify()?;
    if let Some(note) = &p.note {
        if !final_state.note_already_final {
            let bytes = serde_json::to_vec(note).map_err(|_| invalid())?;
            write_checked(&dir, &dir.path.join("segments.json"), &bytes, final_state.current_note.as_ref())?;
        } else {
            let file = final_state.current_note.as_ref().ok_or_else(invalid)?;
            file.digest(true)?;
        }
    }
    dir.sync()?;
    dir.remove(&journal)?;
    // If this final sync is refused, the already-complete journal may
    // reappear at reboot; its exact completed state is safe to read again.
    if let Err(e) = dir.sync() {
        log::warn!("syncing completed time-lapse journal cleanup: {e}");
    }
    Ok(())
}
pub(super) fn finish(lapse: &TimeLapse) -> bool {
    match finish_inner(lapse) {
        Ok(()) => true,
        Err(e) => {
            log::warn!("time-lapse reconciliation left originals and journal: {e}");
            false
        }
    }
}
pub(super) fn begin(
    lapse: &TimeLapse,
    moves: Vec<(u32, u32)>,
    videos: Option<Vec<(String, String)>>,
    note: Option<Segments>,
) -> bool {
    let made = (|| -> io::Result<()> {
        if journal_pending(&lapse.dir) {
            return Err(invalid());
        }
        let dir = Directory::capture(&lapse.dir)?;
        no_unknown_stages(&dir.path, &BTreeSet::new())?;
        let mut p = Journal { version: None, moves, placing: false, videos, note, receipts: None };
        let data = preflight(&dir, &p)?;
        p.version = Some(2);
        p.receipts = Some(data.receipts);
        checkpoint(&dir, &p, None)?;
        Ok(())
    })();
    match made {
        Ok(()) => finish(lapse),
        Err(e) => {
            log::warn!("time-lapse reconciliation plan refused: {e}");
            false
        }
    }
}
