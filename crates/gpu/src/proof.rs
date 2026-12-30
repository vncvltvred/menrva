//! Whether the GPU did a readback's work at all.
//!
//! A driver can refuse work it was sent and say nothing of it that wgpu passes on: Apple's refuses
//! what an app sends from the background, and gives up work that ran too long, while the
//! submission counts as done and the device as well. The buffer read back then holds what it held
//! before (nothing, or another layer's pixels), and a save would write that over the layer's file.
//! So each readback has a mark of its own copied in behind its pixels, by the same commands: found
//! there, the commands ran; not found, the readback fails.

use crate::Gpu;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};

/// How many words the marks are made of (two to a mark, so a buffer meets a mark again only after
/// 16 million readbacks).
const WORDS: u32 = 1 << 12;

/// How many bytes a mark takes behind what is read back.
pub(crate) const MARK_BYTES: u64 = 8;

/// The words belong to the readback pool. All pools on one device draw from one sequence.
#[derive(Default)]
pub(crate) struct Marks {
    words: OnceLock<wgpu::Buffer>,
    given: Arc<AtomicU32>,
}

impl Marks {
    pub(crate) fn for_preview(&self) -> Self {
        Self { words: OnceLock::new(), given: Arc::clone(&self.given) }
    }
}

/// The mark one readback should find at byte `at` of its buffer.
#[derive(Clone, Copy, Debug)]
pub struct Mark {
    at: u64,
    words: [u32; 2],
}

/// Word `i` of the marks: each another, none 0 (what a buffer never written holds).
fn word(i: u32) -> u32 {
    (i + 1).wrapping_mul(0x9E37_79B1)
}

impl Mark {
    /// Where the mark ends: how much of the buffer is to be mapped.
    pub(crate) fn end(self) -> u64 {
        self.at + MARK_BYTES
    }

    /// Whether `bytes`, the buffer from its start, hold the mark.
    pub(crate) fn found(self, bytes: &[u8]) -> bool {
        let at = usize::try_from(self.at).unwrap_or(usize::MAX);
        let expected = self.words.map(u32::to_le_bytes);
        bytes.get(at..).is_some_and(|rest| rest.starts_with(expected.as_flattened()))
    }
}

#[test]
fn readback_mark_requires_both_words_at_the_exact_offset() {
    let mark = Mark { at: 2, words: [0x0403_0201, 0x0807_0605] };
    let bytes = [99, 99, 1, 2, 3, 4, 5, 6, 7, 8, 99];
    assert!(mark.found(&bytes));
    assert!(!mark.found(&bytes[..9]));
    assert!(!Mark { at: u64::MAX, ..mark }.found(&bytes));
    for i in 2..10 {
        let mut wrong = bytes;
        wrong[i] ^= 1;
        assert!(!mark.found(&wrong));
    }
}

/// The exact marker read of a submitted interactive producer. The
/// callback owns only this generation's sender, never the artwork or
/// a newer generation. Its buffer cannot contain another receipt.
pub struct PendingProduction {
    buffer: wgpu::Buffer,
    mark: Mark,
    mapped: std::sync::mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>,
    submitted: std::time::Instant,
}

/// What a nonblocking look at a production receipt found.
pub enum ProductionPoll {
    Pending(PendingProduction),
    Proven,
}

impl PendingProduction {
    fn checked(self, mapped: Result<(), wgpu::BufferAsyncError>) -> Result<(), crate::GpuError> {
        mapped.map_err(|e| crate::GpuError::Readback(e.to_string()))?;
        let found = self
            .buffer
            .get_mapped_range(0..self.mark.end())
            .map(|bytes| self.mark.found(&bytes))
            .map_err(|e| crate::GpuError::Readback(e.to_string()));
        self.buffer.unmap();
        if found? {
            Ok(())
        } else {
            Err(crate::GpuError::Readback("the GPU did not prove the producer".into())) // i18n: literal
        }
    }

