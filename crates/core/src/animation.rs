//! The layers as an animation: each visible top-level layer or group a frame, bottom first, as
//! an animated GIF or PNG, or a frame at a time for a video or a preview. A background frame (the
//! first) and a foreground frame (the last) don't play: they show with every frame that does.

use std::fs;
use std::io::BufWriter;
use std::path::Path;

use menrva_engine::animation::{self, Animation, Playback};
use menrva_engine::document::{Document, LayerId, LayerKind};
use menrva_engine::formats::GifWriter;

use crate::layers::ThumbnailImage;
use crate::project::{file_error, thumbnail, write_atomically};
use crate::{CanvasSession, MobileError};

/// How much of an animated GIF's frames is drawn at once (a frame to a core), so a big canvas's
/// export doesn't hold many full-size frames.
const GIF_BATCH_BYTES: usize = 256 << 20;
/// How many pixels, from all the frames, a shared GIF palette is made from.
const GIF_PALETTE_SAMPLES: usize = 1 << 18;
/// The alpha from which a GIF keeps a pixel of its own accord: half opaque.
const GIF_HALF_CUT: u8 = 128;

/// The alpha (1..255) from which a GIF keeps a pixel at alpha threshold `threshold` (0..1): half
/// opaque at 0.5, as a GIF keeps them of its own accord; any coverage at 0, only whole at 1.
pub(crate) fn gif_alpha_cut(threshold: f32) -> u8 {
    if threshold.is_nan() {
        return GIF_HALF_CUT;
    }
    (threshold.clamp(0.0, 1.0) * 255.0).round().clamp(1.0, 255.0) as u8
}

/// The frames: the visible top-level layers and groups, bottom first.
fn frames(doc: &Document) -> Vec<LayerId> {
    #[cfg(test)]
    SEQUENCE_WORK.with(|work| {
        let (enumerations, indices, memberships) = work.get();
        work.set((enumerations + 1, indices, memberships));
    });
    animation::frames(doc)
}

/// The frames that play: all but a background frame and a foreground frame.
fn played(doc: &Document) -> Vec<LayerId> {
    let all = frames(doc);
    let range = animation::played(doc.animation.as_ref(), all.len());
    all.get(range).map(<[LayerId]>::to_vec).unwrap_or_default()
}

/// The frames shown with every frame played: a background frame and a foreground frame.
fn shown_with_each(doc: &Document) -> Vec<LayerId> {
    let all = frames(doc);
    let range = animation::played(doc.animation.as_ref(), all.len());
    all.into_iter().enumerate().filter(|(i, _)| !range.contains(i)).map(|(_, id)| id).collect()
}

/// How many places this exact frame holds (including its first place).
fn held_length(doc: &Document, id: LayerId) -> usize {
    1 + doc.animation.as_ref().map_or(0, |a| a.hold(id)) as usize
}

/// `units`, each as often as Animation Assist holds it.
fn held(doc: &Document, units: Vec<LayerId>) -> Vec<LayerId> {
    units.into_iter().flat_map(|id| std::iter::repeat_n(id, held_length(doc, id))).collect()
}

#[cfg(test)]
std::thread_local! {
    // Actual enumeration, index-resolution and membership work, respectively.
    static SEQUENCE_WORK: std::cell::Cell<(usize, usize, usize)> = const { std::cell::Cell::new((0, 0, 0)) };
    // Actual slot-run seeks, partition predicates and sequential advances.
    static SLOT_RANGE_WORK: std::cell::Cell<(usize, usize, usize)> = const { std::cell::Cell::new((0, 0, 0)) };
}

/// Map each original unit to its first matching index BEFORE expanding
/// its held places. Never resolve the repeated IDs one by one, and never
/// materialize that intermediate timeline. Even duplicate IDs keep the
/// first-match behaviour of the previous position() lookup.
fn held_indices(doc: &Document, units: &[LayerId]) -> Vec<u32> {
    held_indices_with(units, |_, id| held_length(doc, id))
}

fn held_indices_with(units: &[LayerId], mut length: impl FnMut(usize, LayerId) -> usize) -> Vec<u32> {
    let mut first = std::collections::HashMap::with_capacity(units.len());
    let mut result = Vec::new();
    for (index, &id) in units.iter().enumerate() {
        #[cfg(test)]
        SEQUENCE_WORK.with(|work| {
            let (enumerations, indices, memberships) = work.get();
            work.set((enumerations, indices + 1, memberships));
        });
        let first = *first.entry(id).or_insert(index);
        if let Ok(first) = u32::try_from(first) {
            result.extend(std::iter::repeat_n(first, length(index, id)));
        }
    }
    result
}

/// Timeline positions belonging to IDs in the played range. Membership is
/// by identity (not position), as before: if an unrepaired document lists
/// the same ID both outside and inside the range, both occurrences play.
fn held_played_places(doc: &Document, all: &[LayerId], plays: &[LayerId]) -> Vec<u32> {
    let playing: std::collections::HashSet<_> = plays.iter().copied().collect();
    let mut place = 0u64;
    let mut result = Vec::new();
    for &id in all {
        #[cfg(test)]
        SEQUENCE_WORK.with(|work| {
            let (enumerations, indices, memberships) = work.get();
            work.set((enumerations, indices, memberships + 1));
        });
        let length = 1 + doc.animation.as_ref().map_or(0, |a| u64::from(a.hold(id)));
        let Some(end) = place.checked_add(length) else { return Vec::new() };
        if playing.contains(&id) {
            result.extend((place..end.min(u64::from(u32::MAX) + 1)).filter_map(|at| u32::try_from(at).ok()));
        }
        place = end;
    }
    result
}

/// The frames as they play: each frame that plays, as often as it is held.
fn sequence(doc: &Document) -> Vec<LayerId> {
    held(doc, played(doc))
}

/// Compact exact playback topology, separate from edit revisions and UI
/// settings such as speed or onion-skin colours. A Rust-only desktop owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesktopAnimationTopology {
    frames: Vec<u64>,
    holds: Vec<u32>,
    played: std::ops::Range<usize>,
    pages: bool,
}

impl DesktopAnimationTopology {
    pub fn frames(&self) -> &[u64] {
        &self.frames
    }
}

/// One exact run per actual frame, not one allocation entry per held place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DesktopSlotRun {
    end: u64,
    frame: u32,
}

/// Compact Rust-only desktop timeline. An imported u32::MAX hold needs one
/// run, not billions of usize entries. Each run retains the first matching
/// frame index (even for an unrepaired duplicate ID).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesktopAnimationSlots {
    runs: Vec<DesktopSlotRun>,
}

impl DesktopAnimationSlots {
    fn new(frames: &[u64], holds: &[u32]) -> Option<Self> {
        if frames.len() != holds.len() {
            return None;
        }
        let mut first = std::collections::HashMap::with_capacity(frames.len());
        let mut runs = Vec::with_capacity(frames.len());
        let mut end = 0_u64;
        for (index, (&id, &hold)) in frames.iter().zip(holds).enumerate() {
            let frame = *first.entry(id).or_insert(u32::try_from(index).ok()?);
            end = end.checked_add(1 + u64::from(hold))?;
            runs.push(DesktopSlotRun { end, frame });
        }
        Some(Self { runs })
    }

    pub fn len(&self) -> u64 {
        self.runs.last().map_or(0, |r| r.end)
    }

    pub fn is_empty(&self) -> bool {
        self.runs.is_empty()
    }

    fn run_at(&self, slot: u64) -> usize {
        #[cfg(test)]
        SLOT_RANGE_WORK.with(|work| {
            let (seeks, probes, advances) = work.get();
            work.set((seeks + 1, probes, advances));
        });
        self.runs.partition_point(|r| {
            #[cfg(test)]
            SLOT_RANGE_WORK.with(|work| {
                let (seeks, probes, advances) = work.get();
                work.set((seeks, probes + 1, advances));
            });
            r.end <= slot
        })
    }

    pub fn get(&self, slot: u64) -> Option<usize> {
        self.runs.get(self.run_at(slot)).map(|r| r.frame as usize)
    }

    /// Adjacent visible cards, with the exact original frame index and
    /// whether that index also occupies the preceding timeline place.
    /// Seek once at the predecessor (if any), then advance monotonically
    /// through the immutable, nonempty runs. No retained cursor, expanded
    /// slots or extra allocations; clipping still belongs to the caller.
    pub fn cards_in(&self, range: std::ops::Range<u64>) -> impl Iterator<Item = (u64, usize, bool)> + '_ {
        let end = range.end.min(self.len());
        let start = range.start.min(end);
        let mut run = if start < end { self.run_at(start.saturating_sub(1)) } else { self.runs.len() };
        let mut previous = if start > 0 { self.runs.get(run).map(|r| r.frame as usize) } else { None };
        (start..end).map_while(move |slot| {
            let mut current = self.runs.get(run)?;
            // Each real run has at least one slot, and each yielded slot
            // follows its predecessor by exactly one. One advance suffices.
            if current.end <= slot {
                run += 1;
                #[cfg(test)]
                SLOT_RANGE_WORK.with(|work| {
                    let (seeks, probes, advances) = work.get();
                    work.set((seeks, probes, advances + 1));
                });
                current = self.runs.get(run)?;
            }
            let frame = current.frame as usize;
            let held = previous == Some(frame);
            previous = Some(frame);
            Some((slot, frame, held))
        })
    }

    /// The old numerical selection contract: first actual identity match
    /// and the number of places referring to it, not a neighboring run.
    pub fn first_and_count(&self, frame: usize) -> Option<(u64, u64)> {
        let frame = u32::try_from(frame).ok()?;
        let mut start = 0;
        let mut first = None;
        let mut count = 0;
        for r in &self.runs {
            if r.frame == frame {
                first.get_or_insert(start);
                count += r.end - start;
            }
            start = r.end;
        }
        Some((first?, count))
    }
}

