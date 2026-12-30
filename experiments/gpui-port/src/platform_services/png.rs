//! Resource admission before asking the core decoder to interpret a static PNG.
//! The decoder remains authoritative for pixels, CRCs, orientation and errors.
use super::admission::Error;

const MAX_FILE: usize = 128 * 1024 * 1024;
const MAX_PIXELS: u64 = 32_000_000;
const MAX_SIDE: u32 = 16_384;

pub fn check_size(width: u32, height: u32) -> Result<(), Error> {
    if !(1..=MAX_SIDE).contains(&width)
        || !(1..=MAX_SIDE).contains(&height)
        || u64::from(width) * u64::from(height) > MAX_PIXELS
    {
        return Err(Error::Unsupported);
    }
    Ok(())
}

/// Own encoded bytes without assuming that a GPUI image ID authenticates them.
#[derive(Debug)]
pub struct Png(Vec<u8>);

impl Png {
    /// Constant work on the UI thread. Full chunk inspection belongs to the worker.
    pub fn new(bytes: Vec<u8>) -> Result<Self, Error> {
        if bytes.len() > MAX_FILE || !bytes.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR") {
            return Err(Error::Unsupported);
        }
        let Some([a, b, c, d, e, f, g, h, 8, 2 | 6, 0, 0, 0 | 1]) = bytes.get(16..29) else {
            return Err(Error::Unsupported);
        };
        check_size(u32::from_be_bytes([*a, *b, *c, *d]), u32::from_be_bytes([*e, *f, *g, *h]))?;
        Ok(Self(bytes))
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.0
    }

    /// Reject animations, ambiguous trailing data and pathological chunk lists.
    pub fn static_bytes(&self) -> Result<&[u8], Error> {
        let mut rest = self.0.get(33..).ok_or(Error::Unsupported)?;
        let mut data = false;
        for _ in 0..65_536 {
            let Some([a, b, c, d]) = rest.get(..4) else { return Err(Error::Unsupported) };
            let size = u32::from_be_bytes([*a, *b, *c, *d]) as usize;
            let kind = rest.get(4..8).ok_or(Error::Unsupported)?;
            rest = rest.get(size.checked_add(12).ok_or(Error::Unsupported)?..).ok_or(Error::Unsupported)?;
            match kind {
                b"acTL" | b"fcTL" | b"fdAT" | b"IHDR" => return Err(Error::Unsupported),
                b"IDAT" => data |= size != 0,
                b"IEND" if size == 0 && data && rest.is_empty() => return Ok(&self.0),
                b"IEND" => return Err(Error::Unsupported),
                _ => {}
            }
        }
        Err(Error::Unsupported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Framing only. These deliberately omit valid CRCs and compressed pixels.
    fn frame(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        bytes.extend(width.to_be_bytes());
        bytes.extend(height.to_be_bytes());
        bytes.extend(b"\x08\x06\0\0\0....");
        bytes
    }

    #[test]
    fn dimensions_checked_before_decode() {
        for (w, h) in [(0, 1), (1, 0), (u32::MAX, u32::MAX), (16385, 2), (8000, 4001)] {
            assert!(Png::new(frame(w, h)).is_err());
        }
        assert!(Png::new(frame(8000, 4000)).is_ok());
        assert!(Png::new(b"<svg/>".to_vec()).is_err());
        assert!(Png::new(b"\x89PNG\r\n\x1a\n".to_vec()).is_err());
    }

    #[test]
    fn truncated_animated_and_multiple_payloads_refused() -> Result<(), Error> {
        let mut bytes = frame(1, 1);
        let idat = b"\0\0\0\x01IDATx....";
        let end = b"\0\0\0\0IEND....";
        for extra in [b"".as_slice(), end, idat, b"\xff\xff\xff\xffIDAT", b"\0\0\0\0acTL...."] {
            let mut bad = bytes.clone();
            bad.extend(extra);
            assert!(Png::new(bad)?.static_bytes().is_err());
        }
        let mut animated = bytes.clone();
        animated.extend(b"\0\0\0\0acTL....");
        animated.extend(idat);
        animated.extend(end);
        assert!(Png::new(animated)?.static_bytes().is_err());
        bytes.extend(idat);
        bytes.extend(end);
        assert_eq!(Png::new(bytes.clone())?.static_bytes()?, bytes);
        bytes.push(0);
        assert!(Png::new(bytes)?.static_bytes().is_err());
        Ok(())
    }
}