    /// Checks only the current receipt without waiting for unfinished work.
    pub fn poll(self, gpu: &Gpu) -> Result<ProductionPoll, crate::GpuError> {
        use std::sync::mpsc::TryRecvError;
        if gpu.is_lost() {
            return Err(crate::GpuError::Lost);
        }
        let result = match self.mapped.try_recv() {
            Err(TryRecvError::Empty) => {
                crate::poll(&gpu.device, wgpu::PollType::Poll)?;
                self.mapped.try_recv()
            }
            result => result,
        };
        match result {
            Ok(mapped) => self.checked(mapped).map(|()| ProductionPoll::Proven),
            Err(TryRecvError::Empty) if self.submitted.elapsed() < crate::WAIT_MOST => {
                Ok(ProductionPoll::Pending(self))
            }
            Err(e) => Err(crate::GpuError::Readback(e.to_string())),
        }
    }

    /// Explicit publication may wait for this already submitted producer.
    /// Uses the same bounded GPU poll and map grace as an ordinary readback.
    pub fn finish(self, gpu: &Gpu) -> Result<(), crate::GpuError> {
        if gpu.is_lost() {
            return Err(crate::GpuError::Lost);
        }
        crate::poll(&gpu.device, wgpu::PollType::wait_indefinitely())?;
        let mapped = self
            .mapped
            .recv_timeout(std::time::Duration::from_secs(10))
            .map_err(|e| crate::GpuError::Readback(e.to_string()))?;
        self.checked(mapped)
    }
}

impl Gpu {
    /// Submits a producer with its exact marker but does not wait. Only a
    /// later proven receipt permits publication; a preview can remain
    /// responsive while its producer is in flight.
    pub fn submit_pending_proof(
        &self,
        mut encoder: wgpu::CommandEncoder,
    ) -> Result<PendingProduction, crate::GpuError> {
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("interactive production proof"),
            size: MARK_BYTES,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mark = self
            .mark(&mut encoder, &buffer, 0)
            .ok_or_else(|| crate::GpuError::Readback("no room for interactive production proof".into()))?; // i18n: literal
        let (tx, mapped) = std::sync::mpsc::channel();
        encoder.map_buffer_on_submit(&buffer, wgpu::MapMode::Read, 0..mark.end(), move |r| {
            let _ = tx.send(r);
        });
        let submitted = std::time::Instant::now();
        self.queue.submit([encoder.finish()]);
        Ok(PendingProduction { buffer, mark, mapped, submitted })
    }