#[derive(Clone, Copy, Debug)]
struct DesktopPlayedRun {
    end: u64,
    timeline_start: u64,
    frame: u32,
}

/// Only those exact source runs that play. Retains u64 timeline and playback
/// positions; mobile's existing expanded APIs are unchanged.
pub struct DesktopAnimationPlayedSlots {
    runs: Vec<DesktopPlayedRun>,
}

impl DesktopAnimationPlayedSlots {
    pub fn len(&self) -> u64 {
        self.runs.last().map_or(0, |r| r.end)
    }

    pub fn is_empty(&self) -> bool {
        self.runs.is_empty()
    }

    pub fn get(&self, at: u64) -> Option<(u64, u32)> {
        let index = self.runs.partition_point(|r| r.end <= at);
        let run = self.runs.get(index)?;
        let previous = if index == 0 { 0 } else { self.runs.get(index - 1)?.end };
        Some((run.timeline_start + (at - previous), run.frame))
    }
}

/// One consistent frame/bar snapshot from the native document, rather than
/// independently enumerating frames, current frame, settings and slots.
pub struct DesktopAnimationSnapshot {
    pub topology: DesktopAnimationTopology,
    pub settings: AnimationSettings,
    pub current: Option<usize>,
    pub slots: DesktopAnimationSlots,
}

impl DesktopAnimationSnapshot {
    /// Played run membership matches animation_played_places by original
    /// identity, including first-match duplicates, but no expanded vectors.
    pub fn played_slots(&self) -> DesktopAnimationPlayedSlots {
        let playing: std::collections::HashSet<_> =
            self.topology.frames.get(self.topology.played.clone()).unwrap_or_default().iter().copied().collect();
        let mut timeline_start = 0;
        let mut played_end = 0;
        let mut runs = Vec::with_capacity(self.slots.runs.len());
        for (&id, run) in self.topology.frames.iter().zip(&self.slots.runs) {
            if playing.contains(&id) {
                played_end += run.end - timeline_start;
                runs.push(DesktopPlayedRun { end: played_end, timeline_start, frame: run.frame });
            }
            timeline_start = run.end;
        }
        DesktopAnimationPlayedSlots { runs }
    }
}

impl CanvasSession {
    pub fn desktop_animation_snapshot(&self) -> Option<DesktopAnimationSnapshot> {
        let guard = self.shared.lock();
        let doc = &guard.doc;
        let a = doc.animation.as_ref()?;
        let all = frames(doc);
        let holds: Vec<_> = all.iter().map(|&id| a.hold(id)).collect();
        let current = animation::current_frame_in(doc, &all).and_then(|i| u32::try_from(i).ok()).map(|i| i as usize);
        let played = animation::played(Some(a), all.len());
        let topology = DesktopAnimationTopology {
            frames: all.into_iter().map(|id| id.0).collect(),
            holds,
            played,
            pages: a.pages,
        };
        let slots = DesktopAnimationSlots::new(&topology.frames, &topology.holds)?;
        Some(DesktopAnimationSnapshot { topology, settings: AnimationSettings::from(a), current, slots })
    }

    /// Apply a playback step only to the exact admitted topology while
    /// holding the actual canvas/document lock. An asynchronous edit or undo
    /// after the UI snapshot cannot make its old numeric frame refer to a
    /// different visible layer. Never use broad pixel-edit revisions for this.
    pub fn set_desktop_play_frame(&self, topology: &DesktopAnimationTopology, frame: u32) -> bool {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let Some(a) = &st.doc.animation else { return false };
        if topology.pages || a.pages {
            return false;
        }
        let all = frames(&st.doc);
        let played = animation::played(Some(a), all.len());
        let Some(index) = usize::try_from(frame).ok() else { return false };
        let Some(id) = all.get(index) else { return false };
        if played != topology.played
            || all.len() != topology.frames.len()
            || all.len() != topology.holds.len()
            || !all.iter().zip(&topology.frames).all(|(id, stored)| id.0 == *stored)
            || !all.iter().zip(&topology.holds).all(|(&id, &hold)| a.hold(id) == hold)
            || !all.get(played).is_some_and(|playing| playing.contains(id))
        {
            return false;
        }
        if let Some(canvas) = st.canvas.as_mut() {
            canvas.set_play_frame(Some(index));
        }
        self.shared.frame(st);
        true
    }
}

#[uniffi::export]
impl CanvasSession {
    /// The timeline's places: the frames (indices into `animation_frames`), each as often as it
    /// is held; a background and a foreground frame among them.
    pub fn animation_sequence(&self) -> Vec<u32> {
        let doc = &self.shared.lock().doc;
        let all = frames(doc);
        held_indices(doc, &all)
    }

    /// The places of `animation_sequence` that play, in order: all but a background frame's and a
    /// foreground frame's, which show with each of them instead.
    pub fn animation_played_places(&self) -> Vec<u32> {
        let doc = &self.shared.lock().doc;
        let all = frames(doc);
        let range = animation::played(doc.animation.as_ref(), all.len());
        let plays = all.get(range).unwrap_or_default();
        held_played_places(doc, &all, plays)
    }

    /// The frames in playing order, as `animation_frame` numbers them, each as often as it is
    /// held.
    pub fn animation_play_order(&self) -> Vec<u32> {
        let doc = &self.shared.lock().doc;
        let all = frames(doc);
        let range = animation::played(doc.animation.as_ref(), all.len());
        held_indices(doc, all.get(range).unwrap_or_default())
    }

    /// Gives an artwork opened to be looked at, with no window, the app's device and its canvas,
    /// so its frames can be drawn (`animation_frame`). False if either can't be had, or another
    /// preview is asked for meanwhile (its frames are none from then on). Slow: call it off the main
    /// thread.
    pub fn draw_without_window(&self) -> bool {
        crate::device::warm_gpu();
        if self.shared.lock().canvas.is_some() {
            return true;
        }
        let exports = &self.shared.exports;
        let stop = || exports.called_off();
        let Some(turn) = crate::canvas_turns::turns().take(exports.preview(), exports.off(), &stop) else {
            return false;
        };
        // (one lost draws nothing)
        let gpu = crate::device::kept().clone().filter(|g| !g.is_lost());
        let mut st = self.shared.lock();
        if let Some(gpu) = &gpu {
            // (what the one before held given back first)
            let _ = gpu.wait();
        }
        st.gpu = gpu;
        st.turn = Some(turn);
        st.ensure_canvas_unless(&stop);
        let made = st.canvas.is_some();
        if !made {
            st.turn = None;
        }
        drop(st);
        if made {
            self.shared.lay_opened(&stop);
        }
        made
    }

    /// How many frames the animation plays (a background or foreground frame is not one of them).
    pub fn animation_frame_count(&self) -> u32 {
        u32::try_from(played(&self.shared.lock().doc).len()).unwrap_or(u32::MAX)
    }

    /// Played frame `index` (bottom first) with a background frame under it and a foreground
    /// frame over it, straight alpha, scaled to fit `max_side` (0: full size), over the background
    /// unless `transparent`; none if there is no such frame.
    pub fn animation_frame(&self, index: u32, transparent: bool, max_side: u32) -> Option<ThumbnailImage> {
        // (its preview wanted no more)
        if self.shared.exports.called_off() {
            return None;
        }
        let unit = played(&self.shared.lock().doc).get(usize::try_from(index).ok()?).copied()?;
        match self.render_frame(unit, transparent, max_side) {
            Ok((width, height, rgba)) => Some(ThumbnailImage { width, height, rgba }),
            Err(e) => {
                log::warn!("animation frame: {e}");
                None
            }
        }
    }

    /// The animation as a looping GIF at `path`, `fps` frames a second, scaled to fit
    /// `max_side` (0: full size); `dither` spreads the palette's error, `per_frame_palette`
    /// gives each frame a palette of its own (else they share one made from them all),
    /// `transparent` leaves the background out.
    #[allow(clippy::too_many_arguments)]
    pub fn export_gif(
        &self,
        path: String,
        max_side: u32,
        fps: f32,
        dither: bool,
        per_frame_palette: bool,
        transparent: bool,
    ) -> Result<(), MobileError> {
        self.export_gif_threshold(path, max_side, fps, dither, per_frame_palette, transparent, 0.5)
    }

