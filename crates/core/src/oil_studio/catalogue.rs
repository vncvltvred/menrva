//! The one hundred authored recipes, in stable catalogue order. Never sort or renumber.
use super::*;
use procraft_engine::textures::{grain, shape};
pub static PRESETS: [OilPreset; PRESET_COUNT] = [
    // 001 | Oil / Ground
    preset!(
        1,
        0,
        "Panel Seal",
        "Broad continuous ground with overlapping fixed flat footprints.",
        Some(shape::FLAT),
        Some(Texture { index: grain::PAPER, moving: false, depth: 14, scale: 20 }),
        [18, 74, 0, 0, 0, 1, 0],
        [75, 94, 4, 52, 90, 28, 12],
        Even,
        4,
        None,
        [36, 75, 8, 80, 48, 72, 45, 12]
    ),
    // 002 | Oil / Ground
    preset!(
        2,
        0,
        "Umber Map",
        "Lean broken block-in with same stationary ground tooth between strokes.",
        Some(shape::CHUNK),
        Some(Texture { index: grain::COARSE, moving: false, depth: 58, scale: 28 }),
        [30, 87, 75, 0, 6, 1, 4],
        [52, 76, 2, 46, 80, 65, 44],
        Early,
        3,
        None,
        [26, 52, 10, 64, 72, 32, 30, 35]
    ),
    // 003 | Oil / Ground
    preset!(
        3,
        0,
        "Rubbed Ground",
        "Soft axially squashed veil, useful for wiping-looking broad mass.",
        None,
        Some(Texture { index: grain::LINEN, moving: false, depth: 36, scale: 44 }),
        [14, 42, 0, 0, 0, 1, 0],
        [40, 63, 3, 61, 28, 12, 78],
        Soft,
        1,
        None,
        [12, 42, 14, 57, 35, 81, 65, 72]
    ),
    // 004 | Oil / Ground
    preset!(
        4,
        0,
        "Grisaille Scaffold",
        "Fine edges work into square tonal patches with pressure-stable tip width.",
        Some(shape::SQUARE),
        None,
        [24, 82, 42, 0, 0, 1, 0],
        [93, 88, 2, 33, 90, 14, 54],
        Late,
        4,
        None,
        [58, 63, 8, 75, 65, 46, 39, 20]
    ),
    // 005 | Oil / Ground
    preset!(
        5,
        0,
        "Imprimatura Sweep",
        "Soft wash-shaped stamp and capped broad opaque-distance stroke.",
        Some(shape::BLOT),
        Some(Texture { index: grain::WASH, moving: false, depth: 25, scale: 62 }),
        [20, 76, 10, 0, 7, 1, 1],
        [55, 45, 5, 72, 64, 18, 28],
        Even,
        1,
        None,
        [10, 35, 10, 54, 30, 86, 73, 85]
    ),
    // 006 | Oil / Ground
    preset!(
        6,
        0,
        "Cross-Grain Foundation",
        "Follows the mark while grain is fixed so crossing strokes retain texture.",
        Some(shape::BRISTLES),
        Some(Texture { index: grain::WEAVE, moving: false, depth: 65, scale: 25 }),
        [29, 58, 100, 25, 0, 1, 0],
        [89, 85, 1, 49, 84, 50, 23],
        Firm,
        4,
        None,
        [48, 72, 18, 73, 65, 24, 29, 16]
    ),
    // 007 | Oil / Ground
    preset!(
        7,
        0,
        "Ground Drag",
        "Asymmetric dry tips stretch the foundation into directional scratches.",
        Some(shape::DRY),
        Some(Texture { index: grain::DRY_PATCHES, moving: true, depth: 76, scale: 31 }),
        [36, 38, 100, 0, 8, 1, 2],
        [67, 90, 2, 57, 84, 37, 18],
        Early,
        2,
        None,
        [32, 50, 6, 70, 82, 15, 19, 30]
    ),
    // 008 | Oil / Ground
    preset!(
        8,
        0,
        "Value Mass Trowel",
        "Wide geometric stamp, reduced pressure response and dense build-up.",
        Some(shape::BLOCK),
        None,
        [19, 66, 100, 0, 0, 1, 0],
        [98, 98, 4, 65, 95, 5, 8],
        Even,
        5,
        None,
        [78, 90, 14, 85, 76, 16, 22, 8]
    ),
    // 009 | Oil / Ground
    preset!(
        9,
        0,
        "Powdered Sketch",
        "Open granular dots and pressure-dependent opacity on a narrow size band.",
        Some(shape::GRAINY_DISC),
        Some(Texture { index: grain::FINE_NOISE, moving: false, depth: 52, scale: 18 }),
        [46, 95, 0, 0, 24, 2, 10],
        [48, 72, 0, 31, 75, 78, 88],
        Late,
        0,
        None,
        [14, 38, 5, 42, 75, 11, 22, 55]
    ),
    // 010 | Oil / Ground
    preset!(
        10,
        0,
        "Notan Wedge",
        "Counter-turned hard wedge blocks, one clean mark per crossing.",
        Some(shape::TRIANGLE),
        Some(Texture { index: grain::PAPER, moving: false, depth: 10, scale: 16 }),
        [35, 80, -100, 12, 0, 1, 0],
        [92, 95, 2, 40, 90, 54, 12],
        Tip,
        2,
        None,
        [59, 64, 10, 76, 72, 25, 28, 13]
    ),
    // 011 | Oil / Glaze
    preset!(
        11,
        1,
        "Amber Film",
        "Soft uniform glaze cap with no tooth interruption; user selects color.",
        None,
        None,
        [11, 100, 0, 0, 0, 1, 0],
        [36, 24, 3, 59, 18, 20, 65],
        Soft,
        0,
        None,
        [4, 28, 6, 51, 18, 96, 86, 95]
    ),
    // 012 | Oil / Glaze
    preset!(
        12,
        1,
        "Velatura Ribbon",
        "Flattened elliptical film with stroke direction and smooth opacity layering.",
        Some(shape::SLIM_OVAL),
        None,
        [21, 56, 100, 0, 0, 1, 0],
        [56, 38, 3, 66, 60, 28, 53],
        Early,
        1,
        None,
        [11, 31, 9, 55, 27, 86, 75, 82]
    ),
    // 013 | Oil / Glaze
    preset!(
        13,
        1,
        "Resinous Veil",
        "Transparent soft roll fades with light pressure over a fixed fine grain.",
        Some(shape::ULTRA_SOFT_ROUND),
        Some(Texture { index: grain::SHEET, moving: false, depth: 13, scale: 42 }),
        [17, 94, 0, 0, 0, 1, 0],
        [47, 29, 1, 78, 20, 22, 92],
        Late,
        3,
        None,
        [6, 38, 18, 55, 22, 89, 80, 90]
    ),
    // 014 | Oil / Glaze
    preset!(
        14,
        1,
        "Cameo Edge Film",
        "Hard elliptical edge lays capped thin color without wet pickup.",
        None,
        None,
        [23, 37, 100, 25, 0, 1, 0],
        [58, 31, 0, 44, 82, 70, 38],
        Tip,
        1,
        None,
        [7, 30, 4, 62, 31, 77, 65, 88]
    ),
    // 015 | Oil / Glaze
    preset!(
        15,
        1,
        "Layered Reflection",
        "Capped narrow swaths sample original before-stroke color through native wet glaze.",
        Some(shape::STOCK_FLAT_STROKE),
        None,
        [26, 63, 70, 0, 0, 1, 0],
        [42, 42, 2, 50, 80, 31, 41],
        Even,
        1,
        Some([24, 72, 23, 72, -38, 3, 0]),
        [8, 46, 23, 58, 25, 82, 76, 84]
    ),
    // 016 | Oil / Glaze
    preset!(
        16,
        1,
        "Tinted Haze",
        "Diffuse wet glaze with long overlapping softness; samples captured before stroke.",
        Some(shape::CLOUD),
        Some(Texture { index: grain::WASH, moving: true, depth: 20, scale: 51 }),
        [28, 98, 0, 0, 15, 1, 4],
        [30, 48, 4, 73, 60, 22, 76],
        Soft,
        0,
        Some([46, 56, 41, 28, -48, 22, 0]),
        [9, 34, 40, 48, 15, 95, 89, 92]
    ),
    // 017 | Oil / Glaze
    preset!(
        17,
        1,
        "Facet Varnish",
        "Precise hard-ended thin slivers to organize specular facets; no physical varnish.",
        Some(shape::DIAMOND),
        None,
        [39, 55, -100, 15, 0, 1, 0],
        [76, 37, 0, 34, 94, 65, 10],
        Firm,
        2,
        None,
        [12, 37, 4, 64, 32, 78, 63, 76]
    ),
    // 018 | Oil / Glaze
    preset!(
        18,
        1,
        "Feather Film",
        "Feather-like trails and pressure-scaled soft thin transfers.",
        Some(shape::FEATHER),
        Some(Texture { index: grain::FIBRE, moving: false, depth: 19, scale: 26 }),
        [40, 44, 100, 0, 11, 1, 3],
        [43, 39, 0, 52, 70, 82, 77],
        Late,
        0,
        None,
        [5, 28, 8, 46, 23, 88, 74, 89]
    ),
    // 019 | Oil / Glaze
    preset!(
        19,
        1,
        "Transparent Stipple",
        "Fixed exposed background between discrete patterned dots, low coverage.",
        Some(shape::STOCK_DOTS),
        None,
        [56, 88, 0, 0, 37, 2, 13],
        [69, 29, 1, 42, 70, 21, 26],
        Firm,
        0,
        None,
        [9, 24, 3, 52, 42, 60, 58, 76]
    ),
    // 020 | Oil / Glaze
    preset!(
        20,
        1,
        "Petal Glaze",
        "Rounded irregular imprint, cumulative translucent values rather than cap.",
        Some(shape::STOCK_DAB),
        Some(Texture { index: grain::MOTTLED, moving: false, depth: 32, scale: 37 }),
        [25, 72, 70, 0, 18, 1, 2],
        [61, 34, 0, 48, 74, 55, 64],
        Early,
        3,
        None,
        [14, 43, 13, 56, 34, 72, 68, 75]
    ),
    // 021 | Oil / Bristle
    preset!(
        21,
        2,
        "Split Hog",
        "Follows curved paths with pronounced bristle tip separation and grain motion.",
        Some(shape::BRISTLES),
        Some(Texture { index: grain::FIBRE, moving: true, depth: 54, scale: 35 }),
        [26, 68, 100, 0, 0, 1, 0],
        [92, 100, 1, 54, 88, 64, 16],
        Firm,
        4,
        None,
        [69, 85, 20, 84, 78, 22, 24, 12]
    ),
    // 022 | Oil / Bristle
    preset!(
        22,
        2,
        "Splayed Hog",
        "Long broad streaks rotate across stroke, preserving coarse bristle direction.",
        Some(shape::HAIR),
        Some(Texture { index: grain::LINEN, moving: false, depth: 44, scale: 33 }),
        [31, 42, 100, 25, 4, 1, 2],
        [88, 96, 2, 60, 88, 35, 19],
        Even,
        2,
        None,
        [66, 80, 15, 78, 82, 17, 23, 17]
    ),
    // 023 | Oil / Bristle
    preset!(
        23,
        2,
        "Chiaroscuro Chisel",
        "Hard straight edges and pressure-shaped narrow chisel for decisive light-dark boundaries.",
        Some(shape::FLAT),
        None,
        [20, 28, 100, 25, 0, 1, 0],
        [100, 98, 1, 46, 98, 72, 15],
        Tip,
        5,
        None,
        [74, 83, 12, 86, 78, 19, 20, 7]
    ),
    // 024 | Oil / Bristle
    preset!(
        24,
        2,
        "Spring Bristle Filbert",
        "Rounded coarse elongated tip flexes width under slow pressure change.",
        Some(shape::STOCK_FLAT_STROKE),
        Some(Texture { index: grain::ROUGH_CANVAS, moving: false, depth: 34, scale: 26 }),
        [23, 73, 90, 0, 4, 1, 0],
        [79, 96, 2, 44, 78, 92, 12],
        Early,
        4,
        None,
        [63, 81, 26, 76, 69, 39, 36, 19]
    ),
    // 025 | Oil / Bristle
    preset!(
        25,
        2,
        "Dry Hog Cut",
        "Narrow dragged tooth leaves dry gaps in an otherwise opaque stroke.",
        Some(shape::DRY),
        Some(Texture { index: grain::SCRATCHES, moving: false, depth: 83, scale: 39 }),
        [35, 49, 100, 0, 3, 1, 3],
        [94, 100, 1, 53, 80, 43, 9],
        Early,
        5,
        None,
        [43, 63, 6, 70, 91, 9, 14, 27]
    ),
    // 026 | Oil / Bristle
    preset!(
        26,
        2,
        "Spiral Filament",
        "Counter-following ridged brush breaks regular directional marks into arcs.",
        Some(shape::STREAK),
        Some(Texture { index: grain::STRIPES, moving: true, depth: 49, scale: 29 }),
        [38, 55, -74, 10, 9, 1, 3],
        [75, 89, 1, 48, 80, 68, 36],
        Soft,
        3,
        None,
        [54, 65, 13, 71, 70, 43, 51, 24]
    ),
    // 027 | Oil / Bristle
    preset!(
        27,
        2,
        "Blunt Bright",
        "Short flat stock tip and compact high-opacity squared shape, for planar modeling.",
        Some(shape::BLOCK),
        Some(Texture { index: grain::FINE_NOISE, moving: false, depth: 18, scale: 11 }),
        [29, 94, 65, 0, 0, 1, 0],
        [96, 100, 0, 36, 90, 20, 28],
        Firm,
        4,
        None,
        [74, 77, 10, 84, 79, 20, 26, 8]
    ),
    // 028 | Oil / Bristle
    preset!(
        28,
        2,
        "Forked Light",
        "Separated twig-like lobes retain sparse openings between multiple dabs.",
        Some(shape::TWIG),
        None,
        [43, 77, 100, 0, 12, 2, 4],
        [92, 96, 0, 36, 80, 86, 18],
        Tip,
        2,
        None,
        [39, 54, 12, 65, 80, 28, 31, 25]
    ),
    // 029 | Oil / Bristle
    preset!(
        29,
        2,
        "Soft Bristle Merge",
        "Loaded bristle stamps wet-source current stroke, preserving directional grain.",
        Some(shape::BRISTLES),
        Some(Texture { index: grain::FIBRE, moving: true, depth: 30, scale: 30 }),
        [22, 83, 100, 0, 0, 1, 0],
        [77, 91, 1, 56, 80, 52, 35],
        Even,
        5,
        Some([22, 86, 44, 61, 22, 6, 1]),
        [73, 91, 41, 76, 61, 34, 51, 14]
    ),
    // 030 | Oil / Bristle
    preset!(
        30,
        2,
        "Broken Fan Light",
        "Spread wisps cross plane, with multi-dab stagger for broken opaque light.",
        Some(shape::WISP),
        Some(Texture { index: grain::WEAVE, moving: false, depth: 39, scale: 23 }),
        [45, 58, 76, 25, 16, 3, 6],
        [84, 91, 0, 52, 68, 31, 28],
        Early,
        2,
        None,
        [48, 68, 13, 69, 71, 24, 28, 24]
    ),
    // 031 | Oil / Model
    preset!(
        31,
        3,
        "Velvet Filbert",
        "Solid soft oval turns along a mark to preserve one modeled edge.",
        Some(shape::SOFT_ROUND),
        None,
        [16, 64, 90, 0, 0, 1, 0],
        [64, 94, 1, 52, 65, 58, 48],
        Soft,
        3,
        None,
        [37, 64, 14, 75, 42, 77, 58, 33]
    ),
    // 032 | Oil / Model
    preset!(
        32,
        3,
        "Licked Transition",
        "Very soft round small close stamps with capped opacity ramp.",
        Some(shape::ULTRA_SOFT_ROUND),
        None,
        [10, 100, 0, 0, 0, 1, 0],
        [48, 72, 0, 51, 10, 15, 86],
        Late,
        1,
        None,
        [20, 56, 21, 73, 25, 89, 74, 58]
    ),
    // 033 | Oil / Model
    preset!(
        33,
        3,
        "Sable Contour",
        "Narrow hard-edged round tip with substantial width pressure response and taper.",
        None,
        None,
        [18, 52, 100, 0, 0, 1, 0],
        [90, 97, 0, 27, 78, 98, 25],
        Tip,
        4,
        None,
        [34, 58, 8, 74, 56, 60, 45, 26]
    ),
    // 034 | Oil / Model
    preset!(
        34,
        3,
        "Cheek Plane",
        "Flattened irregular loaded brush holds width while pressure shapes opacity.",
        Some(shape::STOCK_DAB),
        Some(Texture { index: grain::PAPER, moving: false, depth: 20, scale: 20 }),
        [24, 48, 65, 25, 0, 1, 0],
        [77, 88, 2, 49, 70, 18, 73],
        Firm,
        4,
        None,
        [51, 70, 19, 77, 50, 60, 47, 22]
    ),
    // 035 | Oil / Model
    preset!(
        35,
        3,
        "Lost Edge Mop",
        "Diffuse asymmetric soft brush picks before stroke, thin film at gentle pressure.",
        Some(shape::SOFT_ROUND),
        Some(Texture { index: grain::WASH, moving: true, depth: 12, scale: 48 }),
        [17, 89, 80, 0, 1, 1, 0],
        [50, 74, 3, 68, 20, 20, 92],
        Soft,
        0,
        Some([32, 48, 53, 39, -24, 19, 0]),
        [19, 44, 54, 63, 24, 90, 85, 65]
    ),
    // 036 | Oil / Model
    preset!(
        36,
        3,
        "Hard-Light Modeler",
        "Lean angular stamp retains flat edge at corner, strong pressure width.",
        Some(shape::DIAMOND),
        None,
        [26, 54, 83, 0, 0, 1, 0],
        [91, 99, 1, 36, 94, 85, 12],
        Firm,
        5,
        None,
        [67, 74, 12, 86, 72, 24, 27, 9]
    ),
    // 037 | Oil / Model
    preset!(
        37,
        3,
        "Silk Shoulder",
        "Rotates with lean direction to shape transitions and textured elliptical lay.",
        Some(shape::SLIM_OVAL),
        Some(Texture { index: grain::SHEET, moving: false, depth: 20, scale: 22 }),
        [20, 70, 0, 0, 0, 1, 0],
        [62, 86, 1, 62, 64, 37, 57],
        Lean,
        3,
        None,
        [36, 61, 16, 69, 39, 74, 64, 35]
    ),
    // 038 | Oil / Model
    preset!(
        38,
        3,
        "Thin Shadow Bridge",
        "Gentle cumulative oil-looking shade between edges; smooth native wet pick from current.",
        Some(shape::STOCK_BLOT),
        None,
        [15, 84, 28, 0, 0, 1, 0],
        [43, 68, 1, 48, 60, 60, 70],
        Soft,
        4,
        Some([17, 61, 63, 83, -19, 13, 0]),
        [18, 50, 48, 68, 28, 80, 76, 61]
    ),
    // 039 | Oil / Model
    preset!(
        39,
        3,
        "Linen Turn",
        "Coarse stationary weave on soft rounded filbert for tactile plane transitions.",
        Some(shape::SOFT_ROUND),
        Some(Texture { index: grain::LINEN, moving: false, depth: 58, scale: 34 }),
        [29, 63, 75, 0, 4, 1, 0],
        [74, 94, 1, 57, 60, 66, 48],
        Early,
        3,
        None,
        [44, 68, 16, 75, 54, 53, 44, 33]
    ),
    // 040 | Oil / Model
    preset!(
        40,
        3,
        "Satin Corner",
        "Imprint fixed flat angle, reverse opacity response for feathering on firm pressing.",
        Some(shape::FLAT),
        None,
        [25, 45, 0, 12, 0, 1, 0],
        [83, 90, 1, 39, 88, 44, -65],
        Inverse,
        2,
        None,
        [50, 65, 6, 83, 57, 61, 41, 29]
    ),
    // 041 | Oil / Scumble
    preset!(
        41,
        4,
        "Dry Sky Veil",
        "Low-opacity dry coarse coverage across a soft cloud form and stationary tooth.",
        Some(shape::CLOUD),
        Some(Texture { index: grain::ROUGH_CANVAS, moving: false, depth: 72, scale: 45 }),
        [36, 83, 0, 0, 17, 1, 4],
        [57, 49, 2, 75, 70, 23, 46],
        Soft,
        3,
        None,
        [19, 41, 7, 45, 84, 22, 30, 46]
    ),
    // 042 | Oil / Scumble
    preset!(
        42,
        4,
        "Soot Scumble",
        "Broken pressure bleed against rough fixed texture, small stippled disc.",
        Some(shape::GRAINY_DISC),
        Some(Texture { index: grain::CHARCOAL, moving: false, depth: 86, scale: 22 }),
        [44, 98, 0, 0, 38, 2, 9],
        [73, 64, 0, 53, 75, 60, 76],
        Late,
        0,
        None,
        [20, 40, 4, 58, 90, 13, 22, 49]
    ),
    // 043 | Oil / Scumble
    preset!(
        43,
        4,
        "Mist Wisp",
        "Thin elongated pressure-tapered fan, soft overlap at longer spacing.",
        Some(shape::WISP),
        None,
        [37, 27, 100, 0, 13, 1, 2],
        [42, 50, 1, 63, 60, 80, 75],
        Soft,
        1,
        None,
        [8, 29, 5, 47, 35, 83, 69, 78]
    ),
    // 044 | Oil / Scumble
    preset!(
        44,
        4,
        "Crossed Chalk Film",
        "Two diagonal hatch impressions and offset gaps lay a thin broken field.",
        Some(shape::HATCH),
        Some(Texture { index: grain::HATCHING, moving: false, depth: 51, scale: 31 }),
        [54, 85, -100, 12, 22, 2, 7],
        [71, 59, 0, 49, 80, 51, 44],
        Even,
        0,
        None,
        [18, 42, 5, 55, 85, 19, 26, 53]
    ),
    // 045 | Oil / Scumble
    preset!(
        45,
        4,
        "Dusty Horizon",
        "Long narrow rotating dry edge with near-fixed height and softness on press.",
        Some(shape::STREAK),
        Some(Texture { index: grain::SAND, moving: false, depth: 65, scale: 52 }),
        [32, 25, 100, 0, 0, 1, 0],
        [65, 69, 3, 77, 70, 8, 69],
        Early,
        2,
        None,
        [23, 50, 7, 58, 78, 28, 41, 44]
    ),
    // 046 | Oil / Scumble
    preset!(
        46,
        4,
        "Furled Cloud",
        "Multiple differently angled broken soft puffs, fixed coarse underlayer.",
        Some(shape::STOCK_MESS),
        Some(Texture { index: grain::MOTTLED, moving: false, depth: 59, scale: 35 }),
        [52, 96, 0, 0, 52, 3, 11],
        [50, 68, 0, 65, 70, 49, 43],
        Firm,
        1,
        None,
        [27, 50, 11, 62, 79, 31, 42, 39]
    ),
    // 047 | Oil / Scumble
    preset!(
        47,
        4,
        "Lean Linen Feather",
        "Soft elongated feather oriented by actual tilt, paper marks held in place.",
        Some(shape::FEATHER),
        Some(Texture { index: grain::LINEN, moving: false, depth: 61, scale: 26 }),
        [29, 54, 0, 0, 8, 1, 0],
        [51, 66, 1, 54, 50, 35, 66],
        Lean,
        0,
        None,
        [15, 39, 8, 50, 70, 43, 53, 55]
    ),
    // 048 | Oil / Scumble
    preset!(
        48,
        4,
        "Grit Frost",
        "Wide stock square broken by sparse pores and slow cumulative overlap.",
        Some(shape::STOCK_GRAINY_SQUARE),
        Some(Texture { index: grain::SPECKLED, moving: true, depth: 91, scale: 24 }),
        [40, 78, 70, 0, 21, 1, 5],
        [73, 72, 0, 49, 80, 42, 61],
        Late,
        3,
        None,
        [29, 48, 5, 61, 94, 12, 17, 28]
    ),
    // 049 | Oil / Scumble
    preset!(
        49,
        4,
        "Wind-Torn Wash",
        "Low wet dilution from-before under sparse dried-looking broad streaks.",
        Some(shape::DRY),
        Some(Texture { index: grain::WASH, moving: true, depth: 44, scale: 42 }),
        [37, 56, 100, 0, 17, 1, 3],
        [39, 53, 2, 69, 60, 37, 52],
        Early,
        3,
        Some([15, 34, 27, 28, -35, 7, 0]),
        [16, 36, 29, 49, 49, 73, 70, 68]
    ),
    // 050 | Oil / Scumble
    preset!(
        50,
        4,
        "Flecked Air",
        "Tiny random dabs of multi-tip with extremely low sustained transfer, color untouched.",
        Some(shape::FLICKS),
        None,
        [61, 84, 38, 0, 81, 4, 16],
        [65, 46, 0, 53, 90, 66, 42],
        Scatter,
        0,
        None,
        [14, 31, 3, 41, 81, 28, 31, 61]
    ),
    // 051 | Oil / Broken
    preset!(
        51,
        5,
        "Sunlit Dash",
        "Broad discrete flat touches with a modest pressure response and deliberate gaps.",
        Some(shape::FLAT),
        None,
        [57, 70, 100, 0, 5, 1, 1],
        [98, 100, 1, 43, 92, 49, 7],
        Firm,
        2,
        None,
        [68, 77, 9, 82, 75, 17, 23, 10]
    ),
    // 052 | Oil / Broken
    preset!(
        52,
        5,
        "Division Dot",
        "Separated round hard dabs, fixed small size response for optical mixture.",
        None,
        None,
        [68, 100, 0, 0, 0, 1, 0],
        [100, 100, 0, 25, 98, 5, 1],
        Even,
        2,
        None,
        [54, 62, 4, 77, 66, 23, 23, 13]
    ),
    // 053 | Oil / Broken
    preset!(
        53,
        5,
        "Tachist Chips",
        "Offset square dot pattern with angled scatter and multi-stamp count.",
        Some(shape::STOCK_SQUARE_DOTS),
        None,
        [59, 89, 65, 0, 44, 2, 9],
        [97, 97, 0, 44, 90, 31, 11],
        Firm,
        2,
        None,
        [58, 68, 9, 77, 75, 16, 21, 12]
    ),
    // 054 | Oil / Broken
    preset!(
        54,
        5,
        "Water Shiver",
        "Long thin marks remain turned orthogonally as the path changes.",
        Some(shape::STOCK_LINE),
        Some(Texture { index: grain::WASH, moving: false, depth: 20, scale: 25 }),
        [64, 42, 100, 25, 7, 1, 2],
        [80, 94, 0, 51, 76, 32, 34],
        Early,
        0,
        None,
        [32, 54, 8, 66, 50, 55, 47, 31]
    ),
    // 055 | Oil / Broken
    preset!(
        55,
        5,
        "Faceted Meadow",
        "Rotating diamond-shaped marks with variable spacing impressions but clean opaque fill.",
        Some(shape::DIAMOND),
        Some(Texture { index: grain::PAPER, moving: false, depth: 14, scale: 24 }),
        [51, 76, 56, 0, 18, 1, 2],
        [97, 99, 1, 46, 86, 62, 16],
        Tip,
        2,
        None,
        [69, 74, 12, 80, 80, 22, 29, 12]
    ),
    // 056 | Oil / Broken
    preset!(
        56,
        5,
        "Grassy Bristle",
        "Long multi-lobe grass tip follows path side-on to create parallel short streaks.",
        Some(shape::GRASS),
        None,
        [58, 52, 100, 25, 28, 2, 3],
        [86, 97, 0, 42, 88, 77, 9],
        Early,
        2,
        None,
        [53, 65, 10, 72, 78, 19, 25, 18]
    ),
    // 057 | Oil / Broken
    preset!(
        57,
        5,
        "Orchard Dabs",
        "Irregular compact dab contours with independent count and jitter.",
        Some(shape::STOCK_DAB),
        None,
        [62, 100, 0, 0, 48, 3, 14],
        [82, 95, 1, 51, 80, 51, 35],
        Scatter,
        1,
        None,
        [48, 65, 16, 72, 64, 39, 36, 24]
    ),
    // 058 | Oil / Broken
    preset!(
        58,
        5,
        "Broken Wave",
        "Directional wave-shaped streak uses counter-follow and curved uneven footprint.",
        Some(shape::WISP),
        Some(Texture { index: grain::FIBRE, moving: true, depth: 47, scale: 31 }),
        [52, 45, -90, 0, 14, 1, 4],
        [90, 91, 1, 50, 85, 73, 16],
        Tip,
        3,
        None,
        [59, 68, 18, 73, 73, 26, 32, 16]
    ),
    // 059 | Oil / Broken
    preset!(
        59,
        5,
        "Pavement Patch",
        "Chunky square patch and fixed coarse grain with low pressure opacity sensitivity.",
        Some(shape::CHUNK),
        Some(Texture { index: grain::ROUGH_CANVAS, moving: false, depth: 48, scale: 42 }),
        [44, 91, 40, 0, 8, 1, 1],
        [93, 100, 2, 61, 85, 18, 3],
        Even,
        5,
        None,
        [73, 82, 11, 83, 82, 18, 23, 9]
    ),
    // 060 | Oil / Broken
    preset!(
        60,
        5,
        "Light Filament",
        "Narrow spindle creates elongated daubs that retain separation in short turns.",
        Some(shape::SPINDLE),
        None,
        [66, 53, 100, 0, 16, 1, 3],
        [85, 99, 0, 41, 89, 89, 9],
        Late,
        2,
        None,
        [52, 62, 6, 79, 70, 24, 24, 14]
    ),
    // 061 | Oil / Wet
    preset!(
        61,
        6,
        "Loaded Alla Prima",
        "Native current-stroke mixing with generous load and modest pickup under an irregular tip.",
        Some(shape::STOCK_DAB),
        None,
        [22, 88, 66, 0, 0, 1, 0],
        [92, 100, 1, 62, 75, 50, 24],
        Firm,
        5,
        Some([26, 91, 32, 76, 28, 4, 1]),
        [84, 94, 35, 82, 57, 39, 51, 10]
    ),
    // 062 | Oil / Wet
    preset!(
        62,
        6,
        "Wet Sable Seam",
        "Narrow compliant round gently pulls neighboring color through a smooth path.",
        None,
        None,
        [14, 55, 100, 0, 0, 1, 0],
        [53, 76, 0, 44, 47, 68, 69],
        Soft,
        4,
        Some([43, 32, 78, 45, -10, 14, 0]),
        [28, 44, 76, 63, 24, 83, 85, 49]
    ),
    // 063 | Oil / Wet
    preset!(
        63,
        6,
        "Brushed Fusion",
        "Bristle separation remains while loaded current-stroke blending samples dense color.",
        Some(shape::BRISTLES),
        Some(Texture { index: grain::FIBRE, moving: true, depth: 30, scale: 28 }),
        [24, 78, 100, 0, 4, 1, 0],
        [81, 95, 1, 56, 80, 45, 29],
        Even,
        5,
        Some([39, 78, 58, 64, 14, 9, 1]),
        [66, 83, 61, 74, 44, 57, 64, 20]
    ),
    // 064 | Oil / Wet
    preset!(
        64,
        6,
        "Dragged Transition",
        "Asymmetric elongated tip with high pull and low charge for color-leading tails.",
        Some(shape::STREAK),
        None,
        [29, 32, 100, 0, 0, 1, 0],
        [63, 78, 0, 56, 71, 45, 42],
        Early,
        5,
        Some([71, 16, 90, 75, -37, 10, 0]),
        [17, 27, 87, 55, 25, 72, 90, 53]
    ),
    // 065 | Oil / Wet
    preset!(
        65,
        6,
        "Wet Fan Softener",
        "Multiple fan wisps and high blur soften broken contours without a solid circular tip.",
        Some(shape::WISP),
        None,
        [32, 71, 100, 25, 10, 2, 4],
        [42, 68, 1, 58, 56, 22, 78],
        Soft,
        4,
        Some([58, 22, 71, 34, -25, 42, 0]),
        [15, 30, 72, 52, 21, 91, 87, 63]
    ),
    // 066 | Oil / Wet
    preset!(
        66,
        6,
        "Layer-Locked Tint",
        "True before-stroke wet sample: repeated stamps do not use fresh same-stroke color.",
        Some(shape::SOFT_ROUND),
        None,
        [19, 92, 0, 0, 0, 1, 0],
        [69, 75, 2, 55, 40, 31, 55],
        Late,
        3,
        Some([44, 59, 51, 62, -18, 8, 0]),
        [31, 55, 53, 68, 32, 74, 77, 48]
    ),
    // 067 | Oil / Wet
    preset!(
        67,
        6,
        "Wet Overlap Block",
        "Strong chisel with wet from-current load and body, clean pressure-stable widths.",
        Some(shape::FLAT),
        None,
        [20, 81, 100, 0, 0, 1, 0],
        [98, 98, 3, 65, 94, 9, 18],
        Even,
        5,
        Some([18, 93, 42, 87, 40, 0, 1]),
        [88, 95, 40, 85, 72, 27, 43, 7]
    ),
    // 068 | Oil / Wet
    preset!(
        68,
        6,
        "Rims in the Wet",
        "Hard tapered oval retains pronounced edge as diluted mix transfers from-before.",
        Some(shape::SLIM_OVAL),
        Some(Texture { index: grain::PAPER, moving: false, depth: 25, scale: 20 }),
        [27, 45, 100, 25, 0, 1, 0],
        [78, 86, 1, 50, 87, 83, 12],
        Tip,
        1,
        Some([31, 74, 38, 69, 10, 3, 1]),
        [53, 73, 47, 76, 51, 48, 57, 26]
    ),
    // 069 | Oil / Wet
    preset!(
        69,
        6,
        "Flocculated Mix",
        "Granular moving grain, variable regular dabs and native graded wet mixing.",
        Some(shape::GRAINY_DISC),
        Some(Texture { index: grain::MOTTLED, moving: true, depth: 64, scale: 35 }),
        [38, 94, 0, 0, 32, 2, 9],
        [67, 87, 0, 49, 79, 57, 68],
        Scatter,
        5,
        Some([54, 48, 61, 42, 31, 16, 0]),
        [40, 58, 65, 64, 47, 56, 78, 35]
    ),
    // 070 | Oil / Wet
    preset!(
        70,
        6,
        "Vein Pull",
        "Long hair ridges pull color from previous positions, narrower at light pressure.",
        Some(shape::HAIR),
        Some(Texture { index: grain::STRIPES, moving: true, depth: 49, scale: 18 }),
        [24, 39, 100, 0, 0, 1, 0],
        [72, 84, 0, 46, 83, 82, 33],
        Lean,
        4,
        Some([48, 35, 84, 84, -8, 5, 0]),
        [24, 45, 82, 72, 38, 61, 82, 42]
    ),
    // 071 | Oil / Knife
    preset!(
        71,
        7,
        "Broad Knife Lay",
        "Firm opaque square-cornered loaded lay; actual digital thickness is not stored yet.",
        Some(shape::BLOCK),
        None,
        [18, 70, 100, 0, 0, 1, 0],
        [100, 100, 4, 71, 97, 12, 6],
        Even,
        5,
        None,
        [100, 98, 7, 90, 90, 8, 12, 4]
    ),
    // 072 | Oil / Knife
    preset!(
        72,
        7,
        "Diamond Knife",
        "Broad planar edged diamond turns in the hand for overlapping faceted strokes.",
        Some(shape::DIAMOND),
        None,
        [27, 61, 100, 12, 0, 1, 0],
        [100, 100, 1, 62, 96, 89, 8],
        Tip,
        4,
        None,
        [89, 94, 10, 87, 84, 13, 18, 5]
    ),
    // 073 | Oil / Knife
    preset!(
        73,
        7,
        "Trowel Edge",
        "Very narrow rigid flat blade-like digital footprint, aligns perpendicular to stroke.",
        Some(shape::STOCK_FLAT_STROKE),
        None,
        [32, 19, 100, 25, 0, 1, 0],
        [98, 96, 0, 56, 90, 68, 5],
        Firm,
        2,
        None,
        [75, 83, 12, 86, 92, 8, 15, 7]
    ),
    // 074 | Oil / Knife
    preset!(
        74,
        7,
        "Lobed Daub",
        "Rounded lumpy loaded imprint builds saturated discrete paint-like masses.",
        Some(shape::CHUNK),
        None,
        [45, 98, 60, 0, 19, 1, 3],
        [100, 100, 1, 66, 96, 36, 7],
        Firm,
        5,
        None,
        [95, 99, 14, 89, 86, 12, 15, 5]
    ),
    // 075 | Oil / Knife
    preset!(
        75,
        7,
        "Scored Knife",
        "Sparse directional hatch breaks firm dense fill into scratch-like striations, not actual scrape.",
        Some(shape::HATCH),
        Some(Texture { index: grain::SCRATCHES, moving: true, depth: 37, scale: 44 }),
        [23, 70, 100, 0, 0, 1, 0],
        [93, 100, 2, 61, 95, 42, 6],
        Early,
        4,
        None,
        [82, 91, 12, 85, 95, 5, 10, 7]
    ),
    // 076 | Oil / Knife
    preset!(
        76,
        7,
        "Pushed Bank",
        "Broad wet flat current-stroke body lending neighboring-color carry at boundaries.",
        Some(shape::FLAT),
        None,
        [22, 86, 100, 0, 0, 1, 0],
        [97, 99, 3, 76, 92, 14, 4],
        Firm,
        5,
        Some([12, 95, 49, 88, 37, 0, 1]),
        [96, 100, 50, 90, 88, 12, 43, 5]
    ),
    // 077 | Oil / Knife
    preset!(
        77,
        7,
        "Palette Knife Flick",
        "Short wedge dabs in turning directions with hard narrow tip.",
        Some(shape::TRIANGLE),
        None,
        [48, 66, 100, 12, 17, 1, 4],
        [100, 99, 0, 48, 98, 90, 6],
        Tip,
        2,
        None,
        [84, 89, 10, 84, 87, 12, 16, 6]
    ),
    // 078 | Oil / Knife
    preset!(
        78,
        7,
        "Relief Comb Illusion",
        "Distinct bristle clusters on moving dry patches leave actual texture breaks.",
        Some(shape::BRISTLES),
        Some(Texture { index: grain::DRY_PATCHES, moving: true, depth: 49, scale: 22 }),
        [37, 78, 100, 25, 0, 2, 1],
        [100, 100, 2, 64, 90, 36, 8],
        Firm,
        5,
        None,
        [90, 97, 17, 86, 94, 7, 12, 7]
    ),
    // 079 | Oil / Knife
    preset!(
        79,
        7,
        "Opposed Plane",
        "Counter-steering hard square forms opposing edge rhythms despite same travel.",
        Some(shape::SQUARE),
        None,
        [40, 58, -100, 12, 0, 1, 0],
        [96, 100, 2, 55, 100, 53, 10],
        Even,
        4,
        None,
        [82, 92, 5, 89, 89, 11, 13, 5]
    ),
    // 080 | Oil / Knife
    preset!(
        80,
        7,
        "Peaked Deposit Illusion",
        "Broken dense triangular or irregular solid dab with pressure late onset, no actual peaks.",
        Some(shape::STOCK_FLAT_STROKE),
        Some(Texture { index: grain::COARSE, moving: false, depth: 28, scale: 36 }),
        [53, 84, 65, 0, 10, 1, 0],
        [100, 98, 1, 65, 95, 18, 84],
        Late,
        2,
        None,
        [98, 98, 6, 90, 96, 5, 14, 4]
    ),
    // 081 | Oil / Detail
    preset!(
        81,
        8,
        "Rigger Hairline",
        "Long smooth geometric round with strong pressure-size reduction and line taper.",
        None,
        None,
        [18, 24, 100, 0, 0, 1, 0],
        [92, 100, 0, 19, 95, 100, 15],
        Tip,
        4,
        None,
        [22, 47, 7, 76, 50, 67, 48, 20]
    ),
    // 082 | Oil / Detail
    preset!(
        82,
        8,
        "Lettering Filbert",
        "Tiny angled fixed flat imprint makes serif-like corner turns rather than round stroke.",
        Some(shape::FLAT),
        None,
        [15, 28, 0, 12, 0, 1, 0],
        [94, 98, 0, 22, 90, 46, 10],
        Even,
        2,
        None,
        [42, 55, 5, 81, 66, 39, 38, 14]
    ),
    // 083 | Oil / Detail
    preset!(
        83,
        8,
        "Incised-Look Edge",
        "Hard needle marks leave spaces between dabs; draws color only, no cut.",
        Some(shape::NEEDLES),
        None,
        [36, 55, 100, 0, 4, 1, 0],
        [98, 100, 0, 24, 92, 82, 12],
        Late,
        2,
        None,
        [24, 45, 4, 74, 79, 15, 19, 21]
    ),
    // 084 | Oil / Detail
    preset!(
        84,
        8,
        "Botanical Vein",
        "Spindle-shaped responsive narrow tip with strong pressure and directional continuity.",
        Some(shape::SPINDLE),
        Some(Texture { index: grain::PAPER, moving: false, depth: 13, scale: 16 }),
        [24, 47, 100, 0, 0, 1, 0],
        [83, 96, 0, 26, 82, 76, 36],
        Early,
        4,
        None,
        [32, 51, 9, 72, 58, 47, 41, 24]
    ),
    // 085 | Oil / Detail
    preset!(
        85,
        8,
        "Hair Glint",
        "Distinct thin multiple striations fixed axial orientation and fine spacing.",
        Some(shape::HAIR),
        None,
        [28, 34, 100, 0, 2, 1, 0],
        [94, 100, 0, 21, 86, 65, 8],
        Firm,
        2,
        None,
        [41, 55, 7, 78, 71, 25, 26, 14]
    ),
    // 086 | Oil / Detail
    preset!(
        86,
        8,
        "Tiny Restored Dot",
        "Precise round hard discrete dot, opacity sensitive rather than width sensitive to pressure.",
        None,
        None,
        [82, 100, 0, 0, 0, 1, 0],
        [86, 92, 0, 15, 100, 0, 88],
        Late,
        0,
        None,
        [18, 35, 2, 62, 39, 58, 41, 34]
    ),
    // 087 | Oil / Detail
    preset!(
        87,
        8,
        "Fine Crosshatch",
        "Tight cluster of directional filaments with sparse stationary offset hatch.",
        Some(shape::HATCH),
        None,
        [46, 63, 100, 25, 11, 1, 0],
        [96, 95, 0, 27, 89, 73, 9],
        Tip,
        2,
        None,
        [29, 46, 4, 74, 73, 22, 26, 19]
    ),
    // 088 | Oil / Detail
    preset!(
        88,
        8,
        "Chromatic Stitch",
        "Slanted small stock line follows counter-angle and periodic separated placement.",
        Some(shape::STOCK_LINE),
        None,
        [70, 54, -100, 12, 0, 1, 0],
        [92, 94, 0, 23, 80, 43, 25],
        Even,
        2,
        None,
        [32, 48, 4, 75, 66, 31, 34, 21]
    ),
    // 089 | Oil / Detail
    preset!(
        89,
        8,
        "Wet Micro Blend",
        "Actual narrow wet blending on scarce charge with current color and soft pressure.",
        Some(shape::SLIM_OVAL),
        None,
        [16, 36, 100, 0, 0, 1, 0],
        [49, 73, 0, 27, 45, 75, 50],
        Soft,
        4,
        Some([47, 24, 74, 45, -20, 14, 0]),
        [13, 28, 76, 59, 29, 83, 88, 63]
    ),
    // 090 | Oil / Detail
    preset!(
        90,
        8,
        "Quill Tip",
        "Angular narrow hooked stroke imprint with strong width variation and finger taper.",
        Some(shape::STOCK_HOOK),
        None,
        [28, 45, 100, 0, 0, 1, 0],
        [92, 98, 0, 24, 90, 100, 18],
        Tip,
        5,
        None,
        [37, 49, 7, 76, 69, 29, 30, 16]
    ),
    // 091 | Oil / Gesture
    preset!(
        91,
        9,
        "Thrown Bristle",
        "Scattered multiple bristle stamps with wide count jitter, preserving actual fixed colors.",
        Some(shape::BRISTLES),
        None,
        [62, 76, 60, 0, 70, 4, 21],
        [92, 97, 0, 66, 88, 68, 24],
        Scatter,
        2,
        None,
        [57, 74, 12, 69, 75, 22, 29, 15]
    ),
    // 092 | Oil / Gesture
    preset!(
        92,
        9,
        "Gestural Splay",
        "Broad hair footprint with variable angle and actual pressure width for sweeping ribbons.",
        Some(shape::HAIR),
        Some(Texture { index: grain::FIBRE, moving: true, depth: 41, scale: 34 }),
        [42, 69, 100, 0, 24, 2, 6],
        [90, 100, 1, 73, 79, 87, 7],
        Lean,
        5,
        None,
        [72, 86, 17, 80, 78, 23, 29, 15]
    ),
    // 093 | Oil / Gesture
    preset!(
        93,
        9,
        "Broken Ribbon",
        "Concave-looking jagged stock hook trail aligned side-on, sparse path modulation.",
        Some(shape::STOCK_HOOK),
        Some(Texture { index: grain::DRY_PATCHES, moving: true, depth: 57, scale: 32 }),
        [45, 58, 100, 25, 30, 1, 6],
        [89, 92, 0, 62, 80, 50, 36],
        Early,
        3,
        None,
        [50, 71, 11, 70, 84, 15, 25, 27]
    ),
    // 094 | Oil / Gesture
    preset!(
        94,
        9,
        "Sponge-Lift Look",
        "Real sponge-shaped dots; reverse pressure opacity means stronger press leaves less color, no lift/removal.",
        Some(shape::SPONGE),
        Some(Texture { index: grain::COARSE, moving: false, depth: 66, scale: 38 }),
        [49, 86, 0, 0, 43, 2, 9],
        [73, 85, 2, 59, 64, 21, -82],
        Inverse,
        0,
        None,
        [19, 43, 9, 52, 74, 30, 39, 45]
    ),
    // 095 | Oil / Gesture
    preset!(
        95,
        9,
        "Flicked Scatter",
        "Multi-stamp flick tips with random rotation and large separation, for dispersed marks.",
        Some(shape::FLICKS),
        None,
        [76, 93, 0, 0, 91, 5, 23],
        [86, 97, 0, 54, 92, 69, 37],
        Scatter,
        2,
        None,
        [34, 51, 3, 60, 67, 39, 33, 21]
    ),
    // 096 | Oil / Gesture
    preset!(
        96,
        9,
        "Vortex Drag",
        "Counter-following cloud streaks carry current native wet color on high pull and graded load.",
        Some(shape::STOCK_MESS),
        Some(Texture { index: grain::WASH, moving: true, depth: 22, scale: 48 }),
        [31, 86, -100, 0, 18, 1, 4],
        [68, 89, 2, 77, 72, 54, 33],
        Soft,
        5,
        Some([58, 55, 83, 72, 44, 20, 1]),
        [54, 69, 85, 67, 47, 68, 82, 26]
    ),
    // 097 | Oil / Gesture
    preset!(
        97,
        9,
        "Torn Plane",
        "Hard irregular shard contour rotates absolutely while random rotation gives varied patch edges.",
        Some(shape::STOCK_CHUNK),
        Some(Texture { index: grain::ROUGH_CANVAS, moving: false, depth: 35, scale: 26 }),
        [53, 89, 0, 14, 55, 1, 7],
        [97, 100, 1, 64, 97, 30, 28],
        Firm,
        4,
        None,
        [75, 84, 11, 82, 85, 14, 20, 10]
    ),
    // 098 | Oil / Gesture
    preset!(
        98,
        9,
        "Graphite-Like Oil Sketch",
        "Dry elongated charcoal tooth with fine jitter, following pressure-dependent light marks.",
        Some(shape::PASTEL),
        Some(Texture { index: grain::CHARCOAL, moving: false, depth: 78, scale: 25 }),
        [42, 49, 100, 0, 16, 2, 6],
        [65, 68, 0, 46, 70, 75, 80],
        Late,
        1,
        None,
        [17, 38, 4, 55, 88, 15, 23, 47]
    ),
    // 099 | Oil / Gesture
    preset!(
        99,
        9,
        "Imperfect Mosaic",
        "Geometric block with independent randomized rotations and clipped shape, irregular edge tiling.",
        Some(shape::SQUARE),
        Some(Texture { index: grain::SPECKLE, moving: true, depth: 29, scale: 28 }),
        [59, 80, 43, 0, 47, 2, 8],
        [95, 99, 1, 71, 92, 14, 13],
        Even,
        2,
        None,
        [68, 81, 9, 78, 81, 19, 23, 10]
    ),
    // 100 | Oil / Gesture
    preset!(
        100,
        9,
        "Open-Weave Gesture",
        "Multiple broad feather strokes with substantial fixed weave windows and direction-sensitive paths.",
        Some(shape::FEATHER),
        Some(Texture { index: grain::WEAVE, moving: false, depth: 72, scale: 50 }),
        [43, 81, 100, 25, 33, 3, 12],
        [93, 97, 2, 72, 80, 65, 23],
        Lean,
        5,
        None,
        [62, 79, 13, 76, 88, 13, 19, 17]
    ),
];
