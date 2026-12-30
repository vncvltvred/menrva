//! Frames as an MP4 video through the system's own encoder, as the Android app's VideoWriter does
//! with MediaCodec: H.264 or HEVC, at a frame rate (a fraction of a frame a second too, each
//! frame's time exact), the bit rate four bits a pixel a second (at least a megabit). On Windows that is Media Foundation; on a Mac AVFoundation; elsewhere the
//! system's ffmpeg, the frames piped to it raw (and read back from it the same way).

use std::path::Path;

use menrva_core::FrameRate;

/// What is said where videos are made and read with ffmpeg and it isn't installed.
pub const NO_FFMPEG: &str =
    menrva_core::message!("Making and opening videos needs ffmpeg: install it from your system's packages.");

/// `bits_per_pixel` bits a pixel a second, at least a megabit.
fn bit_rate(width: u32, height: u32, bits_per_pixel: u32) -> u32 {
    width.saturating_mul(height).saturating_mul(bits_per_pixel).max(1_000_000)
}

/// The size a video of a `width` × `height` picture is made at: fitted to `max_side`, even, and
/// as large as `fits` (the encoder taking it) allows, a tenth smaller at a time.
pub fn fit(width: u32, height: u32, max_side: u32, mut fits: impl FnMut(u32, u32) -> bool) -> Option<(u32, u32)> {
    let mut scale = (max_side as f32 / width.max(height).max(1) as f32).min(1.0);
    for _ in 0..40 {
        let w = (((width as f32 * scale) as u32) / 2 * 2).max(2);
        let h = (((height as f32 * scale) as u32) / 2 * 2).max(2);
        if fits(w, h) {
            return Some((w, h));
        }
        scale *= 0.9;
    }
    None
}

// The raw stream has no frame separators: a short or long generated RGBA
// buffer can shift every subsequent frame even if the encoder exits OK.
// Native RGB32 sample lengths also use u32. Validate the same full frame
// size before either native sample submission or raw pipe writes.
const BAD_RGBA_FRAME: &str = "a frame has the wrong RGBA byte length";

fn rgba_frame_bytes(width: u32, height: u32) -> Result<usize, String> {
    width
        .checked_mul(height)
        .and_then(|n| n.checked_mul(4))
        .filter(|&n| n != 0)
        .and_then(|n| usize::try_from(n).ok())
        .ok_or_else(|| "video frame size out of range".into())
}

fn exact_rgba_frame(generated: Option<Vec<u8>>, expected: usize) -> Result<Vec<u8>, String> {
    let rgba = generated.ok_or("a frame couldn't be drawn")?;
    if rgba.len() != expected {
        return Err(BAD_RGBA_FRAME.into());
    }
    Ok(rgba)
}

// The callback gives this writer its own Vec. Media Foundation and
// AVFoundation copy the bytes into their platform-owned sample buffers
// synchronously, so converting the uniquely owned allocation is sufficient.
#[cfg(any(windows, target_os = "macos", test))]
fn native_bgrx(rgba: &mut [u8]) {
    for [r, _, b, a] in rgba.as_chunks_mut::<4>().0 {
        std::mem::swap(r, b);
        *a = 255;
    }
}

/// Media Foundation's calls, unsafe as the system's COM interfaces are.
#[cfg(windows)]
#[allow(unsafe_code)]
mod system {
    use std::path::Path;

    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
    use windows::core::{GUID, HSTRING};

    use super::FrameRate;

    /// Media Foundation, started for as long as it is held.
    struct Started;

    impl Started {
        fn new() -> windows::core::Result<Started> {
            // this thread may already be in COM in another way: Media Foundation works either way
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            unsafe { MFStartup((MF_SDK_VERSION << 16) | MF_API_VERSION, MFSTARTUP_FULL)? };
            Ok(Started)
        }
    }

    impl Drop for Started {
        fn drop(&mut self) {
            let _ = unsafe { MFShutdown() };
        }
    }

    fn video_type(subtype: &GUID, width: u32, height: u32, rate: FrameRate) -> windows::core::Result<IMFMediaType> {
        let t = unsafe { MFCreateMediaType()? };
        unsafe {
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            t.SetGUID(&MF_MT_SUBTYPE, subtype)?;
            t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            t.SetUINT64(&MF_MT_FRAME_SIZE, (u64::from(width) << 32) | u64::from(height))?;
            t.SetUINT64(&MF_MT_FRAME_RATE, (u64::from(rate.frames.max(1)) << 32) | u64::from(rate.seconds.max(1)))?;
            t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1 << 32) | 1)?;
        }
        Ok(t)
    }

    /// The least width and height a video is offered to a GPU's encoder at: a smaller one is made
    /// by the system's encoder on the processor. A GPU's encoder can take a size on and then fail
    /// to make it as the video is finished (NVIDIA's makes nothing under about 146 × 50: a small
    /// canvas's video failed with 0x80004005), and a video that small is quick to encode anyway.
    const GPU_ENCODER_FROM: u32 = 256;

    /// Whether a `width` × `height` video is offered to a GPU's encoder (see [`GPU_ENCODER_FROM`]).
    pub(super) fn gpu_encoder_for(width: u32, height: u32) -> bool {
        width >= GPU_ENCODER_FROM && height >= GPU_ENCODER_FROM
    }

    /// A writer whose encoder takes `width` × `height` frames, the stream it writes, and Media
    /// Foundation kept started while it lives.
    pub struct Writer {
        writer: IMFSinkWriter,
        stream: u32,
        width: u32,
        height: u32,
        rate: FrameRate,
        written: u64,
        _started: Started,
    }

    impl Writer {
        pub fn new(
            out: &Path,
            width: u32,
            height: u32,
            rate: FrameRate,
            hevc: bool,
            bits: u32,
            key_every: Option<u32>,
        ) -> windows::core::Result<Writer> {
            let gpu = gpu_encoder_for(width, height);
            match Self::with(out, width, height, rate, hevc, bits, key_every, gpu) {
                // no encoder on the processor takes it (HEVC may have only a GPU's): a GPU's, as before
                Err(e) if !gpu => {
                    log::info!("the processor's encoder doesn't take {width} x {height} ({e}): a GPU's may");
                    Self::with(out, width, height, rate, hevc, bits, key_every, true)
                }
                made => made,
            }
        }

        /// [`Self::new`], offered to a GPU's encoder or not (`gpu`).
        #[allow(clippy::too_many_arguments)]
        fn with(
            out: &Path,
            width: u32,
            height: u32,
            rate: FrameRate,
            hevc: bool,
            bits: u32,
            key_every: Option<u32>,
            gpu: bool,
        ) -> windows::core::Result<Writer> {
            let started = Started::new()?;
            let mut attributes = None;
            unsafe { MFCreateAttributes(&mut attributes, 1)? };
            if let Some(a) = &attributes {
                unsafe { a.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, u32::from(gpu))? };
            }
            let url = HSTRING::from(out.as_os_str());
            let writer = unsafe { MFCreateSinkWriterFromURL(&url, None, attributes.as_ref())? };
            let subtype = if hevc { MFVideoFormat_HEVC } else { MFVideoFormat_H264 };
            let output = video_type(&subtype, width, height, rate)?;
            unsafe { output.SetUINT32(&MF_MT_AVG_BITRATE, super::bit_rate(width, height, bits))? };
            let stream = unsafe { writer.AddStream(&output)? };
            // the frames as 32-bit BGRX rows, top first; the writer converts them for the encoder
            let input = video_type(&MFVideoFormat_RGB32, width, height, rate)?;
            unsafe {
                input.SetUINT32(&MF_MT_DEFAULT_STRIDE, width * 4)?;
                // (the media type's own key frame spacing is passed over by every encoder tried)
                let mut asked = None;
                MFCreateAttributes(&mut asked, 1)?;
                match asked.filter(|_| key_every.is_some()) {
                    Some(asked) => {
                        asked.SetUINT32(&CODECAPI_AVEncMPVGOPSize, key_every.unwrap_or(0))?;
                        writer.SetInputMediaType(stream, &input, &asked).or_else(|e| {
                            log::info!("the encoder places its key frames itself: {e}");
                            writer.SetInputMediaType(stream, &input, None)
                        })?;
                    }
                    None => writer.SetInputMediaType(stream, &input, None)?,
                }
                writer.BeginWriting()?;
            }
            Ok(Writer { writer, stream, width, height, rate, written: 0, _started: started })
        }

        /// The next frame, `bgrx` rows top first (`width` × `height` × 4 bytes).
        pub fn frame(&mut self, bgrx: &[u8]) -> windows::core::Result<()> {
            let len = self.width * self.height * 4;
            let buffer = unsafe { MFCreateMemoryBuffer(len)? };
            unsafe {
                let mut data = std::ptr::null_mut();
                buffer.Lock(&mut data, None, None)?;
                let n = bgrx.len().min(len as usize);
                std::ptr::copy_nonoverlapping(bgrx.as_ptr(), data, n);
                buffer.Unlock()?;
                buffer.SetCurrentLength(len)?;
                let sample = MFCreateSample()?;
                sample.AddBuffer(&buffer)?;
                // when it starts and how long it lasts, in 100 ns units
                let at = |i: u64| i64::try_from(self.rate.time_of(i, 10_000_000)).unwrap_or(i64::MAX);
                sample.SetSampleTime(at(self.written))?;
                sample.SetSampleDuration(at(self.written + 1) - at(self.written))?;
                self.writer.WriteSample(self.stream, &sample)?;
            }
            self.written += 1;
            Ok(())
        }

        pub fn finish(self) -> windows::core::Result<()> {
            unsafe { self.writer.Finalize() }
        }
    }

    /// How a decoded frame's pixels lie: its height and stride (bytes; negative, the rows bottom
    /// first), and where the picture is within it and its size (a frame may be padded).
    #[derive(Clone, Copy)]
    struct Layout {
        height: u32,
        stride: i32,
        x0: u32,
        y0: u32,
        w: u32,
        h: u32,
    }

    impl Layout {
        /// The frames of type `t`; a picture size it doesn't say is `before`'s (fitted), else the
        /// whole frame.
        fn of(t: &IMFMediaType, before: Option<&Layout>) -> windows::core::Result<Layout> {
            let size = unsafe { t.GetUINT64(&MF_MT_FRAME_SIZE)? };
            let (width, height) = ((size >> 32) as u32, (size & 0xFFFF_FFFF) as u32);
            let stride = unsafe { t.GetUINT32(&MF_MT_DEFAULT_STRIDE) }.map_or(width as i32 * 4, |s| s as i32);
            let (mut x0, mut y0, mut w, mut h) = (0, 0, width, height);
            if let Some(b) = before {
                (x0, y0) = (b.x0.min(width), b.y0.min(height));
                (w, h) = (b.w.min(width - x0), b.h.min(height - y0));
            }
            let mut area = [0u8; 16];
            if unsafe { t.GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, &mut area, None) }.is_ok() {
                let int =
                    |at: usize| area.get(at..at + 4).and_then(|b| b.try_into().ok()).map_or(0, i32::from_le_bytes);
                let short =
                    |at: usize| area.get(at..at + 2).and_then(|b| b.try_into().ok()).map_or(0, i16::from_le_bytes);
                let (cx, cy) = (int(8), int(12));
                if cx > 0 && cy > 0 {
                    (x0, y0) = (short(2).max(0) as u32, short(6).max(0) as u32);
                    (w, h) = ((cx as u32).min(width - x0.min(width)), (cy as u32).min(height - y0.min(height)));
                }
            }
            Ok(Layout { height, stride, x0, y0, w, h })
        }
    }

    /// A video's frames read in order, from any of them on.
    pub struct Reader {
        reader: IMFSourceReader,
        layout: Layout,
        /// The frames as the decoder gives them (else as 32-bit BGRX), and how they become RGB.
        yuv: Option<super::Matrix>,
        rate: f64,
        // (last: Media Foundation stops once the reader is gone)
        _started: Started,
    }

    const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

    impl Reader {
        pub fn open(path: &Path) -> windows::core::Result<Reader> {
            let started = Started::new()?;
            let mut attributes = None;
            unsafe { MFCreateAttributes(&mut attributes, 1)? };
            if let Some(a) = &attributes {
                unsafe { a.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)? };
            }
            let url = HSTRING::from(path.as_os_str());
            let reader = unsafe { MFCreateSourceReaderFromURL(&url, attributes.as_ref())? };
            let rate = unsafe { reader.GetNativeMediaType(VIDEO, 0)?.GetUINT64(&MF_MT_FRAME_RATE) }.unwrap_or(0);
            let rate = (rate >> 32) as f64 / (rate & 0xFFFF_FFFF) as f64;
            // out as 32-bit BGRX, the reader converting
            let layout = Self::give(&reader, &MFVideoFormat_RGB32)?;
            let mut read = Reader { reader, layout, yuv: None, rate: super::rate_or_usual(rate), _started: started };
            // but as the decoder gives them where it can: which colours a video has is known only once
            // its first frame is decoded, and that conversion goes by its height alone
            read.skims();
            Ok(read)
        }

        /// How the video's YUV becomes RGB: as the video says or, where it doesn't, as `now` (else
        /// by its height, as the reader's own conversion has it).
        fn matrix(&self, now: Option<&IMFMediaType>) -> super::Matrix {
            let native = unsafe { self.reader.GetNativeMediaType(VIDEO, 0) }.ok();
            let says = |key: &GUID| {
                let of = |t: &IMFMediaType| unsafe { t.GetUINT32(key) }.ok().filter(|v| *v != 0);
                now.and_then(of).or_else(|| native.as_ref().and_then(of)).map(|v| v as i32)
            };
            let by_height = super::Matrix::by_height(self.layout.h);
            let standard = match says(&MF_MT_YUV_MATRIX) {
                Some(m) if m == MFVideoTransferMatrix_BT709.0 => super::Standard::Bt709,
                Some(m) if m == MFVideoTransferMatrix_BT601.0 => super::Standard::Bt601,
                Some(m) if m == MFVideoTransferMatrix_BT2020_10.0 || m == MFVideoTransferMatrix_BT2020_12.0 => {
                    super::Standard::Bt2020
                }
                _ => by_height.standard,
            };
            super::Matrix { standard, full: says(&MF_MT_VIDEO_NOMINAL_RANGE) == Some(MFNominalRange_0_255.0) }
        }

        /// The frames out as `subtype` from here on, and how they lie.
        fn give(reader: &IMFSourceReader, subtype: &GUID) -> windows::core::Result<Layout> {
            unsafe {
                let wanted = MFCreateMediaType()?;
                wanted.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                wanted.SetGUID(&MF_MT_SUBTYPE, subtype)?;
                reader.SetCurrentMediaType(VIDEO, None, &wanted)?;
                Layout::of(&reader.GetCurrentMediaType(VIDEO)?, None)
            }
        }

        /// Before the first frame: only the frames wanted are made RGB, here, as passing the others
        /// is some six times as quick then. In the colours the video says it has; the reader's own
        /// conversion goes by its height alone. (Every video is read so from its opening on.)
        pub fn skims(&mut self) {
            if self.yuv.is_some() {
                return;
            }
            match Self::give(&self.reader, &MFVideoFormat_NV12) {
                Ok(layout) => {
                    self.layout = layout;
                    self.yuv = Some(self.matrix(None));
                }
                Err(e) => log::info!("a video's frames come converted only: {e}"),
            }
        }

        /// Frames a second, as the video says.
        pub fn rate(&self) -> f64 {
            self.rate
        }

        /// The next frame is the key frame at or before frame `i` (which the frames after it are
        /// decoded from).
        pub fn seek(&mut self, i: u32) -> windows::core::Result<()> {
            // (100 ns units; a little into the frame, which rounding may else put before it)
            let at = ((f64::from(i) + 0.1) / self.rate * 10_000_000.0) as i64;
            unsafe { self.reader.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(at)) }
        }

        /// When the next frame shows (seconds) and, if `wanted` says so of that, its picture; none
        /// after the last.
        pub fn frame(&mut self, wanted: impl FnOnce(f64) -> bool) -> windows::core::Result<Option<super::Read>> {
            loop {
                let (mut flags, mut sample) = (0u32, None);
                unsafe { self.reader.ReadSample(VIDEO, 0, None, Some(&mut flags), None, Some(&mut sample))? };
                if flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
                    return Err(windows::core::Error::from_hresult(windows::Win32::Foundation::E_FAIL));
                }
                if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                    return Ok(None);
                }
                // the decoder settled on a frame of its own, padded perhaps (a width not a multiple of
                // 16 comes out wider, with a longer stride): read from here on as it says
                if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 {
                    let now = unsafe { self.reader.GetCurrentMediaType(VIDEO)? };
                    self.layout = Layout::of(&now, Some(&self.layout))?;
                    if self.yuv.is_some() {
                        self.yuv = Some(self.matrix(Some(&now)));
                    }
                }
                let Some(sample) = sample else { continue };
                // its time in 100 ns units
                let at = unsafe { sample.GetSampleTime() }.unwrap_or(0) as f64 / 10_000_000.0;
                return Ok(Some((at, if wanted(at) { Some(self.picture(&sample)?) } else { None })));
            }
        }

        fn picture(&self, sample: &IMFSample) -> windows::core::Result<super::Picture> {
            let Layout { height, stride, x0, y0, w, h } = self.layout;
            let buffer = unsafe { sample.ConvertToContiguousBuffer()? };
            let mut rgba = vec![0u8; (w * h * 4) as usize];
            unsafe {
                let (mut data, mut len) = (std::ptr::null_mut(), 0u32);
                buffer.Lock(&mut data, None, Some(&mut len))?;
                let bytes = std::slice::from_raw_parts(data, len as usize);
                if let Some(matrix) = self.yuv {
                    // the light's rows, then the colour's, half as many
                    let stride = bytes.len() * 2 / 3 / (height as usize).max(1);
                    matrix.rgba(bytes, stride, height as usize, (x0 as usize, y0 as usize), &mut rgba, w as usize);
                } else {
                    for y in 0..h {
                        // a negative stride: the rows bottom first
                        let row = if stride < 0 { height - 1 - (y + y0) } else { y + y0 };
                        let start = row as usize * stride.unsigned_abs() as usize + x0 as usize * 4;
                        let (Some(src), Some(dst)) = (
                            bytes.get(start..start + w as usize * 4),
                            rgba.get_mut((y * w * 4) as usize..((y + 1) * w * 4) as usize),
                        ) else {
                            continue;
                        };
                        for (d, s) in dst.as_chunks_mut::<4>().0.iter_mut().zip(src.as_chunks::<4>().0) {
                            *d = [s[2], s[1], s[0], 255];
                        }
                    }
                }
                buffer.Unlock()?;
            }
            Ok((rgba, w, h))
        }
    }
}