    /// As [`CanvasSession::export_gif`], a pixel kept (the rest left clear) where it is at least
    /// `alpha_threshold` (0..1) opaque: half at 0.5, as `export_gif` keeps them.
    #[allow(clippy::too_many_arguments)]
    pub fn export_gif_threshold(
        &self,
        path: String,
        max_side: u32,
        fps: f32,
        dither: bool,
        per_frame_palette: bool,
        transparent: bool,
        alpha_threshold: f32,
    ) -> Result<(), MobileError> {
        let run = self.begin_export("animated GIF");
        let cut = gif_alpha_cut(alpha_threshold);
        let made = self.write_gif(&run, &path, max_side, fps, dither, per_frame_palette, transparent, cut);
        run.end(made, |_| crate::project::file_said(&path))
    }

    /// The animation as a looping animated PNG at `path`, `fps` frames a second, scaled to fit
    /// `max_side` (0: full size), `transparent` leaving the background out.
    pub fn export_apng(&self, path: String, max_side: u32, fps: f32, transparent: bool) -> Result<(), MobileError> {
        let run = self.begin_export("animated PNG");
        let made = self.write_apng(&run, &path, max_side, fps, transparent);
        run.end(made, |_| crate::project::file_said(&path))
    }
}

impl CanvasSession {
    #[allow(clippy::too_many_arguments)]
    fn write_gif(
        &self,
        run: &crate::export_run::ExportRun<'_>,
        path: &str,
        max_side: u32,
        fps: f32,
        dither: bool,
        per_frame_palette: bool,
        transparent: bool,
        cut: u8,
    ) -> Result<(), MobileError> {
        let units = sequence(&self.shared.lock().doc);
        run.say(&format!("{} frames, {} at most", units.len(), max_side));
        let delay = (100.0 / fps.clamp(0.1, 100.0)).round() as u16;
        // the frames made take it to 0.95 (sharing a palette, its look at them to 0.45 first), the
        // file written to 1
        self.exported(0.0);
        let (mut gif, start): (Option<GifWriter>, f32) = if per_frame_palette {
            (None, 0.0)
        } else {
            (self.shared_palette_gif(run, &units, transparent, max_side, cut)?, 0.45)
        };
        // drawn a few at a time (a frame to a core, as many as fit in GIF_BATCH_BYTES), each few
        // made into the GIF's frames side by side, then added in order
        let mut next = 0;
        let mut few = 1;
        while next < units.len() {
            run.stage("drawing and encoding frames", format!("{} of {}", next + 1, units.len()))?;
            let frames = units
                .iter()
                .skip(next)
                .take(few)
                .map(|&unit| self.gif_frame(unit, transparent, max_side, cut))
                .collect::<Result<Vec<_>, _>>()?;
            next += frames.len();
            let Some(&(w, h, _)) = frames.first() else { break };
            let frame_bytes = (w as usize * h as usize * 4).max(1);
            few = (GIF_BATCH_BYTES / frame_bytes).clamp(1, menrva_engine::par::cores());
            let writer = gif.get_or_insert_with(|| GifWriter::new(w, h));
            let made = {
                let writer = &*writer;
                menrva_engine::par::side_by_side(&frames, |(_, _, rgba)| {
                    writer.encoded_frame(rgba, delay.max(1), dither)
                })
            };
            for ((_, _, rgba), frame) in frames.iter().zip(made) {
                let frame = frame.unwrap_or_else(|| writer.encoded_frame(rgba, delay.max(1), dither));
                writer.add_encoded(&frame);
            }
            self.exported(start + (0.95 - start) * next as f32 / units.len() as f32);
        }
        run.stage("finishing the file", "")?;
        let bytes =
            gif.ok_or_else(|| file_error(crate::message!("saving"), crate::tr("there are no frames")))?.finish();
        run.stage("writing", "")?;
        write_atomically(Path::new(path), |f| {
            crate::storage::write(f, &bytes).map_err(|e| file_error(crate::message!("saving"), e))
        })?;
        self.exported(1.0);
        Ok(())
    }

    fn write_apng(
        &self,
        run: &crate::export_run::ExportRun<'_>,
        path: &str,
        max_side: u32,
        fps: f32,
        transparent: bool,
    ) -> Result<(), MobileError> {
        let units = sequence(&self.shared.lock().doc);
        run.say(&format!("{} frames, {} at most", units.len(), max_side));
        let count = u32::try_from(units.len()).unwrap_or(u32::MAX);
        let Some((&first, rest)) = units.split_first() else {
            return Err(file_error(crate::message!("saving"), crate::tr("there are no frames")));
        };
        // as the GIF's: the frames to 0.95, the file to 1
        self.exported(0.0);
        let made = |k: usize| self.exported(0.95 * k as f32 / count.max(1) as f32);
        run.stage("drawing and writing frames", format!("1 of {count}"))?;
        let (w, h, rgba) = self.render_frame(first, transparent, max_side)?;
        // a frame lasts 1/fps seconds, in thousandths
        let delay = (1000.0 / fps.clamp(0.1, 1000.0)).round().clamp(1.0, 65535.0) as u16;
        write_atomically(Path::new(path), |f| {
            let out = fs::File::create(f).map_err(|e| file_error(crate::message!("saving"), e))?;
            let mut encoder = png::Encoder::new(BufWriter::new(out), w, h);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.set_compression(png::Compression::Fast);
            encoder.set_animated(count, 0).map_err(|e| file_error(crate::message!("saving"), e))?;
            encoder.set_frame_delay(delay, 1000).map_err(|e| file_error(crate::message!("saving"), e))?;
            let mut writer = encoder.write_header().map_err(|e| file_error(crate::message!("saving"), e))?;
            writer.write_image_data(&rgba).map_err(|e| file_error(crate::message!("saving"), e))?;
            made(1);
            for (k, &unit) in rest.iter().enumerate() {
                run.stage("drawing and writing frames", format!("{} of {count}", k + 2))?;
                let (fw, fh, frame) = self.render_frame(unit, transparent, max_side)?;
                if (fw, fh) != (w, h) {
                    return Err(file_error(crate::message!("saving"), crate::tr("the frames differ in size")));
                }
                writer.write_image_data(&frame).map_err(|e| file_error(crate::message!("saving"), e))?;
                made(k + 2);
            }
            writer.finish().map_err(|e| file_error(crate::message!("saving"), e))
        })?;
        self.exported(1.0);
        Ok(())
    }
}

impl CanvasSession {
    /// A GIF writer whose frames share one palette, made from a sample of every frame's pixels
    /// (each drawn once for it); none when there are no frames.
    fn shared_palette_gif(
        &self,
        run: &crate::export_run::ExportRun<'_>,
        units: &[LayerId],
        transparent: bool,
        max_side: u32,
        cut: u8,
    ) -> Result<Option<GifWriter>, MobileError> {
        // a held frame is drawn once, however many places it holds
        let mut seen = std::collections::HashSet::new();
        let units: Vec<LayerId> = units.iter().copied().filter(|u| seen.insert(*u)).collect();
        // about as many sampled pixels in all as a single frame's palette looks at
        let per_frame = (GIF_PALETTE_SAMPLES / units.len().max(1)).max(256);
        let mut samples: Vec<[u8; 4]> = Vec::new();
        let mut size = None;
        for (k, &unit) in units.iter().enumerate() {
            run.stage("making the palette", format!("{} of {}", k + 1, units.len()))?;
            let (w, h, rgba) = self.gif_frame(unit, transparent, max_side, cut)?;
            size.get_or_insert((w, h));
            let pixels = rgba.as_chunks::<4>().0;
            let step = (pixels.len() / per_frame).max(1);
            samples.extend(pixels.iter().step_by(step).filter(|p| p[3] >= 128));
            self.exported(0.45 * (k + 1) as f32 / units.len() as f32);
        }
        Ok(size.map(|(w, h)| GifWriter::shared(w, h, &samples)))
    }

    /// [`CanvasSession::render_frame`] for a GIF: with the background left out, each pixel at
    /// least `cut` opaque made whole and the rest clear (a GIF keeps those half opaque or more).
    fn gif_frame(
        &self,
        unit: LayerId,
        transparent: bool,
        max_side: u32,
        cut: u8,
    ) -> Result<(u32, u32, Vec<u8>), MobileError> {
        let (w, h, mut rgba) = self.render_frame(unit, transparent, max_side)?;
        if transparent && cut != GIF_HALF_CUT {
            for p in rgba.as_chunks_mut::<4>().0 {
                p[3] = if p[3] >= cut { 255 } else { 0 };
            }
        }
        Ok((w, h, rgba))
    }