    /// Has `encoder` copy a mark into `buffer` at byte `at`, behind what is read back through it. None
    /// where the buffer has no room for one (its pixels alone as big as the device allows a buffer).
    pub(crate) fn mark(&self, encoder: &mut wgpu::CommandEncoder, buffer: &wgpu::Buffer, at: u64) -> Option<Mark> {
        if buffer.size() < at + MARK_BYTES {
            return None;
        }
        // (written as it is made, by the CPU: no work of the GPU's own that could be refused)
        let words = self.marks.words.get_or_init(|| {
            let made = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("readback marks"),
                size: u64::from(WORDS) * 4,
                usage: wgpu::BufferUsages::MAP_WRITE | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: true,
            });
            let bytes: Vec<u8> = (0..WORDS).flat_map(|i| word(i).to_le_bytes()).collect();
            match made.slice(..).get_mapped_range_mut() {
                Ok(mut to) => to.slice(..).copy_from_slice(&bytes),
                Err(e) => log::error!("the readbacks' marks: {e}"),
            }
            made.unmap();
            made
        });
        let n = self.marks.given.fetch_add(1, Ordering::Relaxed);
        let picked = [n % WORDS, (n / WORDS) % WORDS];
        for (to, i) in (0u64..).zip(picked) {
            encoder.copy_buffer_to_buffer(words, u64::from(i) * 4, buffer, at + to * 4, 4);
        }
        Some(Mark { at, words: picked.map(word) })
    }

    /// `size` bytes of a readback with room for its mark, where the device allows a buffer that big.
    pub(crate) fn marked_size(&self, size: u64) -> u64 {
        let marked = size.saturating_add(MARK_BYTES);
        if marked <= self.device.limits().max_buffer_size { marked } else { size }
    }

    /// Submits an already encoded producer and proves that its own
    /// commands ran before allowing a caller to adopt their output.
    /// Reads only its eight-byte marker, not the produced texture.
    /// A later successful submission by itself cannot prove this one.
    pub fn submit_proved(&self, mut encoder: wgpu::CommandEncoder) -> Result<(), crate::GpuError> {
        let buffer = self.readback_buffer(0);
        let mark = self
            .mark(&mut encoder, &buffer, 0)
            .ok_or_else(|| crate::GpuError::Readback("no room for the production proof".into()))?;
        self.queue.submit([encoder.finish()]);
        crate::canvas::Readback::started(self, buffer, 0, 0, 1, Some(mark)).pixels().map(|_| ())
    }

    /// Whether the GPU does the work it is sent, found by sending it some and waiting for it: to be
    /// asked before work whose loss would lose someone's (a save lays what strokes have left).
    pub fn takes_work(&self) -> Result<(), crate::GpuError> {
        let buffer = self.readback_buffer(4);
        let mut encoder =
            self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("does it work") });
        let mark = self.mark(&mut encoder, &buffer, 0);
        self.queue.submit([encoder.finish()]);
        crate::canvas::Readback::started(self, buffer, 0, 4, 4, mark).pixels().map(|_| ())
    }

    /// Refuses the work sent from now on (`on`), as Apple's driver does an app's in the background:
    /// it counts as done, nothing done and nothing said. For tests on other GPUs.
    #[doc(hidden)]
    pub fn refuse_work(&self, on: bool) {
        self.queue.refuse(on);
    }
}

#[test]
fn preview_readbacks_follow_the_canvas_and_keep_the_device_proof_sequence() {
    use menrva_engine::document::Document;
    let gpu = Gpu::headless().expect("preview readback device");
    // An unrelated readback already kept for the artwork must survive the sample.
    gpu.takes_work().unwrap();
    let artwork = gpu.readbacks.lock().unwrap().clone();
    assert!(!artwork.is_empty());
    let (pool, marks) = {
        let preview = gpu.for_brush_preview(None);
        assert!(gpu.same_device(&preview));
        assert!(!Arc::ptr_eq(&gpu.readbacks, &preview.readbacks));
        assert!(!Arc::ptr_eq(&gpu.marks, &preview.marks));
        assert!(Arc::ptr_eq(&gpu.marks.given, &preview.marks.given));
        assert!(preview.marks.words.get().is_none());
        let mut doc = Document::new(16, 16);
        let mut canvas = crate::Canvas::new(&preview, &doc).unwrap();
        let red = [255, 0, 0, 255].repeat(16 * 16);
        canvas.put_layer(doc.current(), red.clone());
        canvas.render(&preview, &mut doc, None);
        assert_eq!(canvas.read_composite(&preview).unwrap(), red);
        assert!(preview.marks.words.get().is_some());
        assert!(!preview.readbacks.lock().unwrap().is_empty());
        let pool = Arc::downgrade(&preview.readbacks);
        let marks = Arc::downgrade(&preview.marks);
        drop(preview);
        let next = gpu.for_brush_preview(Some(&canvas));
        assert!(pool.ptr_eq(&Arc::downgrade(&next.readbacks)));
        assert!(marks.ptr_eq(&Arc::downgrade(&next.marks)));
        // The same pooled bytes from the previous draw cannot certify a refused copy.
        gpu.refuse_work(true);
        let refused = canvas.read_composite(&next);
        gpu.refuse_work(false);
        assert!(matches!(refused, Err(crate::GpuError::Readback(_))));
        assert_eq!(canvas.read_composite(&next).unwrap(), red);
        (pool, marks)
    };
    assert!(pool.upgrade().is_none());
    assert!(marks.upgrade().is_none());
    assert_eq!(*gpu.readbacks.lock().unwrap(), artwork);
    gpu.takes_work().unwrap();
    assert_eq!(gpu.errors(), 0);
}