/// AVFoundation's writer and reader on a Mac (its encoders and decoders VideoToolbox's), in the
/// shape of the Media Foundation module's: unsafe as the system's calls are.
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod system {
    use std::path::Path;
    use std::ptr::NonNull;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2_av_foundation::{
        AVAssetReader, AVAssetReaderStatus, AVAssetReaderTrackOutput, AVAssetTrack, AVAssetWriter, AVAssetWriterInput,
        AVAssetWriterInputPixelBufferAdaptor, AVAssetWriterStatus, AVFileTypeMPEG4, AVMediaTypeVideo, AVURLAsset,
        AVVideoAverageBitRateKey, AVVideoCodecKey, AVVideoCodecTypeH264, AVVideoCodecTypeHEVC,
        AVVideoColorPrimaries_ITU_R_709_2, AVVideoColorPrimariesKey, AVVideoColorPropertiesKey,
        AVVideoCompressionPropertiesKey, AVVideoHeightKey, AVVideoMaxKeyFrameIntervalKey,
        AVVideoTransferFunction_ITU_R_709_2, AVVideoTransferFunctionKey, AVVideoWidthKey,
        AVVideoYCbCrMatrix_ITU_R_709_2, AVVideoYCbCrMatrixKey,
    };
    use objc2_core_foundation::{CFRetained, CFString};
    use objc2_core_media::{CMTime, CMTimeRange, kCMTimePositiveInfinity};
    use objc2_core_video::{
        CVPixelBuffer, CVPixelBufferCreate, CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow,
        CVPixelBufferGetDataSize, CVPixelBufferGetHeight, CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress,
        CVPixelBufferLockFlags, CVPixelBufferPool, CVPixelBufferUnlockBaseAddress, kCVPixelBufferHeightKey,
        kCVPixelBufferPixelFormatTypeKey, kCVPixelBufferWidthKey, kCVPixelFormatType_32BGRA, kCVReturnSuccess,
    };
    use objc2_foundation::{NSArray, NSDictionary, NSError, NSNumber, NSString, NSURL};

    /// How long the encoder may take to want the next frame, or to finish the file; and the
    /// video's tracks to be found.
    const WAIT: Duration = Duration::from_secs(30);

    /// What went wrong, as the system says it, else `what`.
    fn said(error: Option<Retained<NSError>>, what: &str) -> String {
        error.map_or_else(|| what.to_owned(), |e| e.localizedDescription().to_string())
    }

    /// One of the system's names (a setting's key, a codec's), which an old system may lack.
    fn name(known: Option<&'static NSString>) -> Result<&'static NSString, String> {
        known.ok_or_else(|| "this system lacks a video setting".to_owned())
    }

    /// A Core Foundation string as the Foundation one it is the same as.
    fn bridged(s: &'static CFString) -> &'static NSString {
        // SAFETY: the two are one type to the system (toll-free bridged)
        unsafe { &*(s as *const CFString).cast::<NSString>() }
    }

    fn file_url(path: &Path) -> Result<Retained<NSURL>, String> {
        NSURL::from_file_path(path).ok_or_else(|| format!("{} isn't a file's path", path.display()))
    }

    /// Pixel buffers of 32-bit BGRA, `width` × `height` if given.
    fn bgra(size: Option<(u32, u32)>) -> Retained<NSDictionary<NSString, AnyObject>> {
        // SAFETY: the system's own constant keys, there for as long as the app runs
        let (format, width, height) =
            unsafe { (kCVPixelBufferPixelFormatTypeKey, kCVPixelBufferWidthKey, kCVPixelBufferHeightKey) };
        let mut keys = vec![bridged(format)];
        let mut values = vec![NSNumber::new_u32(kCVPixelFormatType_32BGRA)];
        if let Some((w, h)) = size {
            keys.extend([bridged(width), bridged(height)]);
            values.extend([NSNumber::new_u32(w), NSNumber::new_u32(h)]);
        }
        let values: Vec<&AnyObject> = values.iter().map(|v| v.as_ref()).collect();
        NSDictionary::from_slices(&keys, &values)
    }

    /// A writer whose encoder takes `width` × `height` frames, its input and the adaptor its
    /// frames go in through.
    pub struct Writer {
        writer: Retained<AVAssetWriter>,
        input: Retained<AVAssetWriterInput>,
        adaptor: Retained<AVAssetWriterInputPixelBufferAdaptor>,
        width: u32,
        height: u32,
        /// The frame rate as a ratio: frame `i` shows at `i * seconds / frames`.
        frames: i32,
        seconds: i64,
        written: i64,
    }

    impl Writer {
        pub fn new(
            out: &Path,
            width: u32,
            height: u32,
            rate: super::FrameRate,
            hevc: bool,
            bits: u32,
            key_every: Option<u32>,
        ) -> Result<Writer, String> {
            // the writer won't write over a file
            let _ = std::fs::remove_file(out);
            let url = file_url(out)?;
            let frames = i32::try_from(rate.frames.max(1)).map_err(|e| e.to_string())?;
            let seconds = i64::from(rate.seconds.max(1));
            // SAFETY: the system's constant names; the settings are what a compressed video's are
            // (checked before the input is made, which would throw on ones it can't apply)
            unsafe {
                let (file, video) = (name(AVFileTypeMPEG4)?, name(AVMediaTypeVideo)?);
                let writer =
                    AVAssetWriter::assetWriterWithURL_fileType_error(&url, file).map_err(|e| said(Some(e), ""))?;
                // its index at the front, as players streaming it want
                writer.setShouldOptimizeForNetworkUse(true);
                let rate = NSNumber::new_u32(super::bit_rate(width, height, bits));
                let every = NSNumber::new_u32(key_every.unwrap_or(0));
                let keys = [name(AVVideoAverageBitRateKey)?, name(AVVideoMaxKeyFrameIntervalKey)?];
                let values: [&AnyObject; 2] = [rate.as_ref(), every.as_ref()];
                let given = if key_every.is_some() { 2 } else { 1 };
                let compression = NSDictionary::<NSString, AnyObject>::from_slices(&keys[..given], &values[..given]);
                // HD video's colours (BT.709), as players take an untagged one
                let colours = NSDictionary::from_slices(
                    &[name(AVVideoColorPrimariesKey)?, name(AVVideoTransferFunctionKey)?, name(AVVideoYCbCrMatrixKey)?],
                    &[
                        name(AVVideoColorPrimaries_ITU_R_709_2)?,
                        name(AVVideoTransferFunction_ITU_R_709_2)?,
                        name(AVVideoYCbCrMatrix_ITU_R_709_2)?,
                    ],
                );
                let codec = name(if hevc { AVVideoCodecTypeHEVC } else { AVVideoCodecTypeH264 })?;
                let (w, h) = (NSNumber::new_u32(width), NSNumber::new_u32(height));
                let settings = NSDictionary::<NSString, AnyObject>::from_slices(
                    &[
                        name(AVVideoCodecKey)?,
                        name(AVVideoWidthKey)?,
                        name(AVVideoHeightKey)?,
                        name(AVVideoCompressionPropertiesKey)?,
                        name(AVVideoColorPropertiesKey)?,
                    ],
                    &[codec.as_ref(), w.as_ref(), h.as_ref(), compression.as_ref(), colours.as_ref()],
                );
                if !writer.canApplyOutputSettings_forMediaType(Some(&settings), video) {
                    return Err("the system's encoder doesn't take this video".into());
                }
                let input = AVAssetWriterInput::assetWriterInputWithMediaType_outputSettings(video, Some(&settings));
                input.setExpectsMediaDataInRealTime(false);
                let adaptor = AVAssetWriterInputPixelBufferAdaptor::assetWriterInputPixelBufferAdaptorWithAssetWriterInput_sourcePixelBufferAttributes(
                    &input,
                    Some(&bgra(Some((width, height)))),
                );
                if !writer.canAddInput(&input) {
                    return Err(said(writer.error(), "the writer takes no such video"));
                }
                writer.addInput(&input);
                if !writer.startWriting() {
                    return Err(said(writer.error(), "the writer didn't start"));
                }
                writer.startSessionAtSourceTime(CMTime::new(0, frames));
                Ok(Writer { writer, input, adaptor, width, height, frames, seconds, written: 0 })
            }
        }

        /// A pixel buffer for the next frame: one of the adaptor's, else a new one.
        fn buffer(&self) -> Result<CFRetained<CVPixelBuffer>, String> {
            let mut made: *mut CVPixelBuffer = std::ptr::null_mut();
            // SAFETY: `made` is where the buffer made goes, owned by the caller from then on
            let done = unsafe {
                match self.adaptor.pixelBufferPool() {
                    Some(pool) => CVPixelBufferPool::create_pixel_buffer(None, &pool, NonNull::from(&mut made)),
                    None => CVPixelBufferCreate(
                        None,
                        self.width as usize,
                        self.height as usize,
                        kCVPixelFormatType_32BGRA,
                        None,
                        NonNull::from(&mut made),
                    ),
                }
            };
            let made = NonNull::new(made).filter(|_| done == kCVReturnSuccess).ok_or("no pixel buffer for a frame")?;
            // SAFETY: made for this call, which owns it
            Ok(unsafe { CFRetained::from_raw(made) })
        }

        /// The next frame, `bgrx` rows top first (`width` × `height` × 4 bytes).
        pub fn frame(&mut self, bgrx: &[u8]) -> Result<(), String> {
            let started = Instant::now();
            // SAFETY: the writer and its input are this one's own
            while !unsafe { self.input.isReadyForMoreMediaData() } {
                if unsafe { self.writer.status() } != AVAssetWriterStatus::Writing {
                    return Err(said(unsafe { self.writer.error() }, "the writer stopped"));
                }
                if started.elapsed() > WAIT {
                    return Err("the encoder stopped taking frames".into());
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            let buffer = self.buffer()?;
            // SAFETY: the buffer is locked while its rows are written, each within its row's bytes
            unsafe {
                if CVPixelBufferLockBaseAddress(&buffer, CVPixelBufferLockFlags::empty()) != kCVReturnSuccess {
                    return Err("a frame's pixel buffer can't be written".into());
                }
                let base = CVPixelBufferGetBaseAddress(&buffer).cast::<u8>();
                let stride = CVPixelBufferGetBytesPerRow(&buffer);
                let row = (self.width as usize * 4).min(CVPixelBufferGetWidth(&buffer) * 4).min(stride);
                let rows = (self.height as usize).min(CVPixelBufferGetHeight(&buffer));
                if !base.is_null() {
                    for (y, src) in bgrx.chunks(self.width as usize * 4).take(rows).enumerate() {
                        std::ptr::copy_nonoverlapping(src.as_ptr(), base.add(y * stride), row.min(src.len()));
                    }
                }
                CVPixelBufferUnlockBaseAddress(&buffer, CVPixelBufferLockFlags::empty());
                let at = CMTime::new(self.written * self.seconds, self.frames);
                if !self.adaptor.appendPixelBuffer_withPresentationTime(&buffer, at) {
                    return Err(said(self.writer.error(), "a frame wasn't written"));
                }
            }
            self.written += 1;
            Ok(())
        }

        pub fn finish(self) -> Result<(), String> {
            let (done, finished) = mpsc::channel();
            let handler = RcBlock::new(move || {
                let _ = done.send(());
            });
            // SAFETY: every frame's append has returned; the handler only says it is done
            unsafe {
                self.input.markAsFinished();
                self.writer.finishWritingWithCompletionHandler(&handler);
            }
            finished.recv_timeout(WAIT).map_err(|_| "the video wasn't finished in time")?;
            if unsafe { self.writer.status() } != AVAssetWriterStatus::Completed {
                return Err(said(unsafe { self.writer.error() }, "the video wasn't finished"));
            }
            Ok(())
        }
    }

    /// What a completion hands back from the thread it runs on: the system's tracks and errors
    /// may be read on any.
    struct Handed<T>(T);

    // SAFETY: see above
    unsafe impl<T> Send for Handed<T> {}

    /// The first video track of `asset`, as the system loads its tracks.
    fn video_track(asset: &AVURLAsset) -> Result<Retained<AVAssetTrack>, String> {
        let (sent, got) = mpsc::channel();
        let handler = RcBlock::new(move |tracks: *mut NSArray<AVAssetTrack>, error: *mut NSError| {
            // SAFETY: the system hands the tracks or an error, each null or alive
            let (tracks, error) = unsafe { (Retained::retain(tracks), Retained::retain(error)) };
            let _ = sent.send(Handed(tracks.ok_or_else(|| said(error, "the video's tracks can't be read"))));
        });
        // SAFETY: the system's constant name; the handler only hands on what it is given
        unsafe { asset.loadTracksWithMediaType_completionHandler(name(AVMediaTypeVideo)?, &handler) };
        let Handed(tracks) = got.recv_timeout(WAIT).map_err(|_| "the video's tracks weren't found in time")?;
        tracks?.firstObject().ok_or_else(|| "the file has no video".to_owned())
    }

    /// A decoded frame's pixels as straight RGBA rows, its width and height.
    fn rgba_of(image: &CVPixelBuffer) -> Option<(Vec<u8>, u32, u32)> {
        // SAFETY: the buffer is locked while it is read, within its own bytes
        unsafe {
            if CVPixelBufferLockBaseAddress(image, CVPixelBufferLockFlags::ReadOnly) != kCVReturnSuccess {
                return None;
            }
            let (w, h, stride) =
                (CVPixelBufferGetWidth(image), CVPixelBufferGetHeight(image), CVPixelBufferGetBytesPerRow(image));
            let base = CVPixelBufferGetBaseAddress(image).cast::<u8>().cast_const();
            let rgba = (!base.is_null()).then(|| {
                let bytes = std::slice::from_raw_parts(base, CVPixelBufferGetDataSize(image).min(stride * h));
                let mut rgba = Vec::with_capacity(w * h * 4);
                for row in bytes.chunks(stride.max(1)).take(h) {
                    let pixels = row.get(..w * 4).unwrap_or(row);
                    rgba.extend(pixels.as_chunks::<4>().0.iter().flat_map(|&[b, g, r, _]| [r, g, b, 255]));
                }
                rgba
            });
            CVPixelBufferUnlockBaseAddress(image, CVPixelBufferLockFlags::ReadOnly);
            let rgba = rgba.filter(|p| p.len() == w * h * 4)?;
            Some((rgba, u32::try_from(w).ok()?, u32::try_from(h).ok()?))
        }
    }

    /// A video's frames read in order, from any of them on.
    pub struct Reader {
        asset: Retained<AVURLAsset>,
        track: Retained<AVAssetTrack>,
        rate: f64,
        reading: Option<(Retained<AVAssetReader>, Retained<AVAssetReaderTrackOutput>)>,
    }

    impl Reader {
        pub fn open(path: &Path) -> Result<Reader, String> {
            // SAFETY: the asset and its track as the system makes them
            unsafe {
                let asset = AVURLAsset::URLAssetWithURL_options(&*file_url(path)?, None);
                let track = video_track(&asset)?;
                let rate = super::rate_or_usual(f64::from(track.nominalFrameRate()));
                Ok(Reader { asset, track, rate, reading: None })
            }
        }

        /// Frames a second, as the video says.
        pub fn rate(&self) -> f64 {
            self.rate
        }

        /// The next frame is frame `i`: a reader of its own from there on (the system decodes what
        /// it needs before it).
        pub fn seek(&mut self, i: u32) -> Result<(), String> {
            self.stop();
            // SAFETY: the asset and its track as the system made them; the output's settings are a
            // pixel buffer's
            unsafe {
                let reader = AVAssetReader::assetReaderWithAsset_error(&self.asset).map_err(|e| said(Some(e), ""))?;
                if i > 0 {
                    // (a little into the frame, which rounding may else put before it)
                    let from = CMTime::with_seconds((f64::from(i) + 0.1) / self.rate, 90_000);
                    reader.setTimeRange(CMTimeRange::new(from, kCMTimePositiveInfinity));
                }
                let output = AVAssetReaderTrackOutput::assetReaderTrackOutputWithTrack_outputSettings(
                    &self.track,
                    Some(&bgra(None)),
                );
                output.setAlwaysCopiesSampleData(false);
                if !reader.canAddOutput(&output) {
                    return Err("the video's frames can't be read".into());
                }
                reader.addOutput(&output);
                if !reader.startReading() {
                    return Err(said(reader.error(), "the video can't be read"));
                }
                self.reading = Some((reader, output));
            }
            Ok(())
        }

        /// (what is passed costs little here: the system decodes and converts on the GPU)
        pub fn skims(&mut self) {}

        /// When the next frame shows (seconds) and, if `wanted` says so of that, its picture; none
        /// after the last.
        pub fn frame(&mut self, wanted: impl FnOnce(f64) -> bool) -> Result<Option<super::Read>, String> {
            if self.reading.is_none() {
                self.seek(0)?;
            }
            let Some((reader, output)) = &self.reading else { return Ok(None) };
            // SAFETY: the reader and its output are this one's own, reading since they were made
            unsafe {
                while let Some(sample) = output.copyNextSampleBuffer() {
                    let Some(image) = sample.image_buffer() else { continue };
                    let at = sample.presentation_time_stamp().seconds();
                    let picture =
                        if wanted(at) { Some(rgba_of(&image).ok_or("a frame's pixels can't be read")?) } else { None };
                    return Ok(Some((at, picture)));
                }
                // Null from copyNextSampleBuffer is a successful EOF
                // only when the native reader positively completed.
                if reader.status() != AVAssetReaderStatus::Completed {
                    return Err(said(reader.error(), "the video reader did not complete"));
                }
            }
            Ok(None)
        }

        fn stop(&mut self) {
            if let Some((reader, _)) = self.reading.take() {
                // SAFETY: this one's own reader
                unsafe { reader.cancelReading() };
            }
        }
    }

    impl Drop for Reader {
        fn drop(&mut self) {
            self.stop();
        }
    }
}

/// A decoded frame: straight RGBA rows, its width and height.
pub type Picture = (Vec<u8>, u32, u32);

/// When a frame shows (seconds), and its picture if it was wanted.
type Read = (f64, Option<Picture>);

/// The standards a video's colours go by.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Standard {
    Bt601,
    Bt709,
    Bt2020,
}

/// How a video's YUV (a light for each pixel, a colour for each four) becomes RGB: by its standard,
/// its values the whole 0 to 255 (`full`) or 16 to 235.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Matrix {
    standard: Standard,
    full: bool,
}

/// A video that doesn't say is taken as BT.601 up to this height, as BT.709 above it, as the
/// system's own reader takes every one.
#[cfg_attr(not(windows), allow(dead_code))]
const SD_HEIGHT: u32 = 576;

#[cfg_attr(not(windows), allow(dead_code))]
impl Matrix {
    /// A video `height` pixels high that says nothing of its colours.
    fn by_height(height: u32) -> Matrix {
        Matrix { standard: if height > SD_HEIGHT { Standard::Bt709 } else { Standard::Bt601 }, full: false }
    }

    /// The picture of `out`'s size, `w` wide, whose corner is at `from` in `nv12` (rows of `stride`
    /// bytes: `height` of light, then the colour's), as RGBA into `out`.
    fn rgba(self, nv12: &[u8], stride: usize, height: usize, from: (usize, usize), out: &mut [u8], w: usize) {
        let (light, colour) = nv12.split_at((stride * height).min(nv12.len()));
        // 16 bits of fraction
        let (kr, kb) = match self.standard {
            Standard::Bt601 => (0.299, 0.114),
            Standard::Bt709 => (0.2126, 0.0722),
            Standard::Bt2020 => (0.2627, 0.0593),
        };
        let (ys, cs, black) = if self.full { (1.0, 1.0, 0) } else { (255.0 / 219.0, 255.0 / 224.0, 16) };
        let fixed = |v: f64| (v * 65536.0).round() as i32;
        let (ky, rv, bu) = (fixed(ys), fixed(2.0 * (1.0 - kr) * cs), fixed(2.0 * (1.0 - kb) * cs));
        let kg = 1.0 - kr - kb;
        let (gu, gv) = (fixed(2.0 * (1.0 - kb) * kb / kg * cs), fixed(2.0 * (1.0 - kr) * kr / kg * cs));
        for (y, row) in out.chunks_exact_mut(w.max(1) * 4).enumerate() {
            let (x0, y) = (from.0 & !1, y + from.1);
            let (Some(light), Some(colour)) = (light.get(y * stride + x0..), colour.get(y / 2 * stride + x0..)) else {
                return;
            };
            for ((two, light), uv) in row.chunks_mut(8).zip(light.chunks(2)).zip(colour.as_chunks::<2>().0) {
                let (u, v) = (i32::from(uv[0]) - 128, i32::from(uv[1]) - 128);
                let (r, g, b) = (rv * v, -gu * u - gv * v, bu * u);
                for (pixel, l) in two.as_chunks_mut::<4>().0.iter_mut().zip(light) {
                    let l = (i32::from(*l) - black) * ky + 32768;
                    let to = |c: i32| ((l + c) >> 16).clamp(0, 255) as u8;
                    *pixel = [to(r), to(g), to(b), 255];
                }
            }
        }
    }
}

/// `rate` frames a second, or a time-lapse's where a video doesn't say.
fn rate_or_usual(rate: f64) -> f64 {
    if rate.is_finite() && rate > 0.0 { rate } else { f64::from(menrva_core::TIME_LAPSE_FPS) }
}

#[cfg(not(any(windows, target_os = "macos")))]
use ffmpeg::Reader as SystemReader;
#[cfg(any(windows, target_os = "macos"))]
use system::Reader as SystemReader;

/// A video's frames read in order with their numbers, from any of them on.
pub struct Reader {
    reader: SystemReader,
}

impl Reader {
    pub fn open(path: &Path) -> Result<Reader, String> {
        Ok(Reader { reader: SystemReader::open(path).map_err(|e| e.to_string())? })
    }

    /// The next frame is frame `i`, or on Windows the key frame before it: the frames between are
    /// decoded on the way anyway.
    pub fn seek(&mut self, i: u32) -> Result<(), String> {
        self.reader.seek(i).map_err(|e| e.to_string())
    }

    /// Whether [`Self::seek`] gives the frame asked for first, none of those before it.
    pub const SEEKS_EXACTLY: bool = !cfg!(windows);

    /// Before the first frame: many will be passed and few wanted.
    pub fn skims(&mut self) {
        self.reader.skims();
    }

    /// The next frame's number (by when it shows) and, if `wanted` says so of it, its picture; none
    /// after the last.
    pub fn frame(&mut self, wanted: impl FnOnce(u32) -> bool) -> Result<Option<(u32, Option<Picture>)>, String> {
        let rate = self.reader.rate();
        let number = |at: f64| (at * rate).round().max(0.0) as u32;
        let read = self.reader.frame(|at| wanted(number(at))).map_err(|e| e.to_string())?;
        Ok(read.map(|(at, picture)| (number(at), picture)))
    }
}

/// The frames of the video at `path`, each as straight RGBA rows (`width`, `height`) to `each`
/// with when it shows (seconds), until `each` says to stop (false); how many it was given.
pub fn read_frames(path: &Path, mut each: impl FnMut(Vec<u8>, u32, u32, f64) -> bool) -> Result<u32, String> {
    let mut reader = SystemReader::open(path).map_err(|e| e.to_string())?;
    let mut frames = 0;
    while let Some((at, Some((rgba, w, h)))) = reader.frame(|_| true).map_err(|e| e.to_string())? {
        frames += 1;
        if !each(rgba, w, h, at) {
            break;
        }
    }
    Ok(frames)
}

/// A synchronous, read-only visitor over the exact same decoded frames.
/// Callers that need to own a picture still use read_frames. The borrow
/// ends before the next decoder read; no retained frame aliases reused
/// storage. As with read_frames, false stops early, not successful EOF.
pub fn read_frames_borrowed(path: &Path, mut each: impl FnMut(&[u8], u32, u32, f64) -> bool) -> Result<u32, String> {
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let mut reader = SystemReader::open(path).map_err(|e| e.to_string())?;
        let mut frames = 0;
        while let Some(keep) = reader.visit_frame(&mut each)? {
            frames += 1;
            if !keep {
                break;
            }
        }
        Ok(frames)
    }
    #[cfg(any(windows, target_os = "macos"))]
    {
        // Native system readers retain their existing media buffer path.
        // Only the Linux raw pipe has an exclusive reusable RGBA owner.
        read_frames(path, |rgba, w, h, at| each(&rgba, w, h, at))
    }
}

#[allow(clippy::too_many_arguments)]
/// `count` frames as an MP4 at `out`, H.264 (or HEVC) at `fps` frames a second (to a thousandth),
/// the picture `width` × `height` fitted to `max_side`; `frame(i, w, h)` gives frame `i` as
/// straight RGBA rows of `w` × `h`. A key frame every `key_every` frames at most, for a video dragged
/// through later (none: as the encoder has it). Returns the size it was made at.
pub fn write_mp4(
    out: &Path,
    width: u32,
    height: u32,
    max_side: u32,
    fps: f32,
    hevc: bool,
    bits_per_pixel: u32,
    key_every: Option<u32>,
    count: usize,
    frame: impl Fn(usize, u32, u32) -> Option<Vec<u8>>,
) -> Result<(u32, u32), String> {
    let made = write_mp4_whole(out, width, height, max_side, fps, hevc, bits_per_pixel, key_every, count, frame);
    if made.is_err() {
        let _ = std::fs::remove_file(out);
    }
    made
}

#[allow(clippy::too_many_arguments)]
fn write_mp4_whole(
    out: &Path,
    width: u32,
    height: u32,
    max_side: u32,
    fps: f32,
    hevc: bool,
    bits_per_pixel: u32,
    key_every: Option<u32>,
    count: usize,
    frame: impl Fn(usize, u32, u32) -> Option<Vec<u8>>,
) -> Result<(u32, u32), String> {
    let rate = menrva_core::frame_rate(fps);
    #[cfg(any(windows, target_os = "macos"))]
    {
        let _ = std::fs::remove_file(out);
        // the largest size the encoder takes
        let mut writer = None;
        fit(width, height, max_side, |w, h| {
            if rgba_frame_bytes(w, h).is_err() {
                return false;
            }
            match system::Writer::new(out, w, h, rate, hevc, bits_per_pixel, key_every) {
                Ok(made) => {
                    writer = Some((made, w, h));
                    true
                }
                Err(e) => {
                    log::info!("the encoder doesn't take {w} x {h}: {e}");
                    false
                }
            }
        });
        let Some((mut writer, w, h)) = writer else {
            return Err("no encoder takes this video".into());
        };
        let expected = rgba_frame_bytes(w, h)?;
        for i in 0..count {
            let mut rgba = exact_rgba_frame(frame(i, w, h), expected)?;
            native_bgrx(&mut rgba);
            writer.frame(&rgba).map_err(|e| e.to_string())?;
        }
        writer.finish().map_err(|e| e.to_string())?;
        Ok((w, h))
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let (w, h) = fit(width, height, max_side, |_, _| true).ok_or("no size fits")?;
        ffmpeg::write(out, w, h, rate, hevc, bit_rate(w, h, bits_per_pixel), key_every, count, frame)?;
        Ok((w, h))
    }
}

/// The system's ffmpeg, where the system has no encoder of its own to call: frames piped to it as
/// raw RGBA, and read back from it the same way.
#[cfg_attr(any(windows, target_os = "macos"), allow(dead_code))]
mod ffmpeg {
    #[cfg(not(target_os = "linux"))]
    use std::io::Write;
    use std::io::{ErrorKind, Read};
    use std::path::{Path, PathBuf};
    use std::process::{Child, ChildStdout, Command, Stdio};

    /// ffmpeg (or ffprobe) to run, its output to read; [`super::NO_FFMPEG`] if it isn't there.
    fn run(program: &str) -> Command {
        let mut c = Command::new(program);
        c.arg("-v").arg("error");
        c
    }

    fn missing(e: &std::io::Error) -> String {
        if e.kind() == ErrorKind::NotFound { super::NO_FFMPEG.to_owned() } else { e.to_string() }
    }

    /// An encoder: what goes before the input (a device to open), the encoder, and the filter
    /// taking the frames onto the GPU.
    type Encoder = (&'static [&'static str], &'static str, &'static str);

    /// The encoders tried in turn, the GPU's first (NVIDIA's, then VAAPI's for AMD and Intel, then
    /// Vulkan's), the codec's software one last.
    fn encoders(hevc: bool) -> Vec<Encoder> {
        vec![
            (&[], if hevc { "hevc_nvenc" } else { "h264_nvenc" }, "format=yuv420p"),
            (
                &["-vaapi_device", "/dev/dri/renderD128"],
                if hevc { "hevc_vaapi" } else { "h264_vaapi" },
                "format=nv12,hwupload",
            ),
            (
                &["-init_hw_device", "vulkan=gpu", "-filter_hw_device", "gpu"],
                if hevc { "hevc_vulkan" } else { "h264_vulkan" },
                "format=nv12,hwupload",
            ),
            // the codec's first encoder there is (libx264, libx265 or another)
            (&[], if hevc { "hevc" } else { "h264" }, "format=yuv420p"),
        ]
    }

    /// The first of [`encoders`] that makes a video `width` × `height` here (each tried once on a
    /// moment of test picture, what was found kept for the size).
    fn encoder(hevc: bool, width: u32, height: u32) -> Encoder {
        /// The encoder found for a codec (HEVC or not) and size.
        type Found = ((bool, u32, u32), usize);
        static FOUND: std::sync::Mutex<Vec<Found>> = std::sync::Mutex::new(Vec::new());
        let all = encoders(hevc);
        let software = all.len() - 1;
        let key = (hevc, width, height);
        let known = FOUND.lock().ok().and_then(|f| f.iter().find(|(k, _)| *k == key).map(|(_, i)| *i));
        let i = known.unwrap_or_else(|| {
            let works = |(device, codec, filter): &Encoder| {
                run("ffmpeg")
                    .args(*device)
                    .args(["-f", "lavfi", "-i", &format!("color=size={width}x{height}:rate=30"), "-frames:v", "2"])
                    .args(["-vf", filter, "-c:v", codec, "-f", "null", "-"])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .is_ok_and(|s| s.success())
            };
            let i = all.iter().position(works).unwrap_or(software);
            if let Ok(mut f) = FOUND.lock() {
                f.push((key, i));
            }
            i
        });
        all.get(i).or(all.last()).copied().unwrap_or((&[], "h264", "format=yuv420p"))
    }

    // Production FFmpeg is the Linux writer (Windows/macOS use the
    // native encoders above). Multiplex both parent pipe ends with the
    // already-pinned rustix APIs; there is no diagnostic worker to join or
    // leak, and no unbounded stderr collection.
    #[cfg(target_os = "linux")]
    mod writer_pipes {
        use rustix::{
            event::{PollFd, PollFlags, Timespec, poll},
            fs::{OFlags, fcntl_getfl, fcntl_setfl},
            io::{Errno, ioctl_fionread},
        };
        use std::{
            io::{ErrorKind, Read, Write},
            os::fd::AsFd,
            process::{Child, ChildStderr, ChildStdin, ExitStatus},
            time::{Duration, Instant},
        };

        const HEAD: usize = 16 * 1024;
        const TAIL: usize = 48 * 1024;
        const DRAIN_STEP: usize = 64 * 1024;
        const POLL_WAIT: Timespec = Timespec { tv_sec: 0, tv_nsec: 100_000_000 };

        // Keep the original onset of an encoder error and the terminal
        // diagnostic rather than only its last line. The omitted byte count
        // makes bounded presentation explicit.
        struct Diagnostic {
            head: Vec<u8>,
            tail: Vec<u8>,
            total: u64,
        }
        impl Diagnostic {
            fn new() -> Self {
                Self { head: Vec::with_capacity(HEAD), tail: Vec::with_capacity(TAIL), total: 0 }
            }
            fn push(&mut self, bytes: &[u8]) {
                self.total = self.total.saturating_add(bytes.len() as u64);
                let (early, later) = bytes.split_at(bytes.len().min(HEAD - self.head.len()));
                self.head.extend_from_slice(early);
                if later.len() >= TAIL {
                    self.tail.clear();
                    self.tail.extend_from_slice(later.split_at(later.len() - TAIL).1);
                } else {
                    let discard = (self.tail.len() + later.len()).saturating_sub(TAIL);
                    drop(self.tail.drain(..discard));
                    self.tail.extend_from_slice(later);
                }
            }
            fn text(&self) -> String {
                let omitted = self.total.saturating_sub((self.head.len() + self.tail.len()) as u64);
                if omitted == 0 {
                    // Interpret UTF-8 across the head/tail boundary only
                    // after their exact original bytes have been joined.
                    let mut all = self.head.clone();
                    all.extend_from_slice(&self.tail);
                    return String::from_utf8_lossy(&all).trim().to_owned();
                }
                format!(
                    "{}\n[... {omitted} diagnostic bytes omitted ...]\n{}",
                    String::from_utf8_lossy(&self.head).trim(),
                    String::from_utf8_lossy(&self.tail).trim()
                )
            }
        }

        fn nonblocking(fd: &impl AsFd) -> Result<(), String> {
            let flags = fcntl_getfl(fd).map_err(|e| format!("ffmpeg pipe flags: {e}"))?;
            fcntl_setfl(fd, flags | OFlags::NONBLOCK).map_err(|e| format!("ffmpeg pipe flags: {e}"))
        }

        struct Pipes {
            child: Child,
            input: Option<ChildStdin>,
            error: Option<ChildStderr>,
            diagnostic: Diagnostic,
            scratch: [u8; 8192],
        }
        impl Pipes {
            fn new(mut child: Child) -> Result<Self, String> {
                let input = child.stdin.take();
                let error = child.stderr.take();
                let pipes = Self { child, input, error, diagnostic: Diagnostic::new(), scratch: [0; 8192] };
                // Only our two ends are changed, never FFmpeg's stdin or
                // stderr end. On setup failure Drop terminates/reaps it.
                nonblocking(pipes.input.as_ref().ok_or("ffmpeg took no input")?)?;
                nonblocking(pipes.error.as_ref().ok_or("ffmpeg gave no diagnostic pipe")?)?;
                Ok(pipes)
            }
            fn drain(&mut self, limit: usize) -> Result<usize, String> {
                let mut read = 0usize;
                while read < limit {
                    let Some(error) = self.error.as_mut() else { break };
                    let window = self.scratch.split_at_mut((limit - read).min(8192)).0;
                    match error.read(window) {
                        Ok(0) => {
                            drop(self.error.take());
                            break;
                        }
                        Ok(n) => {
                            let bytes = window.get(..n).ok_or("ffmpeg diagnostic read length")?;
                            self.diagnostic.push(bytes);
                            read += n;
                        }
                        Err(e) if e.kind() == ErrorKind::Interrupted => (),
                        Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                        Err(e) => return Err(format!("ffmpeg diagnostic pipe: {e}")),
                    }
                }
                Ok(read)
            }
            fn poll(&self) -> Result<(), String> {
                // A finite wait permits checking the actual Child status
                // even if an unrelated process still holds a pipe end.
                let result = match (&self.input, &self.error) {
                    (Some(i), Some(e)) => {
                        poll(&mut [PollFd::new(i, PollFlags::OUT), PollFd::new(e, PollFlags::IN)], Some(&POLL_WAIT))
                    }
                    (Some(i), None) => poll(&mut [PollFd::new(i, PollFlags::OUT)], Some(&POLL_WAIT)),
                    (None, Some(e)) => poll(&mut [PollFd::new(e, PollFlags::IN)], Some(&POLL_WAIT)),
                    (None, None) => {
                        std::thread::sleep(Duration::from_millis(10));
                        return Ok(());
                    }
                };
                match result {
                    Ok(_) | Err(Errno::INTR) => Ok(()),
                    Err(e) => Err(format!("ffmpeg pipe poll: {e}")),
                }
            }
            fn live(&mut self) -> Result<(), String> {
                self.drain(DRAIN_STEP)?;
                if self.child.try_wait().map_err(|e| e.to_string())?.is_some() {
                    Err("ffmpeg exited before all requested frames were fed".into())
                } else {
                    Ok(())
                }
            }
            fn send(&mut self, mut remaining: &[u8]) -> Result<(), String> {
                while !remaining.is_empty() {
                    // Fast path writes directly when input has room. A
                    // partial write retains this frame and the exact offset.
                    let input = self.input.as_mut().ok_or("ffmpeg took no input")?;
                    match input.write(remaining) {
                        Ok(n) if n > 0 && n <= remaining.len() => remaining = remaining.split_at(n).1,
                        Ok(_) => return Err("ffmpeg raw input made no progress".into()),
                        Err(e) if e.kind() == ErrorKind::Interrupted => (),
                        Err(e) if e.kind() == ErrorKind::WouldBlock => {
                            // Drain concurrently *before* waiting for a
                            // writable stdin; cap each burst to prevent logs
                            // from starving input. live/finish also drain.
                            self.drain(DRAIN_STEP)?;
                            if self.child.try_wait().map_err(|e| e.to_string())?.is_some() {
                                return Err("ffmpeg exited while a frame was being fed".into());
                            }
                            self.poll()?;
                        }
                        Err(e) => return Err(format!("ffmpeg raw input: {e}")),
                    }
                }
                Ok(())
            }
            fn finish(&mut self, abort_after: Option<Duration>) -> Result<ExitStatus, String> {
                // No success before every input byte, actual child exit and
                // its pending diagnostic bytes. A failed feed closes stdin;
                // only errors/cancellations have an abort deadline.
                drop(self.input.take());
                let deadline = abort_after.and_then(|d| Instant::now().checked_add(d));
                let mut killed = false;
                loop {
                    self.drain(DRAIN_STEP)?;
                    if let Some(status) = self.child.try_wait().map_err(|e| e.to_string())? {
                        if let Some(error) = &self.error {
                            // The child's writes have ended and were ordered
                            // in this FIFO. Read the actual queued prefix;
                            // don't wait for EOF owned by possible extra
                            // inherited write ends. Their future bytes aren't
                            // proof of this child's result.
                            let queued = ioctl_fionread(error).map_err(|e| format!("ffmpeg diagnostic count: {e}"))?;
                            if queued > i32::MAX as u64 {
                                return Err("ffmpeg diagnostic count out of range".into());
                            }
                            let queued = usize::try_from(queued).map_err(|e| e.to_string())?;
                            if self.drain(queued)? != queued {
                                return Err("ffmpeg diagnostic pipe changed before final read".into());
                            }
                        }
                        drop(self.error.take());
                        return Ok(status);
                    }
                    if !killed && deadline.is_some_and(|t| Instant::now() >= t) {
                        // A process which exits between try_wait and kill
                        // still has its real status collected on the loop.
                        if let Err(e) = self.child.kill()
                            && self.child.try_wait().map_err(|e| e.to_string())?.is_none()
                        {
                            return Err(format!("ffmpeg termination: {e}"));
                        }
                        killed = true;
                    }
                    self.poll()?;
                }
            }
        }
        impl Drop for Pipes {
            fn drop(&mut self) {
                // Close our pipe ends and reap only this child on any setup,
                // callback, poll/read/wait failure or unwinding. There is no
                // detached drain thread or wait on unowned descriptors.
                drop(self.input.take());
                drop(self.error.take());
                if !matches!(self.child.try_wait(), Ok(Some(_))) {
                    let _ = self.child.kill();
                    let _ = self.child.wait();
                }
            }
        }

        enum FeedFailure {
            Draw(String),
            Pipe(String),
        }

        fn status_text(status: ExitStatus, detail: &str) -> String {
            if detail.is_empty() { format!("ffmpeg: {status}") } else { format!("ffmpeg: {status}: {detail}") }
        }

        pub(super) fn feed(
            child: Child,
            count: usize,
            frame: impl Fn(usize) -> Result<Vec<u8>, String>,
        ) -> Result<(), String> {
            let mut pipes = Pipes::new(child)?;
            let fed = (|| -> Result<(), FeedFailure> {
                for i in 0..count {
                    pipes.live().map_err(FeedFailure::Pipe)?;
                    let rgba = frame(i).map_err(FeedFailure::Draw)?;
                    pipes.send(&rgba).map_err(FeedFailure::Pipe)?;
                }
                Ok(())
            })();
            // The producer's refusal/cancellation is authoritative: no more
            // frames. A raw pipe error may be secondary to an encoder error,
            // so allow its terminal diagnostic a brief grace before abort.
            let abort_after = match &fed {
                Ok(()) => None,
                Err(FeedFailure::Draw(_)) => Some(Duration::ZERO),
                Err(FeedFailure::Pipe(_)) => Some(Duration::from_secs(2)),
            };
            let done = pipes.finish(abort_after);
            let detail = pipes.diagnostic.text();
            match (fed, done) {
                (Ok(()), Ok(status)) if status.success() => Ok(()),
                (Err(FeedFailure::Draw(e)), Ok(status)) => {
                    if !detail.is_empty() {
                        log::warn!("{}", status_text(status, &detail));
                    }
                    Err(e)
                }
                (Err(FeedFailure::Pipe(e)), Ok(status)) => Err(format!("{e}; {}", status_text(status, &detail))),
                (Ok(()), Ok(status)) => Err(status_text(status, &detail)),
                (feed, Err(completion)) => {
                    let completion = if detail.is_empty() { completion } else { format!("{completion}: {detail}") };
                    match feed {
                        Ok(()) => Err(completion),
                        Err(FeedFailure::Draw(e) | FeedFailure::Pipe(e)) => Err(format!("{e}; {completion}")),
                    }
                }
            }
        }

        #[cfg(test)]
        mod tests {
            use super::*;
            use std::process::{Command, Stdio};

            fn bounded_shell(script: &str) -> Child {
                // The external watchdog only belongs to the test. An old
                // deadlocking pump fails boundedly instead of wedging CI.
                Command::new("timeout")
                    .args(["--kill-after=1s", "8s", "sh", "-c", script])
                    .stdin(Stdio::piped())
                    .stdout(Stdio::null())
                    .stderr(Stdio::piped())
                    .spawn()
                    .unwrap()
            }

            #[test]
            fn native_ffmpeg_writer_retains_bounded_head_tail_and_exact_short_diagnostics() {
                let sample = (0..1_048_639).map(|i| ((i * 37 + i / 5) & 255) as u8).collect::<Vec<_>>();
                for chunk in [1usize, 4097, 65536, sample.len()] {
                    let mut d = Diagnostic::new();
                    for bytes in sample.chunks(chunk) {
                        d.push(bytes);
                    }
                    assert_eq!(d.total, sample.len() as u64);
                    assert_eq!(d.head, &sample[..HEAD]);
                    assert_eq!(d.tail, &sample[sample.len() - TAIL..]);
                    assert_eq!(d.head.len() + d.tail.len(), HEAD + TAIL);
                    assert!(d.text().contains(&format!("{} diagnostic bytes omitted", sample.len() - HEAD - TAIL)));
                }
                // A UTF-8 scalar spanning the boundary is exact when no
                // intervening bytes needed omitting.
                let text = format!("{}é actual error", "a".repeat(HEAD - 1));
                let mut d = Diagnostic::new();
                d.push(text.as_bytes());
                assert_eq!(d.text(), text);
            }

            #[test]
            fn native_ffmpeg_writer_drains_both_pipes_and_keeps_terminal_encoder_error() {
                let noisy = "printf 'ORIGINAL-CAUSE\\n' >&2; head -c 1048576 /dev/zero | tr '\\000' '!' >&2; n=$(wc -c); printf '\\nTERMINAL-COUNT %s\\n' \"$n\" >&2; test \"$n\" -eq 1048576 || exit 9";
                feed(bounded_shell(&format!("{noisy}; exit 0")), 1, |_| Ok(vec![7; 1_048_576])).unwrap();
                let e = feed(bounded_shell(&format!("{noisy}; exit 7")), 1, |_| Ok(vec![8; 1_048_576])).unwrap_err();
                assert!(
                    e.contains("ORIGINAL-CAUSE")
                        && e.contains("TERMINAL-COUNT 1048576")
                        && e.contains("diagnostic bytes omitted")
                        && e.contains("exit status: 7"),
                    "{e}"
                );
                // Broken parent stdin is not allowed to replace the
                // authoritative error from the encoder process.
                let e = feed(bounded_shell("printf 'codec refused profile\\n' >&2; exit 11"), 1, |_| {
                    Ok(vec![9; 1_048_576])
                })
                .unwrap_err();
                assert!(e.contains("codec refused profile") && e.contains("exit status: 11"), "{e}");
            }

            #[test]
            fn native_ffmpeg_writer_reaps_child_with_an_extra_stderr_write_end_held() {
                use std::os::fd::OwnedFd;
                // Retain our own duplicate writer; no orphan subprocess
                // and no elapsed-time guess about when EOF might arrive.
                let (read, held) = std::io::pipe().unwrap();
                let mut child = Command::new("timeout")
                    .args([
                        "--kill-after=1s",
                        "8s",
                        "sh",
                        "-c",
                        "cat >/dev/null; printf 'final diagnostic under held pipe\\n' >&2; exit 13",
                    ])
                    .stdin(Stdio::piped())
                    .stdout(Stdio::null())
                    .stderr(Stdio::from(held.try_clone().unwrap()))
                    .spawn()
                    .unwrap();
                child.stderr = Some(ChildStderr::from(OwnedFd::from(read)));
                let (tx, rx) = std::sync::mpsc::channel();
                let worker = std::thread::spawn(move || {
                    let _ = tx.send(feed(child, 1, |_| Ok(vec![1; 8192])));
                });
                let received = rx.recv_timeout(Duration::from_secs(6));
                // Even if this gate regresses, releasing our fixture handle
                // makes its worker's old wait finite before joining it.
                drop(held);
                worker.join().unwrap();
                let e = received.expect("waited for an unrelated stderr writer rather than direct child").unwrap_err();
                assert!(e.contains("final diagnostic under held pipe") && e.contains("exit status: 13"), "{e}");
            }

            #[test]
            fn native_ffmpeg_writer_cancelled_source_aborts_prefix_without_finishing_encoder() {
                // A direct shell would spend six extra seconds finishing a
                // prefix after EOF. Kill/reap that same process on refusal.
                let child = Command::new("sh")
                    .args(["-c", "cat >/dev/null; exec sleep 6"])
                    .stdin(Stdio::piped())
                    .stdout(Stdio::null())
                    .stderr(Stdio::piped())
                    .spawn()
                    .unwrap();
                let began = Instant::now();
                let calls = std::cell::Cell::new(0);
                let e = feed(child, 3, |i| {
                    calls.set(calls.get() + 1);
                    if i == 1 { Err("source cancelled".into()) } else { Ok(vec![9; 131_072]) }
                })
                .unwrap_err();
                assert_eq!(e, "source cancelled");
                assert_eq!(calls.get(), 2);
                assert!(began.elapsed() < Duration::from_secs(5), "encoder finalized a discarded prefix");
            }
        }
    }

    #[cfg(target_os = "linux")]
    use writer_pipes::feed as feed_writer;

    // Native Windows/macOS exports do not use this path. Keep the existing
    // portable FFmpeg helper for non-Linux hosts/tests until those pipe
    // primitives are qualified separately.
    #[cfg(not(target_os = "linux"))]
    fn feed_writer(
        mut child: Child,
        count: usize,
        frame: impl Fn(usize) -> Result<Vec<u8>, String>,
    ) -> Result<(), String> {
        let fed = (|| {
            let mut input = child.stdin.take().ok_or("ffmpeg took no input")?;
            for i in 0..count {
                let rgba = frame(i)?;
                input.write_all(&rgba).map_err(|e| e.to_string())?;
            }
            Ok::<(), String>(())
        })();
        let done = child.wait_with_output().map_err(|e| e.to_string())?;
        fed?;
        if !done.status.success() {
            return Err(format!("ffmpeg: {}", String::from_utf8_lossy(&done.stderr).trim()));
        }
        Ok(())
    }

    /// `count` frames of `width` × `height` (even) as an MP4 at `out`: H.264, or HEVC, at `rate` and
    /// `bit_rate` bits a second; `frame(i, w, h)` gives frame `i` as straight RGBA rows.
    #[allow(clippy::too_many_arguments)]
    pub fn write(
        out: &Path,
        width: u32,
        height: u32,
        rate: super::FrameRate,
        hevc: bool,
        bit_rate: u32,
        key_every: Option<u32>,
        count: usize,
        frame: impl Fn(usize, u32, u32) -> Option<Vec<u8>>,
    ) -> Result<(), String> {
        let expected = super::rgba_frame_bytes(width, height)?;
        let _ = std::fs::remove_file(out);
        // on the GPU where it can be
        let (device, codec, filter) = encoder(hevc, width, height);
        log::info!("making a {width} x {height} video with {codec}");
        let child = run("ffmpeg")
            .args(["-hide_banner", "-nostats", "-loglevel", "error"])
            .args(device)
            .args(["-y", "-f", "rawvideo", "-pix_fmt", "rgba"])
            .args(["-s", &format!("{width}x{height}"), "-r", &format!("{}/{}", rate.frames, rate.seconds), "-i", "-"])
            .args(["-vf", filter, "-c:v", codec])
            .args(["-b:v", &bit_rate.to_string(), "-movflags", "+faststart"])
            .args(key_every.map_or(vec![], |every| vec!["-g".to_owned(), every.to_string()]))
            .args(if hevc { &["-tag:v", "hvc1"][..] } else { &[][..] })
            .arg(out)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| missing(&e))?;
        let made = feed_writer(child, count, |i| super::exact_rgba_frame(frame(i, width, height), expected));
        // Every failed feed/diagnostic/exit is settled by its child owner
        // before removing this operation's failed output.
        if made.is_err() {
            let _ = std::fs::remove_file(out);
        }
        made
    }

    // A probe can emit plausible metadata before reporting a broken input.
    fn probe_dimensions(probe: &std::process::Output) -> Result<(u32, u32, f64), String> {
        if !probe.status.success() {
            let diagnostic = String::from_utf8_lossy(&probe.stderr);
            let diagnostic = diagnostic.trim();
            return Err(if diagnostic.is_empty() {
                format!("ffprobe: {}", probe.status)
            } else {
                format!("ffprobe: {diagnostic}")
            });
        }
        let text = String::from_utf8_lossy(&probe.stdout);
        let mut fields = text.trim().split(',');
        let mut number = || fields.next().map(str::trim).unwrap_or("");
        let (width, height): (u32, u32) =
            (number().parse().map_err(|_| "no video size")?, number().parse().map_err(|_| "no video size")?);
        // Zero would make read_exact succeed forever without consuming bytes.
        // Preserve the application's existing maximum canvas edge, not a
        // secret reduced-quality proxy or an unbounded allocation.
        const MAX_EDGE: u32 = menrva_engine::document::MAX_CANVAS_EDGE;
        if width == 0 || height == 0 || width > MAX_EDGE || height > MAX_EDGE {
            return Err(menrva_core::tr("video size out of range").to_owned());
        }
        let rate = number();
        let (n, d) = rate.split_once('/').unwrap_or((rate, "1"));
        let rate = super::rate_or_usual(n.parse::<f64>().unwrap_or(0.0) / d.parse::<f64>().unwrap_or(1.0));
        Ok((width, height, rate))
    }

    /// Read one whole RGBA frame. An empty read is clean EOF only before any
    /// byte of this frame; a truncated frame never becomes a shorter video.
    fn read_raw_frame(input: &mut impl Read, rgba: &mut [u8]) -> Result<bool, String> {
        if rgba.is_empty() {
            return Err("ffmpeg: empty raw frame size".into());
        }
        let mut read = 0usize;
        while let Some(remaining) = rgba.get_mut(read..).filter(|bytes| !bytes.is_empty()) {
            match input.read(remaining) {
                Ok(0) if read == 0 => return Ok(false),
                Ok(0) => return Err(format!("ffmpeg: incomplete raw frame ({read} of {} bytes)", rgba.len())),
                Ok(n) => read += n,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => return Err(format!("ffmpeg: {e}")),
            }
        }
        Ok(true)
    }

    /// A video's frames read in order, from any of them on.
    pub struct Reader {
        path: PathBuf,
        width: u32,
        height: u32,
        rate: f64,
        /// ffmpeg giving the frames, and the number of the next.
        reading: Option<(Child, ChildStdout)>,
        // None until the actual child reaches an end; only explicit seek
        // can start a new decoder after EOF or a terminal failure.
        terminal: Option<Result<(), String>>,
        next: u32,
        /// Exclusive initialized raw frame. Retained for skims and
        /// synchronous visitors; moved out for a requested owned picture.
        rgba: Vec<u8>,
        #[cfg(test)]
        buffers_initialized: usize,
    }

    impl Reader {
        pub fn open(path: &Path) -> Result<Reader, String> {
            let probe = run("ffprobe")
                .args(["-select_streams", "v:0", "-show_entries", "stream=width,height,avg_frame_rate"])
                .args(["-of", "csv=p=0"])
                .arg(path)
                .output()
                .map_err(|e| missing(&e))?;
            let (width, height, rate) = probe_dimensions(&probe)?;
            Ok(Reader {
                path: path.to_owned(),
                width,
                height,
                rate,
                reading: None,
                terminal: None,
                next: 0,
                rgba: Vec::new(),
                #[cfg(test)]
                buffers_initialized: 0,
            })
        }

        /// Frames a second, as the video says.
        pub fn rate(&self) -> f64 {
            self.rate
        }

        /// The next frame is frame `i`: an ffmpeg of its own from there on (it decodes what it
        /// needs before it).
        pub fn seek(&mut self, i: u32) -> Result<(), String> {
            self.stop();
            self.terminal = None;
            let mut c = run("ffmpeg");
            // A decoder error must be a failed process, not an apparently
            // complete shorter stream when ffmpeg can otherwise continue.
            c.arg("-xerror");
            if i > 0 {
                // (it gives the frames from this moment on: half a frame before, which rounding
                // can't put after it)
                c.args(["-ss", &format!("{:.6}", (f64::from(i) - 0.5) / self.rate)]);
            }
            let mut child = match c
                // ffprobe gives coded-pixel width/height, not the display
                // matrix's transposition. Keep the raw decoder's exact rows
                // like the native readers; do not implicitly rotate those rows.
                .args(["-noautorotate", "-i"])
                .arg(&self.path)
                // Match the identical stream admitted by ffprobe -select_streams v:0.
                .args(["-map", "0:v:0", "-f", "rawvideo", "-pix_fmt", "rgba", "-"])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
            {
                Ok(child) => child,
                Err(e) => return self.failed(missing(&e)),
            };
            let Some(output) = child.stdout.take() else {
                let _ = child.kill();
                let _ = child.wait();
                return self.failed(menrva_core::tr("ffmpeg gave no output").into());
            };
            self.reading = Some((child, output));
            self.next = i;
            Ok(())
        }

        /// (ffmpeg hands over every frame converted)
        pub fn skims(&mut self) {}

        /// Read exactly one complete raw frame into the reader's exclusive
        /// buffer. An initialized buffer may be reused because every byte
        /// must be overwritten before success. No consumer is ever called
        /// for a partial read, and no successful terminal status is inferred
        /// merely from stdout EOF.
        fn next_raw(&mut self) -> Result<Option<f64>, String> {
            if let Some(terminal) = &self.terminal {
                return match terminal {
                    Ok(()) => Ok(None),
                    Err(e) => Err(e.clone()),
                };
            }
            if self.reading.is_none() {
                self.seek(0)?;
            }
            let Some((_, output)) = &mut self.reading else { return Err("ffmpeg reader is unavailable".into()) };
            let len = (self.width as usize)
                .checked_mul(self.height as usize)
                .and_then(|n| n.checked_mul(4))
                .ok_or_else(|| menrva_core::tr("video frame size overflow").to_owned())?;
            if self.rgba.len() != len {
                self.rgba
                    .try_reserve_exact(len.saturating_sub(self.rgba.len()))
                    .map_err(|_| menrva_core::tr("not enough memory for video frame").to_owned())?;
                self.rgba.resize(len, 0u8);
                #[cfg(test)]
                {
                    self.buffers_initialized += 1;
                }
            }
            match read_raw_frame(output, &mut self.rgba) {
                Ok(true) => {
                    let at = f64::from(self.next) / self.rate;
                    self.next += 1;
                    Ok(Some(at))
                }
                Ok(false) => self.finish_eof(),
                Err(e) => self.failed(e),
            }
        }

        /// When the next frame shows and, if wanted, its owned picture.
        /// Unwanted frames never escape the reusable reader buffer.
        pub fn frame(&mut self, wanted: impl FnOnce(f64) -> bool) -> Result<Option<super::Read>, String> {
            let Some(at) = self.next_raw()? else {
                return Ok(None);
            };
            let picture =
                if wanted(at) { Some((std::mem::take(&mut self.rgba), self.width, self.height)) } else { None };
            Ok(Some((at, picture)))
        }

        /// The caller reads the exact frame synchronously; returning keeps
        /// the buffer available for the next complete overwrite.
        pub(super) fn visit_frame(
            &mut self,
            each: impl FnOnce(&[u8], u32, u32, f64) -> bool,
        ) -> Result<Option<bool>, String> {
            let Some(at) = self.next_raw()? else {
                return Ok(None);
            };
            Ok(Some(each(&self.rgba, self.width, self.height, at)))
        }

        // EOF in stdout alone does not prove the decoder succeeded. Its
        // ordinary child is reaped now, without killing it before status
        // can be observed. Failed waits do not leave an owned child behind.
        fn finish_eof<T>(&mut self) -> Result<Option<T>, String> {
            let Some((mut child, output)) = self.reading.take() else {
                return self.failed(menrva_core::tr("ffmpeg reader is unavailable").into());
            };
            drop(output);
            self.rgba = Vec::new();
            let done = match child.wait() {
                Ok(status) if status.success() => Ok(()),
                Ok(status) => Err(format!("ffmpeg: {status}")),
                Err(e) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    Err(format!("ffmpeg: {e}"))
                }
            };
            self.terminal = Some(done.clone());
            done.map(|()| None)
        }

        fn failed<T>(&mut self, error: String) -> Result<T, String> {
            self.stop();
            self.rgba = Vec::new();
            self.terminal = Some(Err(error.clone()));
            Err(error)
        }

        fn stop(&mut self) {
            if let Some((mut child, output)) = self.reading.take() {
                drop(output);
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }

    impl Drop for Reader {
        fn drop(&mut self) {
            self.stop();
        }
    }

    /// The video at `path` frame by frame, as [`super::read_frames`] reads it.
    #[cfg(test)]
    fn read(path: &Path, each: &mut dyn FnMut(Vec<u8>, u32, u32, f64) -> bool) -> Result<u32, String> {
        let mut reader = Reader::open(path)?;
        let mut count = 0;
        while let Some((at, Some((rgba, w, h)))) = reader.frame(|_| true)? {
            count += 1;
            if !each(rgba, w, h, at) {
                break;
            }
        }
        Ok(count)
    }

    #[cfg(test)]
    mod tests {
        #[cfg(unix)]
        #[test]
        fn native_ffprobe_refuses_failed_plausible_output_and_invalid_dimensions() {
            let command = |script: &str| std::process::Command::new("sh").arg("-c").arg(script).output().unwrap();
            let failed = command("printf '640,480,30/1\n'; printf 'input failed' >&2; exit 9");
            assert_eq!(super::probe_dimensions(&failed).unwrap_err(), "ffprobe: input failed");
            let empty_error = command("printf '640,480,30/1\n'; exit 7");
            assert!(super::probe_dimensions(&empty_error).unwrap_err().contains("7"));
            let good = command("printf '640,480,30000/1001\n'");
            assert_eq!(super::probe_dimensions(&good).unwrap(), (640, 480, 30000.0 / 1001.0));
            for script in ["printf '0,480,30/1'", "printf '640,0,30/1'", "printf '16385,480,30/1'"] {
                assert!(super::probe_dimensions(&command(script)).is_err());
            }
            let maximum = command("printf '16384,16384,30/1'");
            assert_eq!(super::probe_dimensions(&maximum).unwrap(), (16384, 16384, 30.0));
        }

        #[cfg(not(any(windows, target_os = "macos")))]
        #[test]
        fn native_ffmpeg_reader_decodes_the_same_first_video_stream_as_probe() {
            let dir = std::env::temp_dir().join(format!(
                "menrva-video-stream-{}-{}",
                std::process::id(),
                std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
            ));
            std::fs::create_dir(&dir).unwrap();
            let out = dir.join("two-streams.mkv");
            let result = std::process::Command::new("ffmpeg")
                .args([
                    "-v",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=c=red:s=2x2:r=1:d=1",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=c=blue:s=4x4:r=1:d=1",
                    "-map",
                    "0:v:0",
                    "-map",
                    "1:v:0",
                    "-disposition:v:0",
                    "0",
                    "-disposition:v:1",
                    "0",
                    "-c:v",
                    "ffv1",
                    "-pix_fmt",
                    "bgra",
                ])
                .arg(&out)
                .status()
                .unwrap();
            assert!(result.success());
            let mut reader = super::Reader::open(&out).unwrap();
            let (_, Some((rgba, w, h))) = reader.frame(|_| true).unwrap().unwrap() else {
                panic!("no first video frame");
            };
            assert_eq!((w, h, rgba.len()), (2, 2, 16));
            for pixel in rgba.as_chunks::<4>().0 {
                assert!(pixel[0] > 245 && pixel[1] < 10 && pixel[2] < 10 && pixel[3] == 255, "{pixel:?}");
            }
            assert!(reader.frame(|_| true).unwrap().is_none());
            drop(reader);
            std::fs::remove_dir_all(dir).unwrap();
        }

        // Real child stdout, with independently controlled byte boundaries
        // and exit code. A successful early stop remains distinct from EOF.
        #[cfg(unix)]
        #[test]
        fn native_ffmpeg_reader_distinguishes_exact_eof_partial_frame_and_failed_exit() {
            let reader = |script: &str| {
                let mut child = std::process::Command::new("sh")
                    .args(["-c", script])
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::piped())
                    .stderr(std::process::Stdio::null())
                    .spawn()
                    .unwrap();
                let output = child.stdout.take().unwrap();
                super::Reader {
                    path: std::path::PathBuf::from("/not-a-video-reader-fixture"),
                    width: 2,
                    height: 1,
                    rate: 1.0,
                    reading: Some((child, output)),
                    terminal: None,
                    next: 0,
                    rgba: Vec::new(),
                    buffers_initialized: 0,
                }
            };
            let mut good = reader(r"printf '\001\002\003\004\005\006\007\010'; exit 0");
            assert_eq!(good.frame(|_| true).unwrap(), Some((0.0, Some((vec![1, 2, 3, 4, 5, 6, 7, 8], 2, 1)))));
            assert!(good.frame(|_| true).unwrap().is_none());
            assert!(good.reading.is_none(), "exit observed and child reaped");
            assert!(good.frame(|_| panic!("EOF must not restart decoder")).unwrap().is_none());
            let mut empty = reader("exit 0");
            assert!(empty.frame(|_| true).unwrap().is_none());
            assert!(empty.reading.is_none());
            for (script, expected) in [
                (r"printf '\001\002\003\004\005\006\007\010\011\012\013'; exit 0", "3 of 8"),
                (r"printf '\001\002\003\004\005\006\007\010'; exit 9", "9"),
            ] {
                let mut r = reader(script);
                // A deliberately unwanted frame still consumes one exact
                // frame, but does not erase a subsequent decoder failure.
                assert_eq!(r.frame(|_| false).unwrap(), Some((0.0, None)));
                let err = r.frame(|_| panic!("no complete next frame")).unwrap_err();
                assert!(err.contains(expected), "{err}");
                assert!(r.reading.is_none());
                assert_eq!(r.frame(|_| true).unwrap_err(), err, "terminal failure is sticky");
            }
            let mut failed = reader("exit 7");
            assert!(failed.frame(|_| true).unwrap_err().contains("7"));
            let mut partial = reader(r"printf '\001'; exit 0");
            assert!(partial.frame(|_| true).unwrap_err().contains("1 of 8"));
        }

        #[test]
        fn raw_frame_boundary_retries_interrupted_and_short_reads_without_padding() {
            struct Chunks {
                bytes: std::io::Cursor<Vec<u8>>,
                interrupted: bool,
            }
            impl std::io::Read for Chunks {
                fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
                    if !self.interrupted {
                        self.interrupted = true;
                        return Err(std::io::ErrorKind::Interrupted.into());
                    }
                    let n = out.len().min(3);
                    std::io::Read::read(&mut self.bytes, &mut out[..n])
                }
            }
            let mut source = Chunks { bytes: std::io::Cursor::new((1u8..=9).collect()), interrupted: false };
            let mut frame = [0; 8];
            assert!(super::read_raw_frame(&mut source, &mut frame).unwrap());
            assert_eq!(frame, [1, 2, 3, 4, 5, 6, 7, 8]);
            assert!(super::read_raw_frame(&mut source, &mut frame).unwrap_err().contains("1 of 8"));
            assert!(!super::read_raw_frame(&mut source, &mut frame).unwrap());
            assert!(super::read_raw_frame(&mut source, &mut []).is_err());
        }

        #[cfg(not(any(windows, target_os = "macos")))]
        fn native_video_fixture_root(name: &str) -> std::path::PathBuf {
            let dir = std::env::temp_dir().join(format!(
                "menrva-video-{name}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
            ));
            std::fs::create_dir(&dir).unwrap();
            dir
        }

        #[test]
        fn native_ffmpeg_reusable_buffer_preserves_exact_owned_borrowed_and_skipped_frames() {
            use std::io::Write;
            use std::process::{Command, Stdio};
            let (n, w, h, fps) = (18usize, 16u32, 8u32, 12u32);
            let dir = native_video_fixture_root("reusable-buffer");
            let path = dir.join("alpha-lossless.mkv");
            let all: Vec<Vec<u8>> = (0..n)
                .map(|i| {
                    (0..h as usize)
                        .flat_map(|y| {
                            (0..w as usize).flat_map(move |x| {
                                [
                                    (x * 17 + i * 11) as u8,
                                    (y * 31 + i * 7) as u8,
                                    ((x + y) * 9 + i * 3) as u8,
                                    (x * 13 + y * 19 + i * 23) as u8,
                                ]
                            })
                        })
                        .collect()
                })
                .collect();
            let mut child = Command::new("ffmpeg")
                .args([
                    "-nostdin",
                    "-hide_banner",
                    "-loglevel",
                    "error",
                    "-y",
                    "-f",
                    "rawvideo",
                    "-pix_fmt",
                    "rgba",
                    "-s",
                    "16x8",
                    "-r",
                    "12",
                    "-i",
                    "-",
                    "-c:v",
                    "ffv1",
                    "-level",
                    "3",
                    "-pix_fmt",
                    "bgra",
                ])
                .arg(&path)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            {
                let mut input = child.stdin.take().unwrap();
                for frame in &all {
                    input.write_all(frame).unwrap();
                }
            }
            let done = child.wait_with_output().unwrap();
            assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
            let source = std::fs::read(&path).unwrap();

            // The owned path all the way to EOF exercises the old
            // full-buffer creation cadence. Holding frames proves that
            // none can alias the next raw overwrite.
            let mut owned = super::Reader::open(&path).unwrap();
            let mut actual = Vec::new();
            while let Some((at, Some((rgba, fw, fh)))) = owned.frame(|_| true).unwrap() {
                assert_eq!((fw, fh, at), (w, h, actual.len() as f64 / f64::from(fps)));
                actual.push(rgba);
            }
            assert_eq!(actual, all);
            assert_eq!(owned.buffers_initialized, n + 1, "old owned cadence includes EOF read");
            assert!(owned.rgba.capacity() == 0 && owned.reading.is_none());

            // Same real decoder, complete synchronous borrowed path,
            // one buffer for the whole stream including final EOF probe.
            let mut borrowed = super::Reader::open(&path).unwrap();
            let mut i = 0;
            while let Some(true) = borrowed
                .visit_frame(|rgba, fw, fh, at| {
                    assert_eq!((fw, fh, at), (w, h, i as f64 / f64::from(fps)));
                    assert_eq!(rgba, all[i].as_slice());
                    i += 1;
                    true
                })
                .unwrap()
            {}
            assert_eq!(i, n);
            assert_eq!(borrowed.buffers_initialized, 1);
            assert!(borrowed.rgba.capacity() == 0 && borrowed.reading.is_none());
            assert!(borrowed.visit_frame(|_, _, _, _| panic!("no frame after successful EOF")).unwrap().is_none());

            // The export cleanup's public visitor uses the identical
            // counts and early-stop contract, not a second decoder loop
            // with weaker terminal semantics.
            let mut seen = 0;
            assert_eq!(
                super::super::read_frames_borrowed(&path, |rgba, fw, fh, t| {
                    assert_eq!((fw, fh, t), (w, h, seen as f64 / f64::from(fps)));
                    assert_eq!(rgba, all[seen].as_slice());
                    seen += 1;
                    true
                })
                .unwrap(),
                n as u32
            );
            assert_eq!(seen, n);
            assert_eq!(
                super::super::read_frames_borrowed(&path, |rgba, _, _, _| {
                    assert_eq!(rgba, all[0].as_slice());
                    false
                })
                .unwrap(),
                1
            );

            let mut skim = super::Reader::open(&path).unwrap();
            let mut kept = Vec::new();
            let mut read = 0;
            while let Some((at, picture)) = skim.frame(|_| read % 6 == 5).unwrap() {
                assert_eq!(at, read as f64 / f64::from(fps));
                if read % 6 == 5 {
                    let (rgba, fw, fh) = picture.unwrap();
                    assert_eq!((fw, fh), (w, h));
                    assert_eq!(rgba, all[read]);
                    kept.push(rgba);
                } else {
                    assert!(picture.is_none());
                }
                read += 1;
            }
            assert_eq!(read, n);
            assert_eq!(skim.buffers_initialized, 4, "three groups of six plus EOF after moving last frame");
            assert_eq!(kept, vec![all[5].clone(), all[11].clone(), all[17].clone()]);
            // Retaining a skipped frame in scratch cannot contaminate a
            // seek: every byte of the old frame is overwritten first.
            let mut sought = super::Reader::open(&path).unwrap();
            assert!(sought.frame(|_| false).unwrap().unwrap().1.is_none());
            assert!(sought.frame(|_| false).unwrap().unwrap().1.is_none());
            sought.seek(0).unwrap();
            assert_eq!(sought.frame(|_| true).unwrap().unwrap().1.unwrap().0, all[0]);
            assert_eq!(sought.buffers_initialized, 1);
            drop(sought);
            assert_eq!(std::fs::read(&path).unwrap(), source);
            std::fs::remove_dir_all(dir).unwrap();
        }

        #[cfg(unix)]
        #[test]
        fn native_ffmpeg_reusable_buffer_never_visits_partial_or_failed_terminal() {
            let reader = |script: &str| {
                let mut child = std::process::Command::new("sh")
                    .args(["-c", script])
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::piped())
                    .stderr(std::process::Stdio::null())
                    .spawn()
                    .unwrap();
                let output = child.stdout.take().unwrap();
                super::Reader {
                    path: std::path::PathBuf::from("/not-a-borrowed-video-reader-fixture"),
                    width: 2,
                    height: 1,
                    rate: 1.0,
                    reading: Some((child, output)),
                    terminal: None,
                    next: 0,
                    rgba: Vec::new(),
                    buffers_initialized: 0,
                }
            };
            for (script, why) in [
                (r"printf '\001\002\003\004\005\006\007\010\011\012\013'; exit 0", "3 of 8"),
                (r"printf '\001\002\003\004\005\006\007\010'; exit 9", "9"),
            ] {
                let mut r = reader(script);
                assert_eq!(
                    r.visit_frame(|rgba, w, h, at| {
                        assert_eq!((w, h, at), (2, 1, 0.0));
                        assert_eq!(rgba, &[1, 2, 3, 4, 5, 6, 7, 8]);
                        true
                    })
                    .unwrap(),
                    Some(true)
                );
                let err = r.visit_frame(|_, _, _, _| panic!("no complete next raw frame")).unwrap_err();
                assert!(err.contains(why), "{err}");
                assert_eq!(r.buffers_initialized, 1);
                assert!(r.rgba.capacity() == 0 && r.reading.is_none());
                assert_eq!(r.visit_frame(|_, _, _, _| panic!("sticky decoder failure")).unwrap_err(), err);
            }
        }

        /// Use an explicitly supplied local native clip (ideally a real
        /// 1280² painting time-lapse) and each mode in a separate process.
        /// Same actual R44 cell consumer, exact same decode flags and
        /// frame/byte checks; counts observed buffer initializations.
        #[test]
        #[ignore = "explicit performance run; set MENRVA_VIDEO_BUFFER_FIXTURE and MODE"]
        fn native_ffmpeg_reusable_buffer_benchmark() {
            let path = std::path::PathBuf::from(
                std::env::var_os("MENRVA_VIDEO_BUFFER_FIXTURE").expect("fixture must be explicitly supplied"),
            );
            let old = std::env::var("MENRVA_VIDEO_BUFFER_MODE").is_ok_and(|v| v == "owned");
            let mut r = super::Reader::open(&path).unwrap();
            let mut frames = 0u32;
            let mut digest = 0u64;
            let mut each = |rgba: &[u8], w, h, _| {
                let cells = menrva_core::time_lapse_verification_cells(rgba, w, h).expect("proof-size frame");
                for c in cells {
                    digest = digest.wrapping_mul(257).wrapping_add(u64::from(c));
                }
                frames += 1;
                true
            };
            let started = std::time::Instant::now();
            if old {
                while let Some((at, Some((rgba, w, h)))) = r.frame(|_| true).unwrap() {
                    assert!(each(&rgba, w, h, at));
                }
            } else {
                while let Some(true) = r.visit_frame(&mut each).unwrap() {}
            }
            let elapsed = started.elapsed();
            drop(each);
            let bytes = r.width as u64 * r.height as u64 * 4;
            eprintln!(
                "owned={old} frames={frames} exact_cell_digest={digest:016x} \
                buffer_initializations={} initialized_frame_bytes={} elapsed={elapsed:?}",
                r.buffers_initialized,
                bytes * r.buffers_initialized as u64
            );
            assert!(frames > 0);
            assert_eq!(r.buffers_initialized, if old { frames as usize + 1 } else { 1 });
        }

        #[cfg(not(any(windows, target_os = "macos")))]
        #[test]
        fn native_ffmpeg_rotation_metadata_never_changes_probed_coded_row_geometry() {
            use std::process::Command;
            let dir = native_video_fixture_root("rotation");
            let plain = dir.join("original.mp4");
            let rotated = dir.join("display-90.mp4");
            assert!(
                Command::new("ffmpeg")
                    .args([
                        "-v",
                        "error",
                        "-y",
                        "-f",
                        "lavfi",
                        "-i",
                        "color=c=red:s=16x8:r=1:d=1,drawbox=x=8:y=0:w=8:h=8:color=blue:t=fill",
                        "-c:v",
                        "mpeg4",
                        "-q:v",
                        "2",
                        "-f",
                        "mp4"
                    ])
                    .arg(&plain)
                    .status()
                    .unwrap()
                    .success()
            );
            let original = std::fs::read(&plain).unwrap();
            let mut bytes = original.clone();
            // The actual generated MP4's tkhd display matrix is the
            // fixture-only metadata edit. This works even on ffmpeg versions
            // before the newer -display_rotation input option.
            let typ = bytes.windows(4).position(|w| w == b"tkhd").unwrap();
            let matrix = typ
                + 4
                + match bytes[typ + 4] {
                    0 => 40,
                    1 => 52,
                    _ => panic!("unknown track header version"),
                };
            let values = |b: &[u8]| {
                b[matrix..matrix + 36].as_chunks::<4>().0.iter().map(|v| i32::from_be_bytes(*v)).collect::<Vec<_>>()
            };
            assert_eq!(values(&bytes), [65536, 0, 0, 0, 65536, 0, 0, 0, 1073741824]);
            for (out, v) in bytes[matrix..matrix + 36]
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip([0i32, -65536, 0, 65536, 0, 0, 0, 0, 1073741824])
            {
                out.copy_from_slice(&v.to_be_bytes());
            }
            std::fs::write(&rotated, &bytes).unwrap();
            let probe = Command::new("ffprobe")
                .args([
                    "-v",
                    "error",
                    "-select_streams",
                    "v:0",
                    "-show_entries",
                    "stream_side_data=rotation",
                    "-of",
                    "csv=p=0",
                ])
                .arg(&rotated)
                .output()
                .unwrap();
            assert!(probe.status.success());
            assert!(String::from_utf8_lossy(&probe.stdout).lines().any(|l| l.trim() == "90"));
            let default_decode = |p: &std::path::Path| {
                let out = Command::new("ffmpeg")
                    .args(["-v", "error", "-i"])
                    .arg(p)
                    .args(["-map", "0:v:0", "-f", "rawvideo", "-pix_fmt", "rgba", "-"])
                    .output()
                    .unwrap();
                assert!(out.status.success());
                out.stdout
            };
            let coded = default_decode(&plain);
            let auto = default_decode(&rotated);
            assert_eq!(coded.len(), 16 * 8 * 4);
            assert_eq!(auto.len(), coded.len());
            assert_ne!(auto, coded, "auto-rotation changes row ordering even though byte count agrees");
            let mut r = super::Reader::open(&rotated).unwrap();
            let expected = Some((0.0, Some((coded, 16, 8))));
            assert_eq!(r.frame(|_| true).unwrap(), expected);
            assert!(r.frame(|_| true).unwrap().is_none());
            assert!(r.frame(|_| true).unwrap().is_none());
            r.seek(0).unwrap();
            assert_eq!(r.frame(|_| true).unwrap(), expected);
            let rgba = &expected.as_ref().unwrap().1.as_ref().unwrap().0;
            assert!(rgba[0] > 245 && rgba[2] < 10 && rgba[8 * 4] < 10 && rgba[8 * 4 + 2] > 245);
            drop(r);
            assert_eq!(std::fs::read(&plain).unwrap(), original);
            assert_eq!(std::fs::read(&rotated).unwrap(), bytes);
            std::fs::remove_dir_all(dir).unwrap();
        }

        #[cfg(not(any(windows, target_os = "macos")))]
        #[test]
        fn native_ffmpeg_valid_probe_and_corrupt_packet_is_not_successful_eof() {
            use std::process::Command;
            let dir = native_video_fixture_root("failed-decode");
            let good = dir.join("good.mp4");
            let broken = dir.join("broken.mp4");
            assert!(
                Command::new("ffmpeg")
                    .args([
                        "-v",
                        "error",
                        "-y",
                        "-f",
                        "lavfi",
                        "-i",
                        "testsrc=s=32x16:r=1:d=5",
                        "-c:v",
                        "mpeg4",
                        "-g",
                        "1",
                        "-pix_fmt",
                        "yuv420p",
                        "-f",
                        "mp4"
                    ])
                    .arg(&good)
                    .status()
                    .unwrap()
                    .success()
            );
            let actual = Command::new("ffprobe")
                .args([
                    "-v",
                    "error",
                    "-select_streams",
                    "v:0",
                    "-show_entries",
                    "packet=pos,size",
                    "-of",
                    "compact=p=0:nk=0",
                ])
                .arg(&good)
                .output()
                .unwrap();
            assert!(actual.status.success());
            let packets = String::from_utf8(actual.stdout).unwrap();
            let packet = packets.lines().nth(2).unwrap();
            let field =
                |name: &str| packet.split('|').find_map(|v| v.strip_prefix(name)).unwrap().parse::<usize>().unwrap();
            let (at, size) = (field("pos="), field("size="));
            assert!(size > 12);
            let original = std::fs::read(&good).unwrap();
            let mut damaged = original.clone();
            assert!(damaged[at..at + 12].iter().any(|&v| v != 0));
            damaged[at..at + 12].fill(0);
            std::fs::write(&broken, &damaged).unwrap();
            // Actual positive source, early caller cancellation, then
            // source with an unchanged stream table but invalid third packet.
            let mut whole = Vec::new();
            assert_eq!(
                super::super::read_frames(&good, |rgba, w, h, _| {
                    assert_eq!((w, h, rgba.len()), (32, 16, 32 * 16 * 4));
                    whole.push(rgba);
                    true
                })
                .unwrap(),
                5
            );
            assert_eq!(super::super::read_frames(&good, |_, _, _, _| false).unwrap(), 1);
            let mut r = super::Reader::open(&broken).expect("valid probe despite damaged third packet");
            let mut prefix = Vec::new();
            let failure = loop {
                match r.frame(|_| true) {
                    Ok(Some((_, Some((rgba, 32, 16))))) => prefix.push(rgba),
                    Ok(other) => panic!("damaged decoder reported successful end: {other:?}"),
                    Err(e) => break e,
                }
            };
            assert!(failure.contains("ffmpeg"), "{failure}");
            // Error-task scheduling may withhold already decoded frames;
            // a decoder can even emit a concealed frame before failing.
            // Check only the actual preceding two undamaged packet pixels;
            // the authoritative gate is the failed terminal status.
            assert!(prefix.len() <= whole.len());
            assert!(prefix.iter().take(2).zip(&whole).all(|(a, b)| a == b));
            assert!(r.reading.is_none());
            assert_eq!(r.frame(|_| true).unwrap_err(), failure);
            let mut count = 0;
            assert!(
                super::super::read_frames(&broken, |_, _, _, _| {
                    count += 1;
                    true
                })
                .is_err()
            );
            assert!(count <= 5);
            let mut borrowed_count = 0;
            assert!(
                super::super::read_frames_borrowed(&broken, |_, _, _, _| {
                    borrowed_count += 1;
                    true
                })
                .is_err()
            );
            assert!(borrowed_count <= 5);
            drop(r);
            assert_eq!(std::fs::read(&good).unwrap(), original);
            assert_eq!(std::fs::read(&broken).unwrap(), damaged);
            std::fs::remove_dir_all(dir).unwrap();
        }

        /// The encoder picked for a time-lapse video here (the GPU's where there is one).
        #[test]
        #[ignore = "says which encoder this machine has"]
        fn the_gpus_encoder_is_picked_where_there_is_one() {
            for hevc in [false, true] {
                eprintln!("{}", super::encoder(hevc, 672, 1102).1);
            }
        }

        /// A tenth of a frame a second, as ffmpeg is told it (a ratio): each frame shows ten seconds.
        #[test]
        fn a_slow_video_made_by_ffmpeg_shows_each_frame_ten_seconds() {
            let dir = std::env::temp_dir().join(format!("procraft-ffmpeg-slow-{}", std::process::id()));
            let _ = std::fs::create_dir_all(&dir);
            let out = dir.join("slow.mp4");
            let rate = menrva_core::frame_rate(0.1);
            let made = super::write(&out, 64, 48, rate, false, 1_000_000, None, 3, |i, w, h| {
                Some([(i * 80) as u8, 90, 200, 255].repeat(w as usize * h as usize))
            });
            match made {
                Err(e) if e == super::super::NO_FFMPEG => return eprintln!("skipped: no ffmpeg"),
                other => other.unwrap(),
            }
            let mut times = Vec::new();
            let count = super::read(&out, &mut |_, _, _, at| {
                times.push(at);
                true
            });
            let _ = std::fs::remove_dir_all(&dir);
            assert_eq!(count.unwrap(), 3);
            assert_eq!(times, [0.0, 10.0, 20.0]);
        }

        /// Read from a frame part way on, that frame comes first, by its picture and its time.
        #[test]
        fn a_video_read_by_ffmpeg_from_a_frame_on_begins_with_it() {
            use crate::timelapse::scrub_tests::{number_of, numbered};
            let dir = std::env::temp_dir().join(format!("procraft-ffmpeg-seek-{}", std::process::id()));
            let _ = std::fs::create_dir_all(&dir);
            let out = dir.join("seek.mp4");
            let rate = menrva_core::frame_rate(30.0);
            let made = super::write(&out, 320, 256, rate, false, 1_000_000, None, 90, |i, w, h| {
                Some(numbered(i as u32, w, h))
            });
            match made {
                Err(e) if e == super::super::NO_FFMPEG => return eprintln!("skipped: no ffmpeg"),
                other => other.unwrap(),
            }
            let mut reader = super::Reader::open(&out).unwrap();
            for i in [47, 0, 89, 30, 1] {
                reader.seek(i).unwrap();
                for i in i..(i + 2).min(90) {
                    let (at, picture) = reader.frame(|_| true).unwrap().unwrap();
                    let (rgba, w, h) = picture.unwrap();
                    assert_eq!((number_of(&rgba, w, h), (at * 30.0).round() as u32), (i, i));
                }
            }
            drop(reader);
            let _ = std::fs::remove_dir_all(&dir);
        }

        #[test]
        fn frames_made_into_a_video_by_ffmpeg_come_back() {
            let dir = std::env::temp_dir().join(format!("procraft-ffmpeg-{}", std::process::id()));
            let _ = std::fs::create_dir_all(&dir);
            let out = dir.join("made.mp4");
            // six frames, each a flat colour
            let colour = |i: usize| [(i * 40) as u8, 200 - (i * 30) as u8, 90, 255];
            let rate = menrva_core::frame_rate(6.0);
            let made = super::write(&out, 64, 48, rate, false, 1_000_000, None, 6, |i, w, h| {
                Some(colour(i).repeat(w as usize * h as usize))
            });
            match made {
                Err(e) if e == super::super::NO_FFMPEG => return eprintln!("skipped: no ffmpeg"),
                other => other.unwrap(),
            }
            let mut frames = Vec::new();
            let count = super::read(&out, &mut |rgba, w, h, at| {
                frames.push((rgba, w, h, at));
                true
            })
            .unwrap();
            let _ = std::fs::remove_dir_all(&dir);
            assert_eq!(count, 6);
            for (i, (rgba, w, h, at)) in frames.iter().enumerate() {
                assert_eq!((*w, *h), (64, 48));
                assert!((at - i as f64 / 6.0).abs() < 1e-6);
                // the middle pixel near its colour (the video's own rounding and colour subsampling)
                let mid = ((24 * 64 + 32) * 4) as usize;
                let want = colour(i);
                assert!(
                    (0..3).all(|c| (i32::from(rgba[mid + c]) - i32::from(want[c])).abs() <= 6),
                    "{i}: {:?}",
                    &rgba[mid..mid + 4]
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn native_video_generated_rgba_exact_frame_shape_and_owned_bgrx_bytes() {
        let len = super::rgba_frame_bytes(257, 19).unwrap();
        assert_eq!(len, 257 * 19 * 4);
        assert!(super::rgba_frame_bytes(0, 19).is_err());
        assert!(super::rgba_frame_bytes(u32::MAX, 2).is_err());
        assert!(super::rgba_frame_bytes(32768, 32768).is_err());
        for n in [0, len - 4, len - 1, len + 1, len + 4] {
            assert_eq!(super::exact_rgba_frame(Some(vec![0; n]), len).unwrap_err(), super::BAD_RGBA_FRAME);
        }
        assert_eq!(super::exact_rgba_frame(None, len).unwrap_err(), "a frame couldn't be drawn");
        let original: Vec<u8> = (0..len).map(|i| ((i * 107 + i / 7 + 29) & 255) as u8).collect();
        let legacy: Vec<u8> = original.as_chunks::<4>().0.iter().flat_map(|&[r, g, b, _]| [b, g, r, 255]).collect();
        let mut owned = original.clone();
        let (ptr, capacity) = (owned.as_ptr(), owned.capacity());
        owned = super::exact_rgba_frame(Some(owned), len).unwrap();
        super::native_bgrx(&mut owned);
        assert_eq!((owned.as_ptr(), owned.capacity()), (ptr, capacity));
        assert_eq!(owned, legacy);
        assert_ne!(owned, original);
    }

    // Exercise the actual writer, not merely its buffer helper: a valid
    // prefix followed by too few/many bytes is not a successful short or
    // misaligned MP4. A fresh valid retry has the exact number and shape.
    #[test]
    fn native_video_generated_rgba_refuses_malformed_middle_frame_and_retries() {
        let root = std::env::temp_dir().join(format!(
            "menrva-video-frame-shape-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        let out = root.join("movie.mp4");
        for delta in [-4isize, -1, 1, 4] {
            let calls = std::cell::Cell::new(0);
            let made = super::write_mp4(&out, 64, 48, 64, 6.0, false, 4, None, 3, |i, w, h| {
                calls.set(calls.get() + 1);
                let len = super::rgba_frame_bytes(w, h).unwrap();
                let len = if i == 1 { len.checked_add_signed(delta).unwrap() } else { len };
                Some(vec![117; len])
            });
            if made.as_ref().err().is_some_and(|e| e == super::NO_FFMPEG) {
                let _ = std::fs::remove_dir_all(&root);
                return eprintln!("skipped: no ffmpeg");
            }
            assert_eq!(made.unwrap_err(), super::BAD_RGBA_FRAME, "delta {delta}");
            assert_eq!(calls.get(), 2, "a malformed frame must stop the writer");
            assert!(!out.exists(), "failed prefix leaked as a complete movie");
        }
        assert_eq!(
            super::write_mp4(&out, 64, 48, 64, 6.0, false, 4, None, 3, |i, w, h| {
                Some([80 + 40 * i as u8, 90, 180, 255].repeat(w as usize * h as usize))
            })
            .unwrap(),
            (64, 48)
        );
        let mut times = Vec::new();
        let count = super::read_frames(&out, |rgba, w, h, at| {
            assert_eq!((w, h, rgba.len()), (64, 48, 64 * 48 * 4));
            times.push(at);
            true
        })
        .unwrap();
        assert_eq!(count, 3);
        assert_eq!(times.len(), 3);
        for (i, at) in times.into_iter().enumerate() {
            assert!((at - i as f64 / 6.0).abs() < 1e-3);
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    /// A video is read in the colours it says it has: its standard and its range, not those its
    /// height is taken for, whether its frames are skimmed or not. (BT.2020 is left out: the system's
    /// H.264 decoder doesn't tell of it. Its rule has a test of its own below.)
    #[cfg(windows)]
    #[test]
    fn a_video_s_colours_are_read_as_it_says_they_are() {
        let dir = std::env::temp_dir().join(format!("procraft-video-colours-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mut wrong = Vec::new();
        for (size, standard, range) in [
            ("640x360", "bt709", "tv"),
            ("640x360", "smpte170m", "tv"),
            ("640x360", "bt709", "pc"),
            ("640x360", "smpte170m", "pc"),
            ("1280x720", "smpte170m", "tv"),
            ("1280x720", "bt709", "tv"),
        ] {
            let out = dir.join(format!("{size}-{standard}-{range}.mp4"));
            let filter = format!("format=gbrp,scale=out_color_matrix={standard}:out_range={range},format=yuv420p");
            let made = std::process::Command::new("ffmpeg")
                .args(["-v", "error", "-y", "-f", "lavfi", "-i", &format!("color=c=0xC83C1E:size={size}:rate=30")])
                .args(["-vf", &filter, "-frames:v", "4", "-colorspace", standard, "-color_range", range])
                .args(["-c:v", "libx264", "-qp", "4"])
                .arg(&out)
                .status();
            if !made.is_ok_and(|s| s.success()) {
                eprintln!("skipped: no ffmpeg that makes it");
                break;
            }
            for skims in [false, true] {
                let mut reader = super::SystemReader::open(&out).unwrap();
                if skims {
                    reader.skims();
                }
                let (_, picture) = reader.frame(|_| true).unwrap().unwrap();
                let (rgba, w, h) = picture.unwrap();
                let mid = ((h / 2 * w + w / 2) * 4) as usize;
                let got = &rgba[mid..mid + 3];
                println!("{size} {standard} {range}, skimmed {skims}: {got:?}");
                if got.iter().zip([200i32, 60, 30]).any(|(g, want)| (i32::from(*g) - want).abs() > 4) {
                    wrong.push(format!("{size} {standard} {range}, skimmed {skims}: {got:?}"));
                }
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert!(wrong.is_empty(), "not 200, 60, 30: {wrong:#?}");
    }

    /// A colour made YUV by each standard, in the whole range and the usual one, comes back as it was.
    #[test]
    fn each_standard_s_yuv_comes_back_as_the_colour_it_was_made_of() {
        use super::{Matrix, Standard};
        let (r, g, b) = (200.0_f64, 60.0, 30.0);
        for (standard, kr, kb) in
            [(Standard::Bt601, 0.299, 0.114), (Standard::Bt709, 0.2126, 0.0722), (Standard::Bt2020, 0.2627, 0.0593)]
        {
            for full in [false, true] {
                let light = kr * r + (1.0 - kr - kb) * g + kb * b;
                let (u, v) = ((b - light) / (2.0 * (1.0 - kb)), (r - light) / (2.0 * (1.0 - kr)));
                let (ys, cs, black) = if full { (1.0, 1.0, 0.0) } else { (219.0 / 255.0, 224.0 / 255.0, 16.0) };
                let byte = |v: f64| v.round() as u8;
                let (y, u, v) = (byte(black + light * ys), byte(128.0 + u * cs), byte(128.0 + v * cs));
                let mut out = [0u8; 16];
                Matrix { standard, full }.rgba(&[y, y, y, y, u, v], 2, 2, (0, 0), &mut out, 2);
                for pixel in out.as_chunks::<4>().0 {
                    let off = pixel.iter().zip([200i32, 60, 30, 255]).map(|(g, w)| (i32::from(*g) - w).abs()).max();
                    assert!(off.unwrap() <= 2, "{standard:?}, whole range {full}: {pixel:?}");
                }
            }
        }
    }

    /// A video one of whose frames can't be drawn leaves nothing where it was going (the encoder had
    /// ended a short video there, which looked made).
    #[test]
    fn a_video_that_fails_part_way_leaves_nothing() {
        let dir = std::env::temp_dir().join(format!("procraft-failed-video-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let out = dir.join("failed.mp4");
        let (w, h) = (64u32, 64u32);
        let made = super::write_mp4(&out, w, h, w, 30.0, false, 4, None, 6, |i, w, h| {
            (i < 3).then(|| (0..w * h).flat_map(|_| [128u8, 128, 128, 255]).collect())
        });
        let left = out.exists();
        let _ = std::fs::remove_dir_all(&dir);
        match made {
            Err(e) if e == super::NO_FFMPEG => eprintln!("skipped: no ffmpeg"),
            Err(_) => assert!(!left, "a video cut short was left"),
            Ok(size) => panic!("made with a frame missing: {size:?}"),
        }
    }

    /// A video whose width the encoder pads (850: even, not a multiple of 16) comes back as it was
    /// made, each row in its place: an edge down the middle stays straight, not slanted.
    #[test]
    fn a_video_of_a_width_the_encoder_pads_comes_back_unslanted() {
        let dir = std::env::temp_dir().join(format!("procraft-padded-video-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let out = dir.join("padded.mp4");
        let (w, h) = (850u32, 480u32);
        let made = super::write_mp4(&out, w, h, w, 30.0, false, 4, None, 3, |_, w, h| {
            Some(
                (0..w * h).flat_map(|i| if i % w < w / 2 { [20, 20, 20, 255] } else { [235, 235, 235, 255] }).collect(),
            )
        });
        match made {
            Err(e) if e == super::NO_FFMPEG => return eprintln!("skipped: no ffmpeg"),
            other => assert_eq!(other.unwrap(), (w, h)),
        }
        let mut edges = Vec::new();
        let mut sizes = Vec::new();
        let count = super::read_frames(&out, |rgba, fw, fh, _| {
            sizes.push((fw, fh));
            // each row's edge: its first light pixel
            for row in rgba.chunks(fw as usize * 4).take(fh as usize) {
                edges.push(row.chunks(4).position(|p| p[1] > 128).unwrap_or(usize::MAX));
            }
            true
        });
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(count.unwrap(), 3);
        assert!(sizes.iter().all(|&s| s == (w, h)), "{sizes:?}");
        let (least, most) = (edges.iter().min().copied().unwrap(), edges.iter().max().copied().unwrap());
        assert!(most - least <= 4 && least.abs_diff(w as usize / 2) <= 4, "edges from {least} to {most}");
    }

    /// Videos too small for a GPU's encoder are made on the processor (NVIDIA's made nothing of a
    /// 64 × 48 one, see `a_slow_video_shows_each_frame_ten_seconds`); the sizes exports are usually
    /// made at may go to a GPU's.
    #[cfg(windows)]
    #[test]
    fn small_videos_are_made_by_the_processor_s_encoder() {
        use super::system::gpu_encoder_for;
        for (w, h) in [(64, 48), (146, 50), (200, 200), (255, 1080), (1920, 254), (4096, 64)] {
            assert!(!gpu_encoder_for(w, h), "{w} x {h}");
        }
        for (w, h) in [(256, 256), (850, 480), (1280, 720), (1920, 1080), (4096, 2304)] {
            assert!(gpu_encoder_for(w, h), "{w} x {h}");
        }
    }

    /// Frames at a tenth of a frame a second through the system's writer: each shows for ten
    /// seconds, its time exact.
    #[test]
    fn a_slow_video_shows_each_frame_ten_seconds() {
        let dir = std::env::temp_dir().join(format!("procraft-slow-video-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let out = dir.join("slow.mp4");
        let made = super::write_mp4(&out, 64, 48, 64, 0.1, false, 4, None, 3, |i, w, h| {
            Some([(i * 80) as u8, 90, 200, 255].repeat(w as usize * h as usize))
        });
        match made {
            Err(e) if e == super::NO_FFMPEG => return eprintln!("skipped: no ffmpeg"),
            other => assert_eq!(other.unwrap(), (64, 48)),
        }
        let mut times = Vec::new();
        let count = super::read_frames(&out, |_, _, _, at| {
            times.push(at);
            true
        });
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(count.unwrap(), 3);
        for (i, at) in times.iter().enumerate() {
            assert!((at - 10.0 * i as f64).abs() < 1e-3, "frame {i} at {at}");
        }
    }

    /// A video skimmed (only the frames wanted made RGB, by [`super::Matrix`]) shows the colours it
    /// does played, so a drag's end changes none: at heights on both sides of where the system's
    /// reader takes other colours (576), made by the processor's encoder (those under 256 wide or
    /// high) and by a GPU's, H.264 and HEVC.
    #[test]
    fn a_video_skimmed_shows_the_colours_it_does_played() {
        let dir = std::env::temp_dir().join(format!("procraft-skimmed-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let out = dir.join("skimmed.mp4");
        let colours = [[250, 250, 250], [8, 8, 8], [220, 40, 40], [40, 190, 60], [50, 70, 220], [230, 200, 40]];
        let sizes = [(240u32, 200u32), (240, 576), (240, 578), (320, 256), (850, 576), (850, 578), (1280, 960)];
        for (w, h, hevc) in sizes.into_iter().flat_map(|(w, h)| [(w, h, false), (w, h, true)]) {
            let made = super::write_mp4(&out, w, h, w.max(h), 30.0, hevc, 4, Some(30), 3, |_, w, h| {
                Some((0..w * h).flat_map(|n| colours[(n % w * 6 / w) as usize]).collect::<Vec<u8>>())
                    .map(|rgb| rgb.chunks(3).flat_map(|c| [c[0], c[1], c[2], 255]).collect())
            });
            match made {
                Err(e) if e == super::NO_FFMPEG => return eprintln!("skipped: no ffmpeg"),
                Err(e) if hevc => {
                    eprintln!("no HEVC encoder here: {e}");
                    continue;
                }
                other => assert_eq!(other.unwrap(), (w, h)),
            }
            let first = |skims: bool| {
                let mut reader = super::Reader::open(&out).unwrap();
                if skims {
                    reader.skims();
                }
                reader.frame(|_| true).unwrap().unwrap().1.unwrap()
            };
            let (played, skimmed) = (first(false), first(true));
            assert_eq!((played.1, played.2), (skimmed.1, skimmed.2));
            let mut off = Vec::new();
            for bar in 0..6 {
                let at = ((h / 2 * w + (bar * 2 + 1) * w / 12) * 4) as usize;
                off.push((&played.0[at..at + 3], &skimmed.0[at..at + 3]));
            }
            assert!(
                off.iter().all(|(a, b)| a.iter().zip(*b).all(|(a, b)| a.abs_diff(*b) <= 3)),
                "{w} x {h}, HEVC {hevc}: {off:?}"
            );
            // and those it was made of, but for what the encoder loses
            let near =
                |(got, made): (&(&[u8], &[u8]), &[u8; 3])| got.1.iter().zip(made).all(|(a, b)| a.abs_diff(*b) <= 16);
            assert!(off.iter().zip(&colours).all(near), "{w} x {h}, HEVC {hevc}, made of {colours:?}: {off:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