    /// `unit` with a background and a foreground frame and no other (the background too unless
    /// `transparent`), straight alpha, scaled to fit `max_side` (0: full size). The canvas shows
    /// the whole picture again afterwards.
    fn render_frame(
        &self,
        unit: LayerId,
        transparent: bool,
        max_side: u32,
    ) -> Result<(u32, u32, Vec<u8>), MobileError> {
        let (w, h, rgba) = {
            let mut guard = self.shared.lock();
            let st = &mut *guard;
            st.finish_stroke();
            st.settle();
            let mut doc = st.doc.clone();
            let with = shown_with_each(&doc);
            for id in doc.members(None) {
                if id != unit && !with.contains(&id) {
                    doc.set_visible(id, false);
                }
            }
            if transparent {
                doc.background_visible = false;
            }
            let (w, h) = (doc.width(), doc.height());
            let (Some(canvas), Some(gpu)) = (st.canvas.as_mut(), st.gpu.as_ref()) else {
                return Err(file_error(
                    crate::message!("reading the picture"),
                    crate::tr("the canvas is not shown yet"),
                ));
            };
            // drawn as playing shows it: the frame plain, not an onion skin of the current one
            let playing = canvas.play_frame();
            canvas.set_play_frame(frames(&doc).iter().position(|f| *f == unit));
            canvas.invalidate();
            canvas.render_finished(gpu, &mut doc);
            let rgba = canvas.read_composite(gpu);
            canvas.set_play_frame(playing);
            canvas.invalidate();
            canvas.render(gpu, &mut st.doc, None);
            self.shared.frame(st);
            (w, h, rgba.map_err(|e| file_error(crate::message!("reading the picture"), e))?)
        };
        let side = if max_side == 0 { w.max(h) } else { max_side.min(w.max(h)) };
        Ok(thumbnail(&rgba, w, h, side))
    }
}

/// How playing goes on after the last frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum AnimationPlayback {
    Loop,
    PingPong,
    OneShot,
}

/// Animation Assist's settings, as the panel shows them.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct AnimationSettings {
    pub fps: u32,
    pub onion_frames: u32,
    pub onion_opacity: f32,
    pub playback: AnimationPlayback,
    pub blend_primary: bool,
    /// The onion skins' colours before and after the current frame, sRGB 0..1.
    pub before: Vec<f32>,
    pub after: Vec<f32>,
    pub background: bool,
    pub foreground: bool,
    /// Page Assist rather than Animation Assist.
    pub pages: bool,
}

impl From<&Animation> for AnimationSettings {
    fn from(a: &Animation) -> AnimationSettings {
        AnimationSettings {
            fps: a.fps,
            onion_frames: a.onion_frames,
            onion_opacity: a.onion_opacity,
            playback: match a.playback {
                Playback::Loop => AnimationPlayback::Loop,
                Playback::PingPong => AnimationPlayback::PingPong,
                Playback::OneShot => AnimationPlayback::OneShot,
            },
            blend_primary: a.blend_primary,
            before: a.before.to_vec(),
            after: a.after.to_vec(),
            background: a.background,
            foreground: a.foreground,
            pages: a.pages,
        }
    }
}

#[uniffi::export]
impl CanvasSession {
    /// Turns Animation Assist on (its settings as they start) or off, as an undo step.
    pub fn set_animation_assist(&self, on: bool) -> bool {
        self.set_assist(on, false)
    }

    /// Turns Page Assist on or off, as an undo step.
    pub fn set_page_assist(&self, on: bool) -> bool {
        self.set_assist(on, true)
    }
}

impl CanvasSession {
    /// Animation or Page Assist on (the other off), or that one off.
    fn set_assist(&self, on: bool, pages: bool) -> bool {
        let changed = self
            .change(
                match (on, pages) {
                    (true, false) => crate::message!("show Animation Assist"),
                    (false, false) => crate::message!("hide Animation Assist"),
                    (true, true) => crate::message!("show Page Assist"),
                    (false, true) => crate::message!("hide Page Assist"),
                },
                |d| {
                    let now = d.animation.as_ref().is_some_and(|a| a.pages == pages);
                    (now != on).then(|| d.animation = on.then(|| Animation { pages, ..Animation::default() }))
                },
            )
            .is_some();
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        if let Some(c) = st.canvas.as_mut() {
            c.set_play_frame(None);
            c.invalidate();
        }
        self.shared.frame(st);
        changed
    }
}

#[uniffi::export]
impl CanvasSession {
    /// Animation Assist's settings while it is on.
    pub fn animation_settings(&self) -> Option<AnimationSettings> {
        self.shared.lock().doc.animation.as_ref().map(AnimationSettings::from)
    }

    /// Changes the settings (live, as sliders move).
    pub fn set_animation_settings(&self, s: AnimationSettings) {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let before = st.doc.animation.clone();
        let Some(a) = st.doc.animation.as_mut() else { return };
        let color = |v: &[f32], or: [f32; 3]| match v {
            [r, g, b] => [*r, *g, *b],
            _ => or,
        };
        *a = Animation {
            fps: s.fps,
            onion_frames: s.onion_frames,
            onion_opacity: s.onion_opacity,
            playback: match s.playback {
                AnimationPlayback::Loop => Playback::Loop,
                AnimationPlayback::PingPong => Playback::PingPong,
                AnimationPlayback::OneShot => Playback::OneShot,
            },
            blend_primary: s.blend_primary,
            before: color(&s.before, a.before),
            after: color(&s.after, a.after),
            background: s.background,
            foreground: s.foreground,
            holds: std::mem::take(&mut a.holds),
            pages: a.pages,
        }
        .repaired();
        // (no undo step, but there is something to save)
        if st.doc.animation != before {
            st.revision += 1;
        }
        if let Some(c) = st.canvas.as_mut() {
            c.invalidate();
        }
        self.shared.frame(st);
    }

    /// The frames' layers (top-level layers and groups), bottom first.
    pub fn animation_frames(&self) -> Vec<u64> {
        animation::frames(&self.shared.lock().doc).into_iter().map(|id| id.0).collect()
    }

    /// The frame holding the current layer.
    pub fn current_frame(&self) -> Option<u32> {
        animation::current_frame(&self.shared.lock().doc).and_then(|i| u32::try_from(i).ok())
    }

    /// Playing: frame `frame` shows alone; none goes back to drawing with onion skins.
    pub fn set_play_frame(&self, frame: Option<u32>) {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        if let Some(c) = st.canvas.as_mut() {
            c.set_play_frame(frame.and_then(|f| usize::try_from(f).ok()));
        }
        self.shared.frame(st);
    }

    /// Frame `id`'s picture over the whole canvas, fitted to `max_side` (premultiplied), for the
    /// timeline; none for a group with nothing showing or when there is none yet (see
    /// [`CanvasSession::frame_picture`], which tells the two apart).
    pub fn frame_thumbnail(&self, id: u64, max_side: u32) -> Option<ThumbnailImage> {
        match self.frame_picture(id, max_side) {
            FramePicture::Shown { picture } => Some(picture),
            FramePicture::Blank | FramePicture::NotYet => None,
        }
    }

    /// Frame `id`'s picture for the timeline, as [`CanvasSession::frame_thumbnail`] makes it; or
    /// that nothing of it shows; or that there is none yet: the artwork just opened, its canvas not
    /// made yet, or what was drawn still being laid. A picture asked for as the artwork opens comes
    /// before the canvas does: taken for none, the timeline stayed blank until the layers next
    /// changed (#445). The apps keep the picture they have and ask again shortly.
    pub fn frame_picture(&self, id: u64, max_side: u32) -> FramePicture {
        // each copy started under the lock and waited for once it is let go, so touches and frames
        // go on meanwhile (read after every stroke); beside the frames, once they have laid a heavy
        // stroke's end rather than all of it at once
        let (group, pending) = {
            let (mut guard, laid) = self.shared.lock_beside_frames();
            // (still laying it after a while, not yet: its layers are part laid, perhaps half laid
            // again, a picture that never showed)
            if !laid {
                return FramePicture::NotYet;
            }
            let st = &mut *guard;
            let id = LayerId(id);
            let Some(layer) = st.doc.layer(id) else { return FramePicture::Blank };
            let group = layer.kind == LayerKind::Group;
            let (Some(canvas), Some(gpu)) = (st.canvas.as_mut(), st.gpu.as_ref()) else {
                return FramePicture::NotYet;
            };
            canvas.render(gpu, &mut st.doc, None);
            let layers = if group { showing_in(&st.doc, id, 1.0) } else { vec![(id, 1.0)] };
            if layers.is_empty() {
                return FramePicture::Blank;
            }
            let mut pending = Vec::with_capacity(layers.len());
            for (layer, opacity) in layers {
                match canvas.start_layer_picture_as_laid(gpu, layer, max_side) {
                    Ok(p) => pending.push((p, opacity)),
                    Err(_) => return FramePicture::NotYet,
                }
            }
            (group, pending)
        };
        if !group {
            return match pending.into_iter().next().map(|(p, _)| p.pixels()) {
                Some(Ok(t)) => {
                    FramePicture::Shown { picture: ThumbnailImage { width: t.width, height: t.height, rgba: t.rgba } }
                }
                _ => FramePicture::NotYet,
            };
        }
        // a group's layers laid over one another at this size, with no regard to their blend
        // modes: rendering the group alone would composite the whole canvas twice for each frame
        let mut picture: Option<ThumbnailImage> = None;
        for (layer, opacity) in pending {
            let Ok(t) = layer.pixels() else { return FramePicture::NotYet };
            let p = picture.get_or_insert_with(|| ThumbnailImage {
                width: t.width,
                height: t.height,
                rgba: vec![0; t.rgba.len()],
            });
            if p.rgba.len() == t.rgba.len() {
                lay_over(&mut p.rgba, &t.rgba, opacity);
            }
        }
        picture.map_or(FramePicture::Blank, |picture| FramePicture::Shown { picture })
    }

