//! Bounded, source-pinned differential fixture declarations for native parity.
//! This module contains no GPUI, GPU, OS input or package runner. A successful
//! comparison checks the supplied artifacts, not whether a human or a native
//! window actually produced them. Review retained native provenance separately.

pub const SHIPPING_TREE: &str = "d50048b7ac60c95b6b689991c2b41ea0143e9b2b";

/// Standard SHA-256 over fixture/evidence bytes, independent of Git object
/// encoding. No key material or signatures are handled here. Bound fixture
/// sizes so malformed evidence cannot force unbounded checker work.
pub const MAX_BLOB_BYTES: usize = 32 * 1024 * 1024;
const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98,
    0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786,
    0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8,
    0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13,
    0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819,
    0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a,
    0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
    0xc67178f2,
];
fn sha_block(state: &mut [u32; 8], block: &[u8]) -> Option<()> {
    let mut w = [0u32; 64];
    for (word, bytes) in w.iter_mut().zip(block.as_chunks::<4>().0.iter()) {
        *word = u32::from_be_bytes(*bytes);
    }
    for i in 16..64 {
        let x = *w.get(i - 15)?;
        let y = *w.get(i - 2)?;
        let s0 = x.rotate_right(7) ^ x.rotate_right(18) ^ (x >> 3);
        let s1 = y.rotate_right(17) ^ y.rotate_right(19) ^ (y >> 10);
        let next = w.get(i - 16)?.wrapping_add(s0).wrapping_add(*w.get(i - 7)?).wrapping_add(s1);
        *w.get_mut(i)? = next;
    }
    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
    for (k, word) in K.into_iter().zip(w) {
        let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
        let ch = (e & f) ^ (!e & g);
        let t1 = h.wrapping_add(s1).wrapping_add(ch).wrapping_add(k).wrapping_add(word);
        let t2 =
            (a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22)).wrapping_add((a & b) ^ (a & c) ^ (b & c));
        h = g;
        g = f;
        f = e;
        e = d.wrapping_add(t1);
        d = c;
        c = b;
        b = a;
        a = t1.wrapping_add(t2);
    }
    for (old, new) in state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
        *old = old.wrapping_add(new);
    }
    Some(())
}
pub fn sha256(bytes: &[u8]) -> Option<String> {
    if bytes.len() > MAX_BLOB_BYTES {
        return None;
    }
    let mut state = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let (blocks, remainder) = bytes.as_chunks::<64>();
    for block in blocks {
        sha_block(&mut state, block)?;
    }
    let mut tail = [0u8; 128];
    tail.get_mut(..remainder.len())?.copy_from_slice(remainder);
    *tail.get_mut(remainder.len())? = 0x80;
    let padded = if remainder.len() < 56 { 64 } else { 128 };
    let length = u64::try_from(bytes.len()).ok()?.checked_mul(8)?;
    tail.get_mut(padded - 8..padded)?.copy_from_slice(&length.to_be_bytes());
    for block in tail.get(..padded)?.as_chunks::<64>().0.iter() {
        sha_block(&mut state, block)?;
    }
    Some(state.into_iter().map(|w| format!("{w:08x}")).collect::<Vec<_>>().concat())
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum FixtureId {
    CanvasDot,
    Multiply,
    OraExchange,
    SelectionHistory,
    WetPlainPressure,
    WetBoundAgedPressure,
    ModelSquares,
    Munsell,
    Cam16,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Availability {
    ReadyRecipe,
    /// Shipping tests themselves are ignored without the original CIE data.
    ExternalReferencesMissing,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeRequirement {
    WindowAndGpu,
    WindowGpuAndPhysicalTablet,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Encoding {
    /// Exact RGBA bytes read through the shipping core's layer/composite API.
    NativeSrgbRgba8,
    /// Decoded straight RGBA sRGB PNG, top-row first, no PNG metadata.
    StraightSrgbRgba8,
    /// Exact native package texture bytes, including alpha; no display correction.
    NativeModelRgba8,
    /// Opaque raw material plane bytes, not colour-managed pixels.
    OpaqueDataRgba8,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Shape {
    Pixels { width: u32, height: u32, planes: u8, encoding: Encoding },
    Bytes { schema: &'static str, exact_len: Option<usize> },
    F64Le { count: usize, schema: &'static str },
}
impl Shape {
    fn valid_bytes(self, bytes: &[u8]) -> bool {
        if bytes.is_empty() || bytes.len() > MAX_BLOB_BYTES {
            return false;
        }
        match self {
            Self::Pixels { width, height, planes, .. } => {
                width > 0
                    && height > 0
                    && planes > 0
                    && u64::from(width)
                        .checked_mul(u64::from(height))
                        .and_then(|n| n.checked_mul(u64::from(planes) * 4))
                        == u64::try_from(bytes.len()).ok()
            }
            Self::Bytes { schema, exact_len } => !schema.is_empty() && exact_len.is_none_or(|n| n == bytes.len()),
            Self::F64Le { count, schema } => !schema.is_empty() && count.checked_mul(8) == Some(bytes.len()),
        }
    }
}
const fn image(w: u32, h: u32, encoding: Encoding) -> Shape {
    Shape::Pixels { width: w, height: h, planes: 1, encoding }
}
const fn record(schema: &'static str) -> Shape {
    Shape::Bytes { schema, exact_len: None }
}
const RAW: Shape = Shape::Pixels { width: 96, height: 96, planes: 7, encoding: Encoding::OpaqueDataRgba8 };
const WET_VISIBLE: Shape = image(96, 96, Encoding::NativeSrgbRgba8);
const CANVAS: Shape = image(64, 64, Encoding::NativeSrgbRgba8);
const HISTORY: Shape = image(32, 32, Encoding::NativeSrgbRgba8);
const ORA: Shape = image(16, 12, Encoding::StraightSrgbRgba8);
const MODEL: Shape = image(96, 96, Encoding::NativeModelRgba8);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SourceFile {
    pub path: &'static str,
    pub sha256: &'static str,
    pub size: usize,
}
#[derive(Clone, Copy, Debug)]
pub struct Blob<'a> {
    pub path: &'a str,
    pub bytes: &'a [u8],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Reference {
    OraRed,
    OraBlue,
    OraMerged,
    HistoryRed,
    HistoryGreen,
    HistoryBlue,
    ModelBase,
    ModelShade,
    ModelMask,
    ModelRoughness,
    ModelMetalness,
    MunsellRecord,
    OraRefusal,
    HistoryBoundary,
    WetFacts,
}
fn pixels(width: u32, height: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
    (0..height).flat_map(|y| (0..width).flat_map(|x| f(x, y)).collect::<Vec<_>>()).collect()
}
/// Independent CPU oracle derived only from the exact shipping test literals.
/// These are expected bytes, never claimed renders or user artwork.
pub fn reference_bytes(reference: Reference) -> Vec<u8> {
    use Reference::*;
    let red = |x, y| if (1..7).contains(&x) && (1..7).contains(&y) { [255, 0, 0, 255] } else { [0; 4] };
    let blue = |x, y| if (8..12).contains(&x) && (2..6).contains(&y) { [0, 0, 255, 255] } else { [0; 4] };
    match reference {
        OraRed => pixels(16,12,red),
        OraBlue => pixels(16,12,blue),
        OraMerged => pixels(16,12,|x,y| { let px @ [_,_,_,a] = blue(x,y); if a > 0 { px } else { red(x,y) } }),
        HistoryRed => [255,0,0,255].repeat(32*32),
        HistoryGreen => [0,255,0,255].repeat(32*32),
        HistoryBlue => [0,0,255,255].repeat(32*32),
        ModelBase => pixels(96,96,|_,y| if y < 48 { [255,0,0,255] } else { [0,0,255,255] }),
        ModelShade => pixels(96,96,|x,_| if x < 48 { [0,60,0,120] } else { [0;4] }),
        ModelMask => pixels(96,96,|x,_| if x < 24 { [0,0,0,255] } else { [255;4] }),
        ModelRoughness => pixels(96,96,|x,_| { let v=(x*2) as u8; [v,v,v,255] }),
        ModelMetalness => pixels(96,96,|_,y| if y < 48 { [200,200,200,255] } else { [0;4] }),
        MunsellRecord => {
            // Fields: 2745 total, 2734 chromatic, 40 pages; then N0..N10
            // RGB + gamut, then four exact H-index/V-tenths/C sample records,
            // then absence of synthetic H=0/V=0/C=2. Not screen-sampled RGB.
            b"2745,2734,40\n000000:1\n1C1C1C:1\n313131:1\n484848:1\n606060:1\n797979:1\n939393:1\nADADAD:1\nC8C8C8:1\nE3E3E3:1\nFFFFFF:1\n39,10,2:2B151F:1\n39,10,12:52002F:0\n13,10,4:102100:0\n16,10,8:002906:0\n0,0,2:absent\n".to_vec()
        }
        OraRefusal => b"inconsistent-offset:refused\n".to_vec(),
        // Reopened saved selection count, then undo/redo availability AFTER
        // the specific operations listed in FIXTURES' trace, not all history.
        WetFacts => b"disabled:identity;invalid:refused;zero:identity;yield:identity;low:moved;high:moved;introduced=0;returned=0;picked=0;deposited=0;fixed=0;stock=conserved;brush=unchanged;colour=unchanged;reopen-settings=none\n".to_vec(),
        HistoryBoundary => b"redo-branch:saved=0;redo-green=1;redo-next=0;undo-red=1;older-undo=1\nundo-branch:saved=0;undo-green=1;undo-next=0;redo-blue=1;redo-next=0\n".to_vec(),
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Rule {
    ExactPair,
    ExactReference {
        kind: Reference,
        sha256: &'static str,
    },
    /// Actual source test's exact pixel observations; full pair still exact.
    ExactProbes(&'static [Probe]),
    /// This *single* sampled pixel, not arbitrary full image tolerance.
    MultiplyProbe,
    /// Exact published CAM16 vector case tolerance, not screen RGB.
    Cam16Vectors,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Probe {
    pub x: u32,
    pub y: u32,
    pub rgba: [u8; 4],
}
const WHITE: Probe = Probe { x: 32, y: 32, rgba: [255; 4] };
const BLACK: Probe = Probe { x: 32, y: 32, rgba: [0, 0, 0, 255] };
const CORNER: Probe = Probe { x: 2, y: 2, rgba: [255; 4] };
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OutputSpec {
    pub id: &'static str,
    pub shape: Shape,
    pub rule: Rule,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fixture {
    pub id: FixtureId,
    pub sources: &'static [SourceFile],
    pub anchor: &'static str,
    pub availability: Availability,
    pub native: NativeRequirement,
    /// Exact canonical logical action trace, observed in each native host.
    /// Native raw event trace/logs must also be retained, not substituted.
    pub trace: &'static str,
    pub outputs: &'static [OutputSpec],
}
macro_rules! out {
    ($id:literal, $shape:expr, $rule:expr) => {
        OutputSpec { id: $id, shape: $shape, rule: $rule }
    };
}

pub const FIXTURES: &[Fixture] = &[
    Fixture {
        id: FixtureId::CanvasDot,
        sources: &[SourceFile {
            path: "crates/gpu/tests/canvas.rs",
            sha256: "737253c81a7cd5a193430975aa43ca22ac3fec1b600ad8faef870c5b17e94fc8",
            size: 647611,
        }],
        anchor: "paint_undo_redo",
        native: NativeRequirement::WindowAndGpu,
        availability: Availability::ReadyRecipe,
        trace: "new:64x64;before;paint:black:1:32,32:r8;live;commit;undo;redo",
        outputs: &[
            out!("before", CANVAS, Rule::ExactProbes(&[WHITE])),
            out!("live", CANVAS, Rule::ExactProbes(&[BLACK])),
            out!("committed", CANVAS, Rule::ExactProbes(&[BLACK, CORNER])),
            out!("layer", CANVAS, Rule::ExactProbes(&[BLACK])),
            out!("undone", CANVAS, Rule::ExactProbes(&[WHITE])),
            out!("redone", CANVAS, Rule::ExactProbes(&[BLACK])),
            out!("history", record("canvas-dot-history-v1"), Rule::ExactPair),
        ],
    },
    Fixture {
        id: FixtureId::Multiply,
        sources: &[SourceFile {
            path: "crates/gpu/tests/layers.rs",
            sha256: "76dab0e9fcd7a0348047b431cac390d2444a0e121cab201dd2803753ee4992d0",
            size: 106615,
        }],
        anchor: "separable_blend_modes_match_the_definitions (Multiply subset)",
        native: NativeRequirement::WindowAndGpu,
        availability: Availability::ReadyRecipe,
        trace: "new:16x16;fill-bottom:200,90,30;add-top;fill:60,140,250;blend:multiply;sample:8,8",
        outputs: &[
            out!("composite", image(16, 16, Encoding::NativeSrgbRgba8), Rule::ExactPair),
            out!("center", image(1, 1, Encoding::NativeSrgbRgba8), Rule::MultiplyProbe),
        ],
    },
    Fixture {
        id: FixtureId::OraExchange,
        sources: &[
            SourceFile {
                path: "crates/core/tests/openraster_gimp_native.rs",
                sha256: "da1154c5f01e280159548a830d6147b17097a397945579911fb0c17116339c29",
                size: 6272,
            },
            SourceFile {
                path: "crates/core/tests/fixtures/openraster/README.md",
                sha256: "3e7b26bec9b7db8dc6d8c5c0500bedd15bc073982e71110e483cac8aa5669b0b",
                size: 908,
            },
            SourceFile {
                path: "crates/core/tests/fixtures/openraster/gimp-3.0.4-full-canvas.ora",
                sha256: "bf5b35577835a8e4131bbdc2cd5b0a07bb007c538cbea6a92856d7f9a88c4fab",
                size: 8279,
            },
            SourceFile {
                path: "crates/core/tests/fixtures/openraster/gimp-3.0.4-offset-inconsistent.ora",
                sha256: "be95385692319ff9860e6cc354ccc47e17b7f2693fc89869d0785a1a35b8dc9e",
                size: 11835,
            },
            SourceFile {
                path: "crates/core/tests/fixtures/openraster/gimp-full-canvas.py",
                sha256: "be0184573f9ec7a618e21072f269601898bf546ac82a3da41ce13115a2e7d934",
                size: 835,
            },
            SourceFile {
                path: "crates/core/tests/fixtures/openraster/gimp-offset.py",
                sha256: "d35a7a277725ffb270ae134a7977efa666672275d7871686fa15874ece35621c",
                size: 745,
            },
        ],
        anchor: "actual_gimp_public_native_exchange_and_negative_metadata (positive and original negative)",
        native: NativeRequirement::WindowAndGpu,
        availability: Availability::ReadyRecipe,
        trace: "open:full-canvas;native-export:ora;decode:names,red,blue,merged;open:offset-inconsistent;refused",
        outputs: &[
            out!(
                "red",
                ORA,
                Rule::ExactReference {
                    kind: Reference::OraRed,
                    sha256: "e952dda191abf4520da83328628e73da64b5ee3d63fc2fc6bf3cb433e57e9964"
                }
            ),
            out!(
                "blue",
                ORA,
                Rule::ExactReference {
                    kind: Reference::OraBlue,
                    sha256: "fbc355d8813719631568c7a978c94a866ece9d29223376faf55844f3cae66fce"
                }
            ),
            out!(
                "merged",
                ORA,
                Rule::ExactReference {
                    kind: Reference::OraMerged,
                    sha256: "6dd5bcc30681a73125fca524d321e41d567aca417c441667e446f2c83d90236f"
                }
            ),
            out!(
                "refusal",
                record("ora-negative-v1"),
                Rule::ExactReference {
                    kind: Reference::OraRefusal,
                    sha256: "ba930efd05a70daedf5b14219a71875cbeab56c0cc11f1156c0e06c358de0449"
                }
            ),
            out!("stack", record("ora-layer-stack-v1"), Rule::ExactPair),
        ],
    },
    Fixture {
        id: FixtureId::SelectionHistory,
        sources: &[
            SourceFile {
                path: "crates/core/src/history_kept_tests.rs",
                sha256: "c105fd0208d865964a228260cb2d14330b15dbbec562db7c4786805e7ff60ca4",
                size: 169278,
            },
            SourceFile {
                path: "crates/core/src/history_size_tests.rs",
                sha256: "410f95a97f54b4576d96cb4e007e1b106311d83315fc80888770ba934c3115df",
                size: 14456,
            },
        ],
        anchor: "actual_session_saved_selection_delete_history_boundary_keeps_nearer_undo_and_redo_after_reopen",
        native: NativeRequirement::WindowAndGpu,
        availability: Availability::ReadyRecipe,
        trace: "two-fresh-32x32:fill-red;rect:4,4,12,12:add;save-selection;clear-selection;fill-green;delete-saved-selection;fill-blue;redo-branch:undo-three,save,reopen,redo,undo;undo-branch:save,reopen,undo,redo",
        outputs: &[
            out!(
                "redo-open",
                HISTORY,
                Rule::ExactReference {
                    kind: Reference::HistoryRed,
                    sha256: "4ab589b8423c13f8f33994356d5b696d9b3b56d968e1939f2088c53b5149e6cf"
                }
            ),
            out!(
                "redo-green",
                HISTORY,
                Rule::ExactReference {
                    kind: Reference::HistoryGreen,
                    sha256: "56419a079049271b37eea3515c12bbafb46578e6ac4db012c61395ef8b2e5a68"
                }
            ),
            out!(
                "redo-undo-red",
                HISTORY,
                Rule::ExactReference {
                    kind: Reference::HistoryRed,
                    sha256: "4ab589b8423c13f8f33994356d5b696d9b3b56d968e1939f2088c53b5149e6cf"
                }
            ),
            out!(
                "undo-open",
                HISTORY,
                Rule::ExactReference {
                    kind: Reference::HistoryBlue,
                    sha256: "590d140f13d7c4fac61d0745e2ece4e5afc4ce50af80f4a8470f5fcf00495101"
                }
            ),
            out!(
                "undo-green",
                HISTORY,
                Rule::ExactReference {
                    kind: Reference::HistoryGreen,
                    sha256: "56419a079049271b37eea3515c12bbafb46578e6ac4db012c61395ef8b2e5a68"
                }
            ),
            out!(
                "undo-redo-blue",
                HISTORY,
                Rule::ExactReference {
                    kind: Reference::HistoryBlue,
                    sha256: "590d140f13d7c4fac61d0745e2ece4e5afc4ce50af80f4a8470f5fcf00495101"
                }
            ),
            out!(
                "boundary",
                record("selection-history-boundary-v1"),
                Rule::ExactReference {
                    kind: Reference::HistoryBoundary,
                    sha256: "11f44dfcfc24666a85cdfdba236f7232df0c55dd824b57086dfc11dd5fc0c8c0"
                }
            ),
            out!("document", record("selection-history-document-v1"), Rule::ExactPair),
        ],
    },
    Fixture {
        id: FixtureId::WetPlainPressure,
        sources: &[
            SourceFile {
                path: "crates/core/src/wet_material/pressure_squeeze_tests.rs",
                sha256: "ae7f9416bcf1b0c8e50d576970dc38098d523f1458afd39ae595e583a41ccc46",
                size: 12972,
            },
            SourceFile {
                path: "crates/core/src/history_size_tests.rs",
                sha256: "410f95a97f54b4576d96cb4e007e1b106311d83315fc80888770ba934c3115df",
                size: 14456,
            },
            SourceFile {
                path: "crates/core/src/oil_render.rs",
                sha256: "3f24531f88a113db213b0d5319cae3d00ad98c220a8ec567828d9a2d30c0b862",
                size: 32826,
            },
        ],
        anchor: "actual_native_pressure_squeeze_plain_material_history",
        native: NativeRequirement::WindowGpuAndPhysicalTablet,
        availability: Availability::ReadyRecipe,
        trace: "new:96x96;seed:0.9:27..62:y44;target:8192;disable-squeeze;no-effect:0.9;reject-invalid;zero-pressure;yield-refusal;enable-squeeze;low:0.2;undo;high:0.9;save;reopen;undo;redo",
        outputs: &[
            out!("seed-raw", RAW, Rule::ExactPair),
            out!("disabled-raw", RAW, Rule::ExactPair),
            out!("low-raw", RAW, Rule::ExactPair),
            out!("high-raw", RAW, Rule::ExactPair),
            out!("undo-raw", RAW, Rule::ExactPair),
            out!("reopen-raw", RAW, Rule::ExactPair),
            out!("redo-raw", RAW, Rule::ExactPair),
            out!("seed-visible", WET_VISIBLE, Rule::ExactPair),
            out!("disabled-visible", WET_VISIBLE, Rule::ExactPair),
            out!("low-visible", WET_VISIBLE, Rule::ExactPair),
            out!("high-visible", WET_VISIBLE, Rule::ExactPair),
            out!("undo-visible", WET_VISIBLE, Rule::ExactPair),
            out!("reopen-visible", WET_VISIBLE, Rule::ExactPair),
            out!("redo-visible", WET_VISIBLE, Rule::ExactPair),
            out!(
                "facts",
                record("wet-observed-facts-v1"),
                Rule::ExactReference {
                    kind: Reference::WetFacts,
                    sha256: "d29b90f66c5ac44e9428ff9173f77535775230e35cfccd9182e9247e745e9f30"
                }
            ),
            out!("binding-custody", record("wet-custody-v1"), Rule::ExactPair),
            out!("history", record("wet-history-v1"), Rule::ExactPair),
        ],
    },
    Fixture {
        id: FixtureId::WetBoundAgedPressure,
        sources: &[
            SourceFile {
                path: "crates/core/src/wet_material/pressure_squeeze_tests.rs",
                sha256: "ae7f9416bcf1b0c8e50d576970dc38098d523f1458afd39ae595e583a41ccc46",
                size: 12972,
            },
            SourceFile {
                path: "crates/core/src/history_size_tests.rs",
                sha256: "410f95a97f54b4576d96cb4e007e1b106311d83315fc80888770ba934c3115df",
                size: 14456,
            },
            SourceFile {
                path: "crates/core/src/oil_render.rs",
                sha256: "3f24531f88a113db213b0d5319cae3d00ad98c220a8ec567828d9a2d30c0b862",
                size: 32826,
            },
        ],
        anchor: "actual_native_pressure_squeeze_bound_material_history / actual_native_pressure_squeeze_aged_material_history",
        native: NativeRequirement::WindowGpuAndPhysicalTablet,
        availability: Availability::ExternalReferencesMissing,
        trace: "original-CIE-D65-and-CMF-required;bound-and-aged:seed;explicit-model-time;pressure;save,reopen,undo,redo",
        outputs: &[
            out!("seed-raw", RAW, Rule::ExactPair),
            out!("disabled-raw", RAW, Rule::ExactPair),
            out!("low-raw", RAW, Rule::ExactPair),
            out!("high-raw", RAW, Rule::ExactPair),
            out!("undo-raw", RAW, Rule::ExactPair),
            out!("reopen-raw", RAW, Rule::ExactPair),
            out!("redo-raw", RAW, Rule::ExactPair),
            out!("seed-visible", WET_VISIBLE, Rule::ExactPair),
            out!("disabled-visible", WET_VISIBLE, Rule::ExactPair),
            out!("low-visible", WET_VISIBLE, Rule::ExactPair),
            out!("high-visible", WET_VISIBLE, Rule::ExactPair),
            out!("undo-visible", WET_VISIBLE, Rule::ExactPair),
            out!("reopen-visible", WET_VISIBLE, Rule::ExactPair),
            out!("redo-visible", WET_VISIBLE, Rule::ExactPair),
            out!(
                "facts",
                record("wet-observed-facts-v1"),
                Rule::ExactReference {
                    kind: Reference::WetFacts,
                    sha256: "d29b90f66c5ac44e9428ff9173f77535775230e35cfccd9182e9247e745e9f30"
                }
            ),
            out!("binding-custody", record("wet-custody-v1"), Rule::ExactPair),
            out!("history", record("wet-history-v1"), Rule::ExactPair),
        ],
    },
    Fixture {
        id: FixtureId::ModelSquares,
        sources: &[
            SourceFile {
                path: "crates/core/src/scene3d/package/tests.rs",
                sha256: "0181042ac04a1e054e74fc8287764af90ef9b78e5fc6a1e566d4287dc1a7cbb5",
                size: 25306,
            },
            SourceFile {
                path: "crates/engine/src/native/model/sample.rs",
                sha256: "fe3ae426edcb02b7c2f86af74d7d665272db96e56d1b8bfdd683a18f9c189471",
                size: 14393,
            },
        ],
        anchor: "a_3d_artworks_package_opens_with_its_texture_sets_layers_and_channels",
        native: NativeRequirement::WindowAndGpu,
        availability: Availability::ReadyRecipe,
        trace: "generate:procedural-squares;open:painted-package;choose:right;read:colour,roughness,metalness,mask;save;reopen",
        outputs: &[
            out!(
                "base",
                MODEL,
                Rule::ExactReference {
                    kind: Reference::ModelBase,
                    sha256: "268ca806819a83d9dfca7df33d0e7708db13e74717b952ac634ee1f5abc84824"
                }
            ),
            out!(
                "shade",
                MODEL,
                Rule::ExactReference {
                    kind: Reference::ModelShade,
                    sha256: "a0f2bdf600c1f3ad18daceac6dabb54e225f2fe48336b1606e3411da69be386c"
                }
            ),
            out!(
                "mask",
                MODEL,
                Rule::ExactReference {
                    kind: Reference::ModelMask,
                    sha256: "2337a062433e4b587114cd0a1f4bc6953c011dc04c64fee1d709e018d989bbca"
                }
            ),
            out!(
                "roughness",
                MODEL,
                Rule::ExactReference {
                    kind: Reference::ModelRoughness,
                    sha256: "a27526490dee1abae7fd3e1e701f8a659fef8f40e8919918b9d4013eb1aecb77"
                }
            ),
            out!(
                "metalness",
                MODEL,
                Rule::ExactReference {
                    kind: Reference::ModelMetalness,
                    sha256: "49a74b82ce7e0ee42116a91ad3225445b81904533bca837e3c231ddc0ac4e295"
                }
            ),
            out!("model-state", record("model-texture-state-v1"), Rule::ExactPair),
            out!("reopened-state", record("model-texture-state-v1"), Rule::ExactPair),
        ],
    },
    Fixture {
        id: FixtureId::Munsell,
        sources: &[
            SourceFile {
                path: "crates/core/src/munsell.rs",
                sha256: "0b7ecee557e1ece8c2a4f2e4a282c06c66813d4748a7cdb53411a85bb278a717",
                size: 39149,
            },
            SourceFile {
                path: "crates/core/src/munsell-real.tsv",
                sha256: "ad40ee5821ffd586485ba0abc721f5895c8e93d8f790e41ece299410f5d8bfe5",
                size: 82194,
            },
            SourceFile {
                path: "crates/core/src/munsell-data-PROVENANCE.md",
                sha256: "576d21f42d8e033c8f0b9d412acf06579032907da15a00339d47809255c41e81",
                size: 1822,
            },
            SourceFile {
                path: "crates/core/src/munsell-data-LICENSE.txt",
                sha256: "cd9efcd4b6ac5218189d90ffc25f9766f8411e62c5526c452145e1cc8b19baf7",
                size: 1465,
            },
        ],
        anchor: "exact_table_all_40_pages_and_neutral_axis / actual_sample_oracles_gamut_before_clip_and_no_fake_entry",
        native: NativeRequirement::WindowAndGpu,
        availability: Availability::ReadyRecipe,
        trace: "open-colour:Munsell;atlas-counts;N0..N10;sample:39,10,2;39,10,12;13,10,4;16,10,8;absent:0,0,2",
        outputs: &[out!(
            "atlas",
            record("munsell-samples-v1"),
            Rule::ExactReference {
                kind: Reference::MunsellRecord,
                sha256: "f30629a22fb67e524857b0decff3a7bfea0bd2e53306be757c25c90fac25d4b8"
            }
        )],
    },
    Fixture {
        id: FixtureId::Cam16,
        sources: &[SourceFile {
            path: "crates/core/src/viewing_conditions.rs",
            sha256: "be22747993bf286c8adccc0592b1f3505f9d3ffe205ec95985f2175a4b414ead",
            size: 19836,
        }],
        anchor: "published_colour_cam16_reference_vectors",
        native: NativeRequirement::WindowAndGpu,
        availability: Availability::ReadyRecipe,
        trace: "open-reference-lab;oracle-vectors:three-published-XYZ-white-LA;Yb20:average:discount=false;black-hue-none",
        outputs: &[
            out!("vectors", Shape::F64Le { count: 18, schema: "CAM16-JChQMs-XYZ-v1" }, Rule::Cam16Vectors),
            out!("black", record("CAM16-black-undefined-hue-v1"), Rule::ExactPair),
        ],
    },
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Host {
    ShippingEgui,
    CandidateGpui,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BlockReason {
    NativeWindowUnavailable,
    GpuUnavailable,
    PhysicalTabletUnavailable,
    ExternalReferencesUnavailable,
    SourceUnavailable,
    NativeRouteUnavailable,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EvidenceClass {
    ContractOnly,
    OffscreenOnly,
    NativeWindowGpu,
    NativeWindowGpuPhysicalTablet,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RunState {
    Completed,
    Failed,
    Skipped,
    Blocked(BlockReason),
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RuntimeTarget {
    LinuxX64Wayland,
    LinuxX64X11,
    LinuxArm64Wayland,
    LinuxArm64X11,
    WindowsX64,
    WindowsArm64,
    MacIntel,
    MacArm64,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Renderer<'a> {
    pub target: RuntimeTarget,
    pub os_and_arch: &'a str,
    pub window_backend: &'a str,
    pub gpu_backend: &'a str,
    pub adapter: &'a str,
    pub driver: &'a str,
    pub working_profile: &'a str,
    pub display_profile_sha256: &'a str,
    pub scale_milli: u32,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Scope<'a> {
    pub shipping_tree: &'a str,
    pub candidate_tree: &'a str,
    pub shipping_binary_sha256: &'a str,
    pub candidate_binary_sha256: &'a str,
    pub renderer: Renderer<'a>,
}
#[derive(Clone, Copy, Debug)]
pub struct HashedBytes<'a> {
    pub bytes: &'a [u8],
    pub sha256: &'a str,
}
impl HashedBytes<'_> {
    fn intact(self) -> bool {
        !self.bytes.is_empty() && is_digest(self.sha256, 64) && sha256(self.bytes).as_deref() == Some(self.sha256)
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Artifact<'a> {
    pub id: &'a str,
    pub shape: Shape,
    pub payload: HashedBytes<'a>,
}
#[derive(Clone, Copy, Debug)]
pub struct Run<'a> {
    pub fixture: FixtureId,
    pub host: Host,
    pub tree: &'a str,
    pub binary_sha256: &'a str,
    pub renderer: Renderer<'a>,
    pub state: RunState,
    pub class: EvidenceClass,
    pub observed_logical_actions: HashedBytes<'a>,
    pub observed_native_events: HashedBytes<'a>,
    pub run_report: HashedBytes<'a>,
    pub artifacts: &'a [Artifact<'a>],
}
/// The integration must open separate disposable writable roots from the same
/// exact immutable source blobs, exercise the actual host window, and return
/// observed native logs and output bytes. No implementation or mock runner in
/// this contract. Use two independent runner instances for a paired run.
pub struct RunRequest<'a> {
    pub fixture: FixtureId,
    pub host: Host,
    pub scope: Scope<'a>,
    pub sources: &'a [Blob<'a>],
    pub disposable_data_root: &'a std::path::Path,
}
pub trait NativeRunner {
    fn collect<'a>(&'a mut self, request: &RunRequest<'_>) -> Result<Run<'a>, BlockReason>;
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Problem {
    UnknownFixture,
    InvalidScope,
    FixtureBlocked(BlockReason),
    MissingSource(&'static str),
    DuplicateSource(&'static str),
    UnexpectedSource(String),
    SourceHash(&'static str),
    WrongRunScope(Host),
    NonCompleted(Host, RunState),
    NativeUnverified(Host),
    TraceMismatch(Host),
    InvalidNativeLog(Host),
    InvalidReport(Host),
    MissingArtifact(Host, &'static str),
    DuplicateArtifact(Host, &'static str),
    UnexpectedArtifact(Host, String),
    WrongShape(Host, &'static str),
    ArtifactHash(Host, &'static str),
    OracleMismatch(Host, &'static str),
    PairMismatch(&'static str),
    RelationMismatch(Host, &'static str),
}

fn is_digest(s: &str, len: usize) -> bool {
    s.len() == len && s.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}
fn valid_scope(scope: Scope<'_>) -> bool {
    let r = scope.renderer;
    scope.shipping_tree == SHIPPING_TREE
        && scope.candidate_tree != scope.shipping_tree
        && is_digest(scope.candidate_tree, 40)
        && is_digest(scope.shipping_binary_sha256, 64)
        && is_digest(scope.candidate_binary_sha256, 64)
        && scope.shipping_binary_sha256 != scope.candidate_binary_sha256
        && [r.os_and_arch, r.window_backend, r.gpu_backend, r.adapter, r.driver, r.working_profile]
            .iter()
            .all(|s| !s.trim().is_empty())
        && is_digest(r.display_profile_sha256, 64)
        && r.scale_milli > 0
}
pub fn fixture(id: FixtureId) -> Option<&'static Fixture> {
    FIXTURES.iter().find(|f| f.id == id)
}

/// Read source files from the exact Git tree, not a changing checkout. Actual
/// bytes are verified here (including external asset bytes where admitted).
pub fn source_problems(f: &Fixture, sources: &[Blob<'_>]) -> Vec<Problem> {
    let mut problems = Vec::new();
    for source in f.sources {
        let mut matching = sources.iter().filter(|s| s.path == source.path);
        let Some(blob) = matching.next() else {
            problems.push(Problem::MissingSource(source.path));
            continue;
        };
        if matching.next().is_some() {
            problems.push(Problem::DuplicateSource(source.path));
        }
        if blob.bytes.len() != source.size || sha256(blob.bytes).as_deref() != Some(source.sha256) {
            problems.push(Problem::SourceHash(source.path));
        }
    }
    for blob in sources {
        if !f.sources.iter().any(|s| s.path == blob.path) {
            problems.push(Problem::UnexpectedSource(blob.path.to_owned()));
        }
    }
    problems
}
fn pixel(shape: Shape, bytes: &[u8], x: u32, y: u32) -> Option<[u8; 4]> {
    let Shape::Pixels { width, height, planes: 1, .. } = shape else { return None };
    if x >= width || y >= height {
        return None;
    }
    let start = usize::try_from((u64::from(y) * u64::from(width) + u64::from(x)).checked_mul(4)?).ok()?;
    bytes.get(start..start.checked_add(4)?)?.try_into().ok()
}
const CAM16_WANT: [f64; 18] = [
    41.73120791,
    0.10335574,
    217.06795977,
    195.37170899,
    0.10743677,
    2.34501507,
    65.42828069,
    49.67956420,
    17.48659243,
    152.06985268,
    42.62473321,
    52.94308868,
    21.36052893,
    50.99381895,
    178.86724266,
    139.78582768,
    53.00732582,
    61.57953092,
];
fn oracle_ok(spec: &OutputSpec, bytes: &[u8]) -> bool {
    if !spec.shape.valid_bytes(bytes) {
        return false;
    }
    match spec.rule {
        Rule::ExactPair => true,
        Rule::ExactReference { kind, sha256: pinned } => {
            let oracle = reference_bytes(kind);
            sha256(&oracle).as_deref() == Some(pinned) && bytes == oracle
        }
        Rule::ExactProbes(probes) => probes.iter().all(|p| pixel(spec.shape, bytes, p.x, p.y) == Some(p.rgba)),
        Rule::MultiplyProbe => {
            let Some([r, g, b, a]) = pixel(spec.shape, bytes, 0, 0) else { return false };
            // Same documented formula as shipping layers.rs::reference, only
            // Multiply case. Tolerance is per RGB channel at (8,8), alpha exact.
            let expected =
                [200u16, 90, 30].into_iter().zip([60u16, 140, 250]).map(|(b, s)| ((b * s + 127) / 255) as u8);
            a == 255 && [r, g, b].into_iter().zip(expected).all(|(got, want)| got.abs_diff(want) <= 2)
        }
        Rule::Cam16Vectors => bytes.as_chunks::<8>().0.iter().zip(CAM16_WANT).all(|(chunk, want)| {
            let got = f64::from_le_bytes(*chunk);
            got.is_finite() && (got - want).abs() < 1e-6
        }),
    }
}
fn artifact<'a>(run: Run<'a>, id: &str) -> Option<&'a Artifact<'a>> {
    run.artifacts.iter().find(|a| a.id == id)
}
fn data<'a>(run: Run<'a>, id: &str) -> Option<&'a [u8]> {
    artifact(run, id).map(|a| a.payload.bytes)
}
fn relation(run: Run<'_>, a: &str, b: &str, equal: bool) -> bool {
    match (data(run, a), data(run, b)) {
        (Some(a), Some(b)) => (a == b) == equal,
        _ => false,
    }
}
fn relations(f: &Fixture, run: Run<'_>) -> Vec<Problem> {
    let mut errors = Vec::new();
    let mut check = |ok: bool, why: &'static str| {
        if !ok {
            errors.push(Problem::RelationMismatch(run.host, why));
        }
    };
    match f.id {
        FixtureId::CanvasDot => {
            check(relation(run, "before", "undone", true), "undo returns exact initial full composite");
            check(relation(run, "committed", "redone", true), "redo returns exact committed full composite");
            check(relation(run, "before", "committed", false), "stroke changed actual composite");
        }
        FixtureId::Multiply => {
            let value = artifact(run, "composite").and_then(|a| pixel(a.shape, a.payload.bytes, 8, 8));
            check(
                value.is_some_and(|v| data(run, "center") == Some(v.as_slice())),
                "center belongs to actual composite",
            );
        }
        FixtureId::WetPlainPressure | FixtureId::WetBoundAgedPressure => {
            for (a, b) in [
                ("seed-raw", "disabled-raw"),
                ("seed-raw", "undo-raw"),
                ("high-raw", "reopen-raw"),
                ("high-raw", "redo-raw"),
                ("seed-visible", "disabled-visible"),
                ("seed-visible", "undo-visible"),
                ("high-visible", "reopen-visible"),
                ("high-visible", "redo-visible"),
            ] {
                check(relation(run, a, b, true), "wet no-op/undo/reopen/redo bytes");
            }
            check(relation(run, "low-raw", "high-raw", false), "actual pressure changes raw material");
            check(relation(run, "seed-raw", "low-raw", false), "low-pressure flow changes raw material");
            check(relation(run, "seed-raw", "high-raw", false), "high-pressure flow changes raw material");
            check(relation(run, "seed-visible", "high-visible", false), "high-pressure flow changes visible material");
        }
        FixtureId::ModelSquares => {
            check(relation(run, "model-state", "reopened-state", true), "model semantic state preserved after reopen")
        }
        FixtureId::Cam16 => {
            check(data(run, "black") == Some(b"J=0;C=0;h=none;Q=0;M=0;s=0\n".as_slice()), "true black undefined hue")
        }
        _ => {}
    }
    errors
}
fn run_problems(f: &Fixture, scope: Scope<'_>, host: Host, run: Run<'_>) -> Vec<Problem> {
    let mut errors = Vec::new();
    let (tree, binary) = match host {
        Host::ShippingEgui => (scope.shipping_tree, scope.shipping_binary_sha256),
        Host::CandidateGpui => (scope.candidate_tree, scope.candidate_binary_sha256),
    };
    if run.fixture != f.id
        || run.host != host
        || run.tree != tree
        || run.binary_sha256 != binary
        || run.renderer != scope.renderer
    {
        errors.push(Problem::WrongRunScope(host));
    }
    if run.state != RunState::Completed {
        errors.push(Problem::NonCompleted(host, run.state));
    }
    let native = match f.native {
        NativeRequirement::WindowAndGpu => {
            matches!(run.class, EvidenceClass::NativeWindowGpu | EvidenceClass::NativeWindowGpuPhysicalTablet)
        }
        NativeRequirement::WindowGpuAndPhysicalTablet => run.class == EvidenceClass::NativeWindowGpuPhysicalTablet,
    };
    if !native {
        errors.push(Problem::NativeUnverified(host));
    }
    if !run.observed_logical_actions.intact() || run.observed_logical_actions.bytes != f.trace.as_bytes() {
        errors.push(Problem::TraceMismatch(host));
    }
    if !run.observed_native_events.intact() {
        errors.push(Problem::InvalidNativeLog(host));
    }
    if !run.run_report.intact() {
        errors.push(Problem::InvalidReport(host));
    }
    for spec in f.outputs {
        let mut matching = run.artifacts.iter().filter(|a| a.id == spec.id);
        let Some(a) = matching.next() else {
            errors.push(Problem::MissingArtifact(host, spec.id));
            continue;
        };
        if matching.next().is_some() {
            errors.push(Problem::DuplicateArtifact(host, spec.id));
        }
        if spec.shape != a.shape || !spec.shape.valid_bytes(a.payload.bytes) {
            errors.push(Problem::WrongShape(host, spec.id));
        }
        if !a.payload.intact() {
            errors.push(Problem::ArtifactHash(host, spec.id));
        }
        if !oracle_ok(spec, a.payload.bytes) {
            errors.push(Problem::OracleMismatch(host, spec.id));
        }
    }
    for a in run.artifacts {
        if !f.outputs.iter().any(|s| s.id == a.id) {
            errors.push(Problem::UnexpectedArtifact(host, a.id.to_owned()));
        }
    }
    errors.extend(relations(f, run));
    errors
}
/// Compare actual, hashed, paired evidence. Even a structurally passing pair
/// does not authenticate its producer. Native provenance and the exact scope
/// in parity_contract must still be reviewed. Unadmitted external assets or
/// blocked hardware are explicit failures, not omitted cells.
pub fn compare(
    id: FixtureId,
    scope: Scope<'_>,
    sources: &[Blob<'_>],
    shipping: Run<'_>,
    candidate: Run<'_>,
) -> Vec<Problem> {
    let Some(f) = fixture(id) else { return vec![Problem::UnknownFixture] };
    let mut errors = source_problems(f, sources);
    if !valid_scope(scope) {
        errors.push(Problem::InvalidScope);
    }
    if f.availability == Availability::ExternalReferencesMissing {
        errors.push(Problem::FixtureBlocked(BlockReason::ExternalReferencesUnavailable));
    }
    errors.extend(run_problems(f, scope, Host::ShippingEgui, shipping));
    errors.extend(run_problems(f, scope, Host::CandidateGpui, candidate));
    for spec in f.outputs {
        // Only the explicitly numerical or single-pixel shipping tolerance
        // may differ; both sides must independently pass that oracle.
        if matches!(spec.rule, Rule::MultiplyProbe | Rule::Cam16Vectors) {
            continue;
        }
        if let (Some(a), Some(b)) = (data(shipping, spec.id), data(candidate, spec.id))
            && a != b
        {
            errors.push(Problem::PairMismatch(spec.id));
        }
    }
    errors
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    const DIGEST_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const DIGEST_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const CANDIDATE: &str = "89de3e8b3762ce88131d0b522cc7f9b58b7f62ae";
    fn scope() -> Scope<'static> {
        Scope {
            shipping_tree: SHIPPING_TREE,
            candidate_tree: CANDIDATE,
            shipping_binary_sha256: DIGEST_A,
            candidate_binary_sha256: DIGEST_B,
            renderer: Renderer {
                target: RuntimeTarget::LinuxX64Wayland,
                os_and_arch: "SYNTHETIC",
                window_backend: "SYNTHETIC",
                gpu_backend: "SYNTHETIC",
                adapter: "SYNTHETIC",
                driver: "SYNTHETIC",
                working_profile: "Srgb",
                display_profile_sha256: DIGEST_A,
                scale_milli: 1000,
            },
        }
    }
    fn run<'a>(
        f: &Fixture,
        host: Host,
        trace: HashedBytes<'a>,
        evidence: HashedBytes<'a>,
        artifacts: &'a [Artifact<'a>],
    ) -> Run<'a> {
        let s = scope();
        let (tree, binary_sha256) = match host {
            Host::ShippingEgui => (s.shipping_tree, s.shipping_binary_sha256),
            Host::CandidateGpui => (s.candidate_tree, s.candidate_binary_sha256),
        };
        // Synthetic declarations test checker behavior, never hardware.
        Run {
            fixture: f.id,
            host,
            tree,
            binary_sha256,
            renderer: s.renderer,
            state: RunState::Completed,
            class: EvidenceClass::ContractOnly,
            observed_logical_actions: trace,
            observed_native_events: evidence,
            run_report: evidence,
            artifacts,
        }
    }
    fn evidence<'a>(bytes: &'a [u8], hash: &'a str) -> HashedBytes<'a> {
        HashedBytes { bytes, sha256: hash }
    }
    fn synthetic_logs() -> (&'static [u8], String) {
        let b = b"SYNTHETIC checker test, not native evidence";
        (b, sha256(b).unwrap())
    }
    #[test]
    fn sha256_standard_and_padding_boundary_vectors() {
        for (bytes, want) in [
            (Vec::new(), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"),
            (b"abc".to_vec(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"),
            (vec![b'a'; 55], "9f4390f8d30c2dd92ec9f095b65e2b9ae9b0a925a5258e241c9f1e910f734318"),
            (vec![b'a'; 56], "b35439a4ac6f0948b6d6f9e3c6af0f5f590ce20f1bde7090ef7970686ec6738a"),
            (vec![b'a'; 64], "ffe054fe7ae0cb6dc65c3af9b61d5209f439851db43d0ba5997337df154668eb"),
            (vec![b'a'; 65], "635361c48bb9eab14198e76ea8ab7f1a41685d6ad62aa9146d301d4f17eb0ae0"),
        ] {
            assert_eq!(sha256(&bytes).as_deref(), Some(want));
        }
    }
    #[test]
    fn inventory_unique_dimensions_reference_hashes_and_mutation_controls() {
        let mut ids = BTreeSet::new();
        let mut references = 0;
        for f in FIXTURES {
            assert!(ids.insert(f.id));
            assert!(!f.anchor.is_empty() && !f.trace.is_empty());
            let mut paths = BTreeSet::new();
            for s in f.sources {
                assert!(paths.insert(s.path));
                assert!(is_digest(s.sha256, 64) && s.size > 0);
            }
            let mut outputs = BTreeSet::new();
            for spec in f.outputs {
                assert!(outputs.insert(spec.id));
                if let Rule::ExactReference { kind, sha256: pinned } = spec.rule {
                    references += 1;
                    let mut bytes = reference_bytes(kind);
                    assert_eq!(sha256(&bytes).as_deref(), Some(pinned));
                    assert!(oracle_ok(spec, &bytes));
                    bytes[0] ^= 1;
                    assert!(!oracle_ok(spec, &bytes));
                }
            }
        }
        assert_eq!(ids.len(), 9);
        assert!(references >= 16);
        assert_eq!(
            fixture(FixtureId::WetBoundAgedPressure).unwrap().availability,
            Availability::ExternalReferencesMissing
        );
    }
    #[test]
    fn source_missing_duplicate_extra_and_wrong_hash_refused() {
        let f = fixture(FixtureId::CanvasDot).unwrap();
        let source = f.sources[0];
        let missing = source_problems(f, &[]);
        assert_eq!(missing, vec![Problem::MissingSource(source.path)]);
        let wrong = Blob { path: source.path, bytes: b"wrong bytes" };
        let extra = Blob { path: "other", bytes: b"unexpected" };
        let errors = source_problems(f, &[wrong, wrong, extra]);
        assert!(errors.contains(&Problem::DuplicateSource(source.path)));
        assert!(errors.contains(&Problem::SourceHash(source.path)));
        assert!(errors.contains(&Problem::UnexpectedSource("other".to_owned())));
    }
    #[test]
    fn shapes_colour_planes_and_oracle_tolerances_are_not_interchangeable() {
        let f = fixture(FixtureId::OraExchange).unwrap();
        let a = f.outputs[0];
        let red = reference_bytes(Reference::OraRed);
        assert!(a.shape.valid_bytes(&red));
        assert!(!image(12, 16, Encoding::StraightSrgbRgba8).eq(&a.shape));
        assert!(!a.shape.valid_bytes(&red[..red.len() - 1]));
        assert!(!RAW.valid_bytes(&vec![0; 96 * 96 * 4]));
        assert!(RAW.valid_bytes(&vec![0; 96 * 96 * 4 * 7]));
        let multiply = fixture(FixtureId::Multiply).unwrap().outputs[1];
        assert!(oracle_ok(&multiply, &[47, 49, 29, 255]));
        assert!(oracle_ok(&multiply, &[45, 51, 29, 255]));
        assert!(!oracle_ok(&multiply, &[44, 49, 29, 255]));
        assert!(!oracle_ok(&multiply, &[47, 49, 29, 254]));
        let cam = fixture(FixtureId::Cam16).unwrap().outputs[0];
        let mut b: Vec<_> = CAM16_WANT.into_iter().flat_map(f64::to_le_bytes).collect();
        assert!(oracle_ok(&cam, &b));
        b[..8].copy_from_slice(&(CAM16_WANT[0] + 2e-6).to_le_bytes());
        assert!(!oracle_ok(&cam, &b));
        b[..8].copy_from_slice(&f64::NAN.to_le_bytes());
        assert!(!oracle_ok(&cam, &b));
    }
    #[test]
    fn run_rejects_contract_offscreen_stale_identity_bad_trace_and_missing_output() {
        let f = fixture(FixtureId::Munsell).unwrap();
        let trace_hash = sha256(f.trace.as_bytes()).unwrap();
        let (log, log_hash) = synthetic_logs();
        let r = run(f, Host::CandidateGpui, evidence(f.trace.as_bytes(), &trace_hash), evidence(log, &log_hash), &[]);
        let errors = run_problems(f, scope(), Host::CandidateGpui, r);
        assert!(errors.contains(&Problem::NativeUnverified(Host::CandidateGpui)));
        assert!(errors.contains(&Problem::MissingArtifact(Host::CandidateGpui, "atlas")));
        let stale = Run {
            tree: SHIPPING_TREE,
            class: EvidenceClass::OffscreenOnly,
            observed_logical_actions: evidence(b"other", &trace_hash),
            observed_native_events: evidence(log, DIGEST_B),
            run_report: evidence(b"", &log_hash),
            ..r
        };
        let errors = run_problems(f, scope(), Host::CandidateGpui, stale);
        for p in [
            Problem::WrongRunScope(Host::CandidateGpui),
            Problem::NativeUnverified(Host::CandidateGpui),
            Problem::TraceMismatch(Host::CandidateGpui),
            Problem::InvalidNativeLog(Host::CandidateGpui),
            Problem::InvalidReport(Host::CandidateGpui),
        ] {
            assert!(errors.contains(&p), "{p:?}");
        }
    }
    #[test]
    fn artifact_mutations_detect_bad_hash_shape_duplicate_and_correctly_rehashed_wrong_reference() {
        let f = fixture(FixtureId::Munsell).unwrap();
        let trace_hash = sha256(f.trace.as_bytes()).unwrap();
        let (log, log_hash) = synthetic_logs();
        let mut bytes = reference_bytes(Reference::MunsellRecord);
        let correct_hash = sha256(&bytes).unwrap();
        bytes[3] ^= 1;
        let wrong =
            Artifact { id: "atlas", shape: record("incorrect-schema"), payload: evidence(&bytes, &correct_hash) };
        let artifacts = [wrong, wrong];
        let r = run(
            f,
            Host::CandidateGpui,
            evidence(f.trace.as_bytes(), &trace_hash),
            evidence(log, &log_hash),
            &artifacts,
        );
        let errors = run_problems(f, scope(), Host::CandidateGpui, r);
        for p in [
            Problem::ArtifactHash(Host::CandidateGpui, "atlas"),
            Problem::WrongShape(Host::CandidateGpui, "atlas"),
            Problem::DuplicateArtifact(Host::CandidateGpui, "atlas"),
            Problem::OracleMismatch(Host::CandidateGpui, "atlas"),
        ] {
            assert!(errors.contains(&p), "{p:?}");
        }
        let changed_hash = sha256(&bytes).unwrap();
        let correct_shape = Artifact { shape: f.outputs[0].shape, payload: evidence(&bytes, &changed_hash), ..wrong };
        let artifacts = [correct_shape];
        let errors = run_problems(f, scope(), Host::CandidateGpui, Run { artifacts: &artifacts, ..r });
        assert!(!errors.contains(&Problem::ArtifactHash(Host::CandidateGpui, "atlas")));
        assert!(errors.contains(&Problem::OracleMismatch(Host::CandidateGpui, "atlas")));
    }
    #[test]
    fn explicit_blocked_hardware_and_original_cie_are_not_waived() {
        let f = fixture(FixtureId::WetPlainPressure).unwrap();
        let trace_hash = sha256(f.trace.as_bytes()).unwrap();
        let (log, log_hash) = synthetic_logs();
        let r = run(f, Host::ShippingEgui, evidence(f.trace.as_bytes(), &trace_hash), evidence(log, &log_hash), &[]);
        let r = Run {
            class: EvidenceClass::NativeWindowGpu,
            state: RunState::Blocked(BlockReason::PhysicalTabletUnavailable),
            ..r
        };
        let e = run_problems(f, scope(), Host::ShippingEgui, r);
        assert!(e.contains(&Problem::NativeUnverified(Host::ShippingEgui)));
        assert!(e.contains(&Problem::NonCompleted(
            Host::ShippingEgui,
            RunState::Blocked(BlockReason::PhysicalTabletUnavailable)
        )));
        let e = compare(FixtureId::WetBoundAgedPressure, scope(), &[], r, r);
        assert!(e.contains(&Problem::FixtureBlocked(BlockReason::ExternalReferencesUnavailable)));
    }
    #[test]
    fn undo_redo_relations_reject_changed_reopened_material_even_if_claimed_hashes_match() {
        let f = fixture(FixtureId::WetPlainPressure).unwrap();
        let t = sha256(f.trace.as_bytes()).unwrap();
        let (log, l) = synthetic_logs();
        let bytes = b"seed";
        let changed = b"changed";
        let a = sha256(bytes).unwrap();
        let b = sha256(changed).unwrap();
        let payload = evidence(bytes, &a);
        let altered = evidence(changed, &b);
        let artifacts = [
            Artifact { id: "seed-raw", shape: RAW, payload },
            Artifact { id: "disabled-raw", shape: RAW, payload },
            Artifact { id: "undo-raw", shape: RAW, payload },
            Artifact { id: "low-raw", shape: RAW, payload: altered },
            Artifact { id: "high-raw", shape: RAW, payload: altered },
            Artifact { id: "reopen-raw", shape: RAW, payload },
            Artifact { id: "redo-raw", shape: RAW, payload: altered },
        ];
        let r = run(f, Host::ShippingEgui, evidence(f.trace.as_bytes(), &t), evidence(log, &l), &artifacts);
        let e = relations(f, r);
        assert!(e.contains(&Problem::RelationMismatch(Host::ShippingEgui, "wet no-op/undo/reopen/redo bytes")));
        assert!(e.contains(&Problem::RelationMismatch(Host::ShippingEgui, "actual pressure changes raw material")));
    }
    #[test]
    #[ignore = "requires MENRVA_FIXTURE_SOURCE_REPO with exact shipping tree; no silent skip"]
    fn exact_shipping_git_bytes_and_paired_checker_positive_control() {
        let repo = std::env::var_os("MENRVA_FIXTURE_SOURCE_REPO").expect("exact shipping object repository");
        for f in FIXTURES {
            let files: Vec<_> = f
                .sources
                .iter()
                .map(|s| {
                    let output = std::process::Command::new("git")
                        .arg("-C")
                        .arg(&repo)
                        .args(["show", &format!("{SHIPPING_TREE}:{}", s.path)])
                        .output()
                        .unwrap();
                    assert!(output.status.success(), "{}", s.path);
                    output.stdout
                })
                .collect();
            let blobs: Vec<_> = f.sources.iter().zip(&files).map(|(s, bytes)| Blob { path: s.path, bytes }).collect();
            assert!(source_problems(f, &blobs).is_empty(), "{:?}", f.id);
            let mut altered = files[0].clone();
            altered[0] ^= 1;
            let mut mutated = blobs.clone();
            mutated[0].bytes = &altered;
            assert!(source_problems(f, &mutated).contains(&Problem::SourceHash(f.sources[0].path)));
            if f.id == FixtureId::Munsell {
                // Positive *checker* control: source blobs genuinely verified;
                // run declarations below explicitly synthetic, not native.
                let bytes = reference_bytes(Reference::MunsellRecord);
                let h = sha256(&bytes).unwrap();
                let art = [Artifact { id: "atlas", shape: f.outputs[0].shape, payload: evidence(&bytes, &h) }];
                let t = sha256(f.trace.as_bytes()).unwrap();
                let (log, l) = synthetic_logs();
                let s = run(f, Host::ShippingEgui, evidence(f.trace.as_bytes(), &t), evidence(log, &l), &art);
                let c = run(f, Host::CandidateGpui, evidence(f.trace.as_bytes(), &t), evidence(log, &l), &art);
                let errors = compare(f.id, scope(), &blobs, s, c);
                assert_eq!(
                    errors,
                    [Problem::NativeUnverified(Host::ShippingEgui), Problem::NativeUnverified(Host::CandidateGpui)]
                );
                let s = Run { class: EvidenceClass::NativeWindowGpu, ..s };
                let c = Run { class: EvidenceClass::NativeWindowGpu, ..c };
                assert!(compare(f.id, scope(), &blobs, s, c).is_empty());
                let divergent = reference_bytes(Reference::HistoryRed);
                let dh = sha256(&divergent).unwrap();
                let art2 = [Artifact { payload: evidence(&divergent, &dh), ..art[0] }];
                let c = Run { artifacts: &art2, ..c };
                let mut new_scope = scope();
                new_scope.renderer.scale_milli = 1500;
                let errors = compare(f.id, new_scope, &blobs, s, c);
                assert!(errors.contains(&Problem::PairMismatch("atlas")));
                assert!(errors.contains(&Problem::WrongRunScope(Host::CandidateGpui)));
            }
        }
    }
}