    /// How many more frames the frame of layer `id` is held.
    pub fn frame_hold(&self, id: u64) -> u32 {
        self.shared.lock().doc.animation.as_ref().map_or(0, |a| a.hold(LayerId(id)))
    }

    /// Holds the frame of layer `id` so many more frames as its slider moves; `done` ends the drag
    /// (one undo step for the whole drag).
    pub fn change_frame_hold(&self, id: u64, frames: u32, done: bool) -> bool {
        self.change_live(crate::message!("hold frame length"), done, |d| {
            d.animation.as_mut().is_some_and(|a| {
                a.set_hold(LayerId(id), frames);
                true
            })
        })
    }

    /// Delete on a held place: the frame of layer `id` held one frame less.
    pub fn drop_held_frame(&self, id: u64) -> bool {
        self.change(crate::message!("hold frame length"), |d| {
            let a = d.animation.as_mut()?;
            let hold = a.hold(LayerId(id)).checked_sub(1)?;
            a.set_hold_exact(LayerId(id), hold);
            Some(())
        })
        .is_some()
    }

    /// Duplicate on a held place: from its `at`th held place (from 1) a copy of the frame of layer
    /// `id` takes over, held for what was left, and is made current; the frame holds up to there.
    /// Returns the copy; none past its hold, or with no room.
    pub fn split_held_frame(&self, id: u64, at: u32) -> Option<u64> {
        let hold = self.frame_hold(id);
        if at == 0 || at > hold {
            return None;
        }
        self.duplicated(id, crate::message!("split held frame"), |doc, copy| {
            if let Some(a) = doc.animation.as_mut() {
                a.set_hold_exact(LayerId(id), at - 1);
                a.set_hold_exact(copy, hold - at);
            }
        })
    }

    pub fn set_frame_hold(&self, id: u64, frames: u32) {
        if let Some(a) = self.shared.lock().doc.animation.as_mut() {
            a.set_hold(LayerId(id), frames);
        }
    }
}

/// The layers showing in group `id`, at any depth, bottom first, each with its opacity there
/// (`opacity` being the group's own surroundings').
fn showing_in(doc: &Document, id: LayerId, opacity: f32) -> Vec<(LayerId, f32)> {
    let mut shown = Vec::new();
    for member in doc.members(Some(id)) {
        let Some(layer) = doc.layer(member).filter(|l| l.visible) else { continue };
        if layer.kind == LayerKind::Group {
            shown.extend(showing_in(doc, member, opacity * layer.opacity));
        } else {
            shown.push((member, opacity * layer.opacity));
        }
    }
    shown
}

/// Premultiplied `top`, at `opacity`, laid over `under`.
fn lay_over(under: &mut [u8], top: &[u8], opacity: f32) {
    for (u, t) in under.as_chunks_mut::<4>().0.iter_mut().zip(top.as_chunks::<4>().0) {
        let [.., alpha] = *t;
        let keep = 1.0 - f32::from(alpha) / 255.0 * opacity;
        for (a, b) in u.iter_mut().zip(t) {
            *a = (f32::from(*b) * opacity + f32::from(*a) * keep).round().min(255.0) as u8;
        }
    }
}

/// A frame's picture for the timeline ([`CanvasSession::frame_picture`]).
#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum FramePicture {
    /// Its picture.
    Shown { picture: ThumbnailImage },
    /// Nothing of it shows: no picture.
    Blank,
    /// None yet (the canvas not made, or what was drawn still being laid): the picture shown kept,
    /// and asked for again shortly.
    NotYet,
}

/// A step of playing: the place in the sequence shown next, and the way it is going (1 forward,
/// -1 back).
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct PlayStep {
    pub at: u32,
    pub step: i32,
}

/// Where playing goes after place `at` of a sequence `len` long, moving `step`: on, round again
/// (Loop), turned back (Ping-Pong), or none once a single pass ends (One Shot, or one frame to
/// ping-pong).
#[uniffi::export]
pub fn animation_next_step(playback: AnimationPlayback, len: u32, at: u32, step: i32) -> Option<PlayStep> {
    let step = if step < 0 { -1 } else { 1 };
    let next = i64::from(at) + i64::from(step);
    if (0..i64::from(len)).contains(&next) {
        return Some(PlayStep { at: u32::try_from(next).ok()?, step });
    }
    match playback {
        AnimationPlayback::Loop if len > 0 => Some(PlayStep { at: 0, step }),
        AnimationPlayback::PingPong if len > 1 => {
            let back = i64::from(at) - i64::from(step);
            Some(PlayStep { at: u32::try_from(back).ok()?, step: -step })
        }
        _ => None,
    }
}

/// When the frame after one due at `due` is due while playing at `fps` frames a second, now being
/// `now` (both milliseconds on one clock): a frame's time after it, keeping the beat however late
/// the frame due came, or from now once it fell a whole frame behind (a hold-up then skips ahead
/// rather than rushing frames to catch up). Playing went from frame to frame a frame's time after
/// each was shown, so every frame shown late put the rest off and the beat wandered (#445).
#[uniffi::export]
pub fn animation_next_due(due: f64, now: f64, fps: u32) -> f64 {
    let frame = 1000.0 / f64::from(fps.max(1));
    let next = due + frame;
    if !next.is_finite() || !now.is_finite() || next <= now { now + frame } else { next }
}

/// The animated exports' frame rate slider: 0.1 to 60 frames a second, the rate growing as the
/// fraction along it to the power 2.4 (slow rates spread out at the start).
const EXPORT_FPS_LEAST: f32 = 0.1;
const EXPORT_FPS_MOST: f32 = 60.0;
const EXPORT_FPS_CURVE: f32 = 2.4;

/// `fps` as the slider shows it, and as the file is made at: in tenths under 1, whole from 1 up.
fn shown_fps(fps: f32) -> f32 {
    let fps = if fps.is_nan() { EXPORT_FPS_LEAST } else { fps.clamp(EXPORT_FPS_LEAST, EXPORT_FPS_MOST) };
    let tenths = (fps * 10.0).round() / 10.0;
    if tenths < 1.0 { tenths.max(EXPORT_FPS_LEAST) } else { fps.round() }
}

/// The frame rate an animated export's slider gives at `fraction` (0..1) along it, as shown.
#[uniffi::export]
pub fn export_fps_at(fraction: f32) -> f32 {
    let t = if fraction.is_nan() { 0.0 } else { fraction.clamp(0.0, 1.0) };
    shown_fps(EXPORT_FPS_LEAST + (EXPORT_FPS_MOST - EXPORT_FPS_LEAST) * t.powf(EXPORT_FPS_CURVE))
}

/// Where along the slider (0..1) frame rate `fps` sits.
#[uniffi::export]
pub fn export_fps_fraction(fps: f32) -> f32 {
    let fps = if fps.is_nan() { EXPORT_FPS_LEAST } else { fps.clamp(EXPORT_FPS_LEAST, EXPORT_FPS_MOST) };
    ((fps - EXPORT_FPS_LEAST) / (EXPORT_FPS_MOST - EXPORT_FPS_LEAST)).powf(1.0 / EXPORT_FPS_CURVE)
}

/// The slider's value for frame rate `fps`: "0.5" under 1, "11" from 1 up.
#[uniffi::export]
pub fn export_fps_label(fps: f32) -> String {
    let fps = shown_fps(fps);
    if fps < 1.0 { format!("{fps:.1}") } else { format!("{fps:.0}") }
}

/// A frame rate as a ratio, `frames` every `seconds` (0.1 a second: 1 every 10), so a video's
/// frame times can be worked out exactly.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct FrameRate {
    pub frames: u32,
    pub seconds: u32,
}

impl FrameRate {
    /// When frame `index` starts, in `per_second` units of a second (rounded down).
    pub fn time_of(self, index: u64, per_second: u64) -> u64 {
        let t = u128::from(index) * u128::from(per_second) * u128::from(self.seconds) / u128::from(self.frames.max(1));
        u64::try_from(t).unwrap_or(u64::MAX)
    }
}

/// `fps` frames a second as a ratio, to a thousandth of a frame (at least a frame in 1000 seconds,
/// at most 1000 frames a second).
#[uniffi::export]
pub fn frame_rate(fps: f32) -> FrameRate {
    let fps = if fps.is_nan() { 1.0 } else { fps.clamp(0.001, 1000.0) };
    let thousandths = ((fps * 1000.0).round() as u32).max(1);
    let (mut a, mut b) = (thousandths, 1000);
    while b != 0 {
        (a, b) = (b, a % b);
    }
    FrameRate { frames: thousandths / a, seconds: 1000 / a }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Same-artifact prior computation with every repeated slot searched.
    fn old_sequences(doc: &Document) -> (Vec<u32>, Vec<u32>, Vec<u32>, usize, usize) {
        let all = animation::frames(doc);
        let played = all.get(animation::played(doc.animation.as_ref(), all.len())).unwrap_or_default();
        let timeline = held(doc, all.clone());
        let play = held(doc, played.to_vec());
        let mut timeline_comparisons = 0;
        let sequence = timeline
            .iter()
            .filter_map(|id| {
                all.iter().position(|f| {
                    timeline_comparisons += 1;
                    f == id
                })
            })
            .filter_map(|i| u32::try_from(i).ok())
            .collect();
        let mut play_comparisons = 0;
        let order = play
            .iter()
            .filter_map(|id| {
                played.iter().position(|f| {
                    play_comparisons += 1;
                    f == id
                })
            })
            .filter_map(|i| u32::try_from(i).ok())
            .collect();
        let membership: std::collections::HashSet<_> = played.iter().copied().collect();
        let places = timeline
            .iter()
            .enumerate()
            .filter(|(_, id)| membership.contains(id))
            .filter_map(|(at, _)| u32::try_from(at).ok())
            .collect();
        (sequence, order, places, timeline_comparisons, play_comparisons)
    }

    /// Load the same serialized hold representation as existing native art:
    /// do not use the authored slider to manufacture a 120-extra-frame hold.
    fn native_long_hold_artwork(mut doc: Document, frame: LayerId) -> Document {
        doc.animation = Some(Animation { holds: vec![(frame, 120)], ..Default::default() });
        serde_json::from_slice::<Document>(&serde_json::to_vec(&doc).unwrap()).unwrap().repaired()
    }

    #[test]
    fn native_long_imported_hold_split_drop_and_history_preserve_duration() {
        let gpu = menrva_gpu::Gpu::headless().expect("actual imported animation GPU");
        let mut doc = Document::new(24, 24);
        let first = doc.current();
        let last = doc.add_layer();
        let s = CanvasSession::with_document(native_long_hold_artwork(doc, first), String::new(), Vec::new());
        s.use_gpu(gpu);
        s.show_in(120, 120);
        let initial = [&[0; 121][..], &[1]].concat();
        assert_eq!(s.animation_frames(), [first.0, last.0]);
        assert_eq!(s.frame_hold(first.0), 120);
        assert_eq!(s.animation_sequence(), initial);

        // Long remainder on either side; the formerly clamped setter lost 59
        // slots in each case. Both history directions must preserve duration.
        for at in [1, 120] {
            let copy = s.split_held_frame(first.0, at).unwrap();
            let split = [vec![0; at as usize], vec![1; 121 - at as usize], vec![2]].concat();
            assert_eq!(s.animation_frames(), [first.0, copy, last.0]);
            assert_eq!((s.frame_hold(first.0), s.frame_hold(copy)), (at - 1, 120 - at));
            assert_eq!(s.animation_sequence(), split);
            s.undo();
            assert_eq!(s.animation_frames(), [first.0, last.0]);
            assert_eq!(s.frame_hold(first.0), 120);
            assert_eq!(s.animation_sequence(), initial);
            s.redo();
            assert_eq!(s.animation_frames(), [first.0, copy, last.0]);
            assert_eq!(s.animation_sequence(), split);
            s.undo();
            assert_eq!(s.animation_sequence(), initial);
        }
        assert!(s.split_held_frame(first.0, 0).is_none());
        assert!(s.split_held_frame(first.0, 121).is_none());
        assert_eq!(s.animation_sequence(), initial);
        assert!(s.drop_held_frame(first.0));
        let dropped = [&[0; 120][..], &[1]].concat();
        assert_eq!(s.frame_hold(first.0), 119);
        assert_eq!(s.animation_sequence(), dropped);
        s.undo();
        assert_eq!(s.frame_hold(first.0), 120);
        assert_eq!(s.animation_sequence(), initial);
        s.redo();
        assert_eq!(s.frame_hold(first.0), 119);
        assert_eq!(s.animation_sequence(), dropped);
        s.undo();
        // The ordinary authored UI API remains restricted to 60 extras.
        assert!(s.change_frame_hold(first.0, 120, true));
        assert_eq!(s.frame_hold(first.0), 60);
        s.undo();
        assert_eq!(s.animation_sequence(), initial);
        s.set_frame_hold(first.0, 120);
        assert_eq!(s.frame_hold(first.0), 60);
    }

    #[test]
    fn native_long_imported_group_hold_survives_flatten_and_history() {
        let gpu = menrva_gpu::Gpu::headless().expect("actual group animation GPU");
        let mut doc = Document::new(24, 24);
        let top = doc.add_layer();
        let group = doc.combine_down(top).unwrap();
        assert!(doc.set_current(group));
        let last = doc.add_layer();
        let s = CanvasSession::with_document(native_long_hold_artwork(doc, group), String::new(), Vec::new());
        s.use_gpu(gpu);
        s.show_in(120, 120);
        let sequence = [&[0; 121][..], &[1]].concat();
        assert_eq!(s.animation_frames(), [group.0, last.0]);
        assert_eq!(s.animation_sequence(), sequence);
        let flat = s.flatten_group(group.0).unwrap();
        assert_eq!(s.animation_frames(), [flat, last.0]);
        assert_eq!(s.frame_hold(flat), 120);
        assert_eq!(s.animation_sequence(), sequence);
        s.undo();
        assert_eq!(s.animation_frames(), [group.0, last.0]);
        assert_eq!(s.frame_hold(group.0), 120);
        assert_eq!(s.animation_sequence(), sequence);
        s.redo();
        assert_eq!(s.animation_frames(), [flat, last.0]);
        assert_eq!(s.frame_hold(flat), 120);
        assert_eq!(s.animation_sequence(), sequence);
    }

    #[test]
    fn native_desktop_compact_animation_imported_holds_are_exact_and_bounded() {
        let mut doc = Document::new(8, 8);
        let first = doc.current();
        let second = doc.add_layer();
        let third = doc.add_layer();
        let fourth = doc.add_layer();
        let fifth = doc.add_layer();
        let prefix = 1_u64 << 24;
        doc.animation = Some(Animation {
            background: true,
            foreground: true,
            holds: vec![(first, (prefix - 1) as u32), (third, u32::MAX)],
            ..Default::default()
        });
        let doc = serde_json::from_slice::<Document>(&serde_json::to_vec(&doc).unwrap()).unwrap().repaired();
        let session = CanvasSession::with_document(doc.clone(), String::new(), Vec::new());
        let snapshot = session.desktop_animation_snapshot().unwrap();
        assert_eq!(snapshot.topology.frames(), [first.0, second.0, third.0, fourth.0, fifth.0]);
        let third_start = prefix + 1;
        let fourth_start = third_start + u64::from(u32::MAX) + 1;
        assert_eq!(snapshot.slots.len(), fourth_start + 2);
        assert_eq!(snapshot.slots.runs.len(), 5);
        assert_eq!(snapshot.slots.get(prefix - 1), Some(0));
        assert_eq!(snapshot.slots.get(prefix), Some(1));
        assert_eq!(snapshot.slots.get(prefix + 1), Some(2));
        assert_eq!(snapshot.slots.first_and_count(2), Some((third_start, 1 + u64::from(u32::MAX))));
        assert_eq!(snapshot.slots.get(fourth_start - 1), Some(2));
        assert_eq!(snapshot.slots.get(fourth_start), Some(3));
        assert_eq!(snapshot.slots.get(fourth_start + 1), Some(4));
        assert_eq!(snapshot.slots.get(fourth_start + 2), None);
        let played = snapshot.played_slots();
        assert_eq!(played.runs.len(), 3);
        assert_eq!(played.len(), 3 + u64::from(u32::MAX));
        assert_eq!(played.get(0), Some((prefix, 1)));
        assert_eq!(played.get(1), Some((third_start, 2)));
        assert_eq!(played.get(played.len() - 2), Some((fourth_start - 1, 2)));
        assert_eq!(played.get(played.len() - 1), Some((fourth_start, 3)));
        assert_eq!(played.get(played.len()), None);
        assert_eq!(session.shared.lock().doc, doc);
    }

    #[test]
    fn native_desktop_compact_card_range_seeks_once_and_preserves_actual_predecessors() {
        use std::ops::Range;
        let former = |slots: &DesktopAnimationSlots, range: Range<u64>| {
            let end = range.end.min(slots.len());
            let start = range.start.min(end);
            let mut previous = if start < end { start.checked_sub(1).and_then(|i| slots.get(i)) } else { None };
            (start..end)
                .map(|i| {
                    let frame = slots.get(i).unwrap();
                    let held = previous == Some(frame);
                    previous = Some(frame);
                    (i, frame, held)
                })
                .collect::<Vec<_>>()
        };
        let make = |slots: &DesktopAnimationSlots, range: Range<u64>| {
            SLOT_RANGE_WORK.with(|w| w.set((0, 0, 0)));
            let old = former(slots, range.clone());
            let (old_seeks, old_probes, old_advances) = SLOT_RANGE_WORK.with(std::cell::Cell::get);
            SLOT_RANGE_WORK.with(|w| w.set((0, 0, 0)));
            let new = slots.cards_in(range.clone()).collect::<Vec<_>>();
            let (new_seeks, new_probes, new_advances) = SLOT_RANGE_WORK.with(std::cell::Cell::get);
            assert_eq!(new, old, "{range:?}");
            assert_eq!(old_advances, 0);
            if old.is_empty() {
                assert_eq!((old_seeks, old_probes, new_seeks, new_probes, new_advances), (0, 0, 0, 0, 0));
            } else {
                assert_eq!(old_seeks, old.len() + usize::from(range.start > 0));
                assert_eq!(new_seeks, 1);
                assert!(new_advances <= old.len());
                if old_seeks > 1 {
                    assert!(old_probes > new_probes, "{range:?}: {old_probes} vs {new_probes}");
                } else {
                    assert_eq!(old_probes, new_probes);
                }
            }
            (new, (old_seeks, old_probes), (new_seeks, new_probes, new_advances))
        };
        // 256 actual runs, 60 extra places each except one imported hold
        // beyond u32 total places. No expanded sequence is made here.
        let frames: Vec<u64> = (1..=256).collect();
        let mut holds = vec![60; frames.len()];
        holds[127] = u32::MAX;
        let slots = DesktopAnimationSlots::new(&frames, &holds).unwrap();
        let big = slots.first_and_count(127).unwrap().0;
        let after = big + 1 + u64::from(u32::MAX);
        assert!(after > u64::from(u32::MAX));
        let (cards, former, cursor) = make(&slots, big + (1_u64 << 24)..big + (1_u64 << 24) + 37);
        assert!(cards.iter().all(|&(_, frame, held)| frame == 127 && held));
        assert_eq!((former.0, cursor.0, cursor.2), (38, 1, 0));
        let (cards, _, cursor) = make(&slots, after - 3..after + 65);
        assert_eq!(cards[0], (after - 3, 127, true));
        assert_eq!(cards[3], (after, 128, false));
        assert_eq!(cards[4], (after + 1, 128, true));
        assert_eq!(cards[64], (after + 61, 129, false));
        assert_eq!(cursor.2, 2);
        for range in [
            0..0,
            0..1,
            0..64,
            60..64,
            big - 3..big + 4,
            after - 1..after,
            after..after + 1,
            after..after + 150,
            slots.len() - 4..slots.len() + 10,
            slots.len()..u64::MAX,
            Range { start: 7, end: 3 },
        ] {
            let _ = make(&slots, range);
        }

        // Duplicate IDs retain first-match identity even in separate runs;
        // adjacent runs of that same identity are still held as before.
        let duplicate = DesktopAnimationSlots::new(&[7, 9, 9, 5, 7], &[1, 0, 2, 0, 1]).unwrap();
        let (cards, _, _) = make(&duplicate, 3..9);
        assert_eq!(cards, [(3, 1, true), (4, 1, true), (5, 1, true), (6, 3, false), (7, 0, false), (8, 0, true)]);
        let empty = DesktopAnimationSlots::new(&[], &[]).unwrap();
        let _ = make(&empty, 0..u64::MAX);
    }

    #[test]
    fn native_desktop_compact_animation_duplicate_first_match_and_played_runs_match_expansion() {
        let ids = [4, 9, 4, 3];
        let holds = [2, 1, 2, 0];
        let slots = DesktopAnimationSlots::new(&ids, &holds).unwrap();
        let expanded = [0, 0, 0, 1, 1, 0, 0, 0, 3];
        assert_eq!(slots.len(), expanded.len() as u64);
        assert_eq!((0..slots.len()).map(|i| slots.get(i).unwrap()).collect::<Vec<_>>(), expanded);
        assert_eq!(slots.first_and_count(0), Some((0, 6)));
        assert_eq!(slots.first_and_count(1), Some((3, 2)));
        assert_eq!(slots.first_and_count(2), None);
        let snapshot = DesktopAnimationSnapshot {
            topology: DesktopAnimationTopology {
                frames: ids.to_vec(),
                holds: holds.to_vec(),
                played: 1..3,
                pages: false,
            },
            settings: AnimationSettings::from(&Animation::default()),
            current: Some(0),
            slots,
        };
        // Background is the same ID as a played occurrence: both exact
        // source occurrences still play, with the same first-match frame.
        let played = snapshot.played_slots();
        assert_eq!(
            (0..played.len()).map(|i| played.get(i).unwrap()).collect::<Vec<_>>(),
            [(0, 0), (1, 0), (2, 0), (3, 1), (4, 1), (5, 0), (6, 0), (7, 0)]
        );
        assert_eq!(played.runs.len(), 3);
    }

    #[test]
    fn native_desktop_animation_guard_refuses_stale_snapshot_under_actual_canvas_lock() {
        let gpu = menrva_gpu::Gpu::headless().expect("actual playback GPU");
        let s = CanvasSession::new(24, 24);
        s.use_gpu(gpu);
        s.show_in(120, 120);
        assert!(s.set_animation_assist(true));
        let first = s.animation_frames()[0];
        assert_ne!(s.add_frame(), 0);
        s.set_frame_hold(first, 3);
        let snapshot = s.desktop_animation_snapshot().unwrap();
        assert_eq!(
            (0..snapshot.slots.len()).map(|at| snapshot.slots.get(at).unwrap()).collect::<Vec<_>>(),
            s.animation_sequence().into_iter().map(|f| f as usize).collect::<Vec<_>>()
        );
        let played = snapshot.played_slots();
        let (places, indices): (Vec<_>, Vec<_>) = (0..played.len()).map(|at| played.get(at).unwrap()).unzip();
        assert_eq!(places, s.animation_played_places().into_iter().map(u64::from).collect::<Vec<_>>());
        assert_eq!(indices, [0, 0, 0, 0, 1]);
        assert!(s.set_desktop_play_frame(&snapshot.topology, 1));
        assert_eq!(s.shared.lock().canvas.as_ref().unwrap().play_frame(), Some(1));
        // An unrelated artwork edit does not revoke this exact topology.
        assert!(s.rename_layer(first, "New frame title".into()));
        assert!(s.set_desktop_play_frame(&snapshot.topology, 0));
        assert_eq!(s.shared.lock().canvas.as_ref().unwrap().play_frame(), Some(0));
        // Core validates the actual current hold values under the setter's
        // lock even when it changed after the UI snapshot was already read.
        s.set_frame_hold(first, 1);
        assert!(!s.set_desktop_play_frame(&snapshot.topology, 1));
        assert_eq!(s.shared.lock().canvas.as_ref().unwrap().play_frame(), Some(0));
        let current = s.desktop_animation_snapshot().unwrap();
        assert_ne!(current.topology, snapshot.topology);
        assert!(s.set_desktop_play_frame(&current.topology, 1));
        let mut settings = s.animation_settings().unwrap();
        settings.foreground = true;
        s.set_animation_settings(settings);
        assert!(!s.set_desktop_play_frame(&current.topology, 0));
        let current = s.desktop_animation_snapshot().unwrap();
        assert!(!s.set_desktop_play_frame(&current.topology, 1), "ineligible foreground cannot play");
        assert!(s.set_desktop_play_frame(&current.topology, 0));
        s.set_play_frame(None);
        assert_eq!(s.shared.lock().canvas.as_ref().unwrap().play_frame(), None);
    }

    #[test]
    fn native_animation_sequence_resolves_each_of_256_held_frames_once() {
        let mut doc = Document::new(2, 2);
        for _ in 1..256 {
            doc.add_layer();
        }
        let all = animation::frames(&doc);
        assert_eq!(all.len(), 256);
        let mut a = Animation { background: true, foreground: true, ..Default::default() };
        for &id in &all {
            a.set_hold(id, 60);
        }
        doc.animation = Some(a);
        let expected = old_sequences(&doc);
        assert_eq!(expected.0.len(), 256 * 61);
        assert_eq!(expected.1.len(), 254 * 61);
        assert_eq!(expected.2.len(), 254 * 61);
        assert_eq!(expected.3, 61 * (256 * 257 / 2));
        assert_eq!(expected.4, 61 * (254 * 255 / 2));
        let s = CanvasSession::with_document(doc.clone(), String::new(), Vec::new());
        SEQUENCE_WORK.with(|w| w.set((0, 0, 0)));
        assert_eq!(s.animation_sequence(), expected.0);
        assert_eq!(SEQUENCE_WORK.with(std::cell::Cell::get), (1, 256, 0));
        SEQUENCE_WORK.with(|w| w.set((0, 0, 0)));
        assert_eq!(s.animation_play_order(), expected.1);
        assert_eq!(SEQUENCE_WORK.with(std::cell::Cell::get), (1, 254, 0));
        SEQUENCE_WORK.with(|w| w.set((0, 0, 0)));
        assert_eq!(s.animation_played_places(), expected.2);
        assert_eq!(SEQUENCE_WORK.with(std::cell::Cell::get), (1, 0, 256));
        assert_eq!(s.shared.lock().doc, doc, "timeline queries must not change the document or holds");
        println!("ANIMATION_HELD_FRAME_INDEX_WORK_EXECUTED");
    }

    #[test]
    fn native_animation_sequence_first_duplicate_identity_and_group_membership_are_preserved() {
        let mut doc = Document::new(2, 2);
        let background = doc.current();
        let child = doc.add_layer();
        let other_child = doc.add_layer();
        assert!(doc.toggle_pick(child));
        let group = doc.group_chosen().unwrap();
        assert!(doc.set_current(group));
        let hidden = doc.add_layer();
        assert!(doc.set_visible(hidden, false));
        let duplicate = doc.add_layer();
        let foreground = doc.add_layer();
        // Native animation methods read the document under the same lock;
        // admit an unrepaired duplicate in this fixture only. The ordinary
        // document loader repairs duplicate IDs. Preserve its old first-match
        // and ID-membership semantics without relying on that repair.
        let mut raw = serde_json::to_value(&doc).unwrap();
        let layer = raw["layers"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|l| l["id"] == serde_json::json!(duplicate.0))
            .unwrap();
        layer["id"] = serde_json::json!(background.0);
        let mut doc: Document = serde_json::from_value(raw).unwrap();
        assert_eq!(animation::frames(&doc), [background, group, background, foreground]);
        assert!(!animation::frames(&doc).contains(&child));
        assert!(!animation::frames(&doc).contains(&other_child));
        assert!(!animation::frames(&doc).contains(&hidden));
        doc.animation = Some(Animation {
            background: true,
            foreground: true,
            holds: vec![(background, 2), (background, 59), (group, 1), (foreground, 61)],
            ..Default::default()
        });
        let s = CanvasSession::with_document(doc.clone(), String::new(), Vec::new());
        for background_on in [false, true] {
            for foreground_on in [false, true] {
                for pages in [false, true] {
                    {
                        let mut st = s.shared.lock();
                        let a = st.doc.animation.as_mut().unwrap();
                        a.background = background_on;
                        a.foreground = foreground_on;
                        a.pages = pages;
                    }
                    let exact = s.shared.lock().doc.clone();
                    let (sequence, order, places, _, _) = old_sequences(&exact);
                    assert_eq!(s.animation_sequence(), sequence);
                    assert_eq!(s.animation_play_order(), order);
                    assert_eq!(s.animation_played_places(), places);
                    // The duplicate in the middle maps to the first global
                    // index, and the first hold entry, not the later duplicate.
                    assert_eq!(&sequence[0..8], [0, 0, 0, 1, 1, 0, 0, 0]);
                    if background_on && foreground_on && !pages {
                        assert_eq!(order, [0, 0, 1, 1, 1]);
                        assert_eq!(places, (0..8).collect::<Vec<u32>>());
                    }
                    assert_eq!(s.shared.lock().doc, exact);
                }
            }
        }
        // No animation, a background-only frame and an empty/all-hidden
        // timeline all retain the exact old slot rules.
        let single = CanvasSession::with_document(Document::new(1, 1), String::new(), Vec::new());
        assert_eq!(single.animation_sequence(), [0]);
        assert_eq!(single.animation_play_order(), [0]);
        assert_eq!(single.animation_played_places(), [0]);
        single.shared.lock().doc.animation =
            Some(Animation { background: true, foreground: true, ..Default::default() });
        assert_eq!(single.animation_sequence(), [0]);
        assert!(single.animation_play_order().is_empty());
        assert!(single.animation_played_places().is_empty());
        let mut empty = Document::new(1, 1);
        assert!(empty.set_visible(empty.current(), false));
        let s = CanvasSession::with_document(empty, String::new(), Vec::new());
        assert!(s.animation_sequence().is_empty());
        assert!(s.animation_play_order().is_empty());
        assert!(s.animation_played_places().is_empty());
        println!("ANIMATION_SEQUENCE_DUPLICATE_FIRST_MATCH_EXECUTED");
    }

    #[test]
    fn a_layer_laid_over_keeps_what_shows_through_it() {
        // half-covering red at half strength, over solid blue
        let mut under = [0, 0, 255, 255];
        lay_over(&mut under, &[128, 0, 0, 128], 0.5);
        assert_eq!(under, [64, 0, 191, 255]);
        // over nothing it is itself
        let mut under = [0, 0, 0, 0];
        lay_over(&mut under, &[10, 20, 30, 40], 1.0);
        assert_eq!(under, [10, 20, 30, 40]);
    }

    #[test]
    fn the_export_frame_rate_slider_goes_from_a_tenth_to_sixty_slow_at_the_start() {
        assert_eq!(export_fps_at(0.0), 0.1);
        assert_eq!(export_fps_at(1.0), 60.0);
        // as measured along it
        for (fraction, fps) in [(0.125, 0.5), (0.25, 2.0), (0.375, 6.0), (0.5, 11.0), (0.56, 15.0), (0.75, 30.0)] {
            assert!((export_fps_at(fraction) - fps).abs() < 1e-6, "{fraction}: {}", export_fps_at(fraction));
        }
        // past the ends it stays at them
        assert_eq!(export_fps_at(-1.0), 0.1);
        assert_eq!(export_fps_at(2.0), 60.0);
        assert_eq!(export_fps_at(f32::NAN), 0.1);
    }

    #[test]
    fn a_frame_rate_put_on_the_slider_reads_back_the_same() {
        // the screen opens at the artwork's own rate
        for fps in [0.1, 0.3, 0.5, 0.9, 1.0, 2.0, 12.0, 15.0, 24.0, 30.0, 59.0, 60.0] {
            assert!((export_fps_at(export_fps_fraction(fps)) - fps).abs() < 1e-5, "{fps}");
        }
        assert_eq!(export_fps_fraction(0.1), 0.0);
        assert!((export_fps_fraction(60.0) - 1.0).abs() < 1e-6);
        assert!((export_fps_fraction(15.0) - 0.56).abs() < 0.005);
        assert_eq!(export_fps_fraction(100.0), export_fps_fraction(60.0));
    }

    #[test]
    fn the_frame_rate_shows_tenths_under_one_and_whole_from_one() {
        assert_eq!(export_fps_label(0.1), "0.1");
        assert_eq!(export_fps_label(0.5), "0.5");
        assert_eq!(export_fps_label(0.94), "0.9");
        assert_eq!(export_fps_label(0.96), "1");
        assert_eq!(export_fps_label(11.45), "11");
        assert_eq!(export_fps_label(60.0), "60");
        assert_eq!(export_fps_label(export_fps_at(0.125)), "0.5");
        assert_eq!(export_fps_label(export_fps_at(0.5)), "11");
        // what is shown is what the file is made at
        for i in 0..=1000 {
            let fps = export_fps_at(i as f32 / 1000.0);
            assert_eq!(export_fps_label(fps).parse::<f32>().unwrap(), fps);
        }
    }

    #[test]
    fn a_frame_rate_as_a_ratio_gives_exact_frame_times() {
        assert_eq!(frame_rate(0.1), FrameRate { frames: 1, seconds: 10 });
        assert_eq!(frame_rate(0.5), FrameRate { frames: 1, seconds: 2 });
        assert_eq!(frame_rate(0.3), FrameRate { frames: 3, seconds: 10 });
        assert_eq!(frame_rate(15.0), FrameRate { frames: 15, seconds: 1 });
        assert_eq!(frame_rate(60.0), FrameRate { frames: 60, seconds: 1 });
        // at 0.1 a frame lasts ten seconds, in 100 ns units
        let slow = frame_rate(0.1);
        assert_eq!(slow.time_of(1, 10_000_000), 100_000_000);
        assert_eq!(slow.time_of(7, 1_000_000), 70_000_000);
        // no drift over many frames
        assert_eq!(frame_rate(0.3).time_of(3000, 1000), 10_000_000);
        assert_eq!(frame_rate(15.0).time_of(15, 1_000_000), 1_000_000);
        assert_eq!(frame_rate(0.0).seconds, 1000);
    }

    fn run(playback: AnimationPlayback, len: u32, steps: usize) -> Vec<u32> {
        let mut shown = vec![0];
        let (mut at, mut step) = (0, 1);
        for _ in 0..steps {
            let Some(next) = animation_next_step(playback, len, at, step) else { break };
            (at, step) = (next.at, next.step);
            shown.push(at);
        }
        shown
    }

    #[test]
    fn playing_loops_turns_back_or_stops() {
        assert_eq!(run(AnimationPlayback::Loop, 3, 6), [0, 1, 2, 0, 1, 2, 0]);
        assert_eq!(run(AnimationPlayback::PingPong, 3, 6), [0, 1, 2, 1, 0, 1, 2]);
        assert_eq!(run(AnimationPlayback::OneShot, 3, 6), [0, 1, 2]);
        // one frame: looping shows it again and again; ping-pong and one shot stop
        assert_eq!(run(AnimationPlayback::Loop, 1, 2), [0, 0, 0]);
        assert_eq!(run(AnimationPlayback::PingPong, 1, 2), [0]);
        assert_eq!(animation_next_step(AnimationPlayback::Loop, 0, 0, 1), None);
    }
}
