//! GPUI Component 0.9.1 theme/color.rs and default-colors.json (Apache-2.0).
//! RGB values are derived from hslChannel, the field used by GPUI's deserializer.
use conv::ConvUtil as _;

const SCALES: [usize; 11] = [50, 100, 200, 300, 400, 500, 600, 700, 800, 900, 950];

fn palette(name: &str) -> Option<&'static [u32; 11]> {
    Some(match name {
        "gray" => &[
            0xf9_fafb, 0xf3_f4f6, 0xe5_e7eb, 0xd1_d5db, 0x9c_a3af, 0x6b_7280, 0x4b_5563, 0x37_4151,
            0x1f_2937, 0x11_1827, 0x03_0712,
        ],
        "neutral" => &[
            0xfa_fafa, 0xf5_f5f5, 0xe5_e5e5, 0xd4_d4d4, 0xa3_a3a3, 0x73_7373, 0x52_5252, 0x40_4040,
            0x26_2626, 0x17_1717, 0x0a_0a0a,
        ],
        "red" => &[
            0xfe_f2f2, 0xfe_e2e2, 0xfe_caca, 0xfc_a5a5, 0xf8_7171, 0xef_4444, 0xdc_2626, 0xb9_1c1c,
            0x99_1b1b, 0x7f_1d1d, 0x45_0a0a,
        ],
        "orange" => &[
            0xff_f7ed, 0xff_edd5, 0xfe_d7aa, 0xfd_ba74, 0xfb_923c, 0xf9_7316, 0xea_580c, 0xc2_410c,
            0x9a_3412, 0x7c_2d12, 0x43_1407,
        ],
        "amber" => &[
            0xff_fbeb, 0xfe_f3c7, 0xfd_e68a, 0xfc_d34d, 0xfb_bf24, 0xf5_9e0b, 0xd9_7706, 0xb4_5309,
            0x92_400e, 0x78_350f, 0x45_1a03,
        ],
        "yellow" => &[
            0xfe_fce8, 0xfe_f9c3, 0xfe_f08a, 0xfd_e047, 0xfa_cc15, 0xea_b308, 0xca_8a04, 0xa1_6207,
            0x85_4d0e, 0x71_3f12, 0x42_2006,
        ],
        "lime" => &[
            0xf7_fee7, 0xec_fccb, 0xd9_f99d, 0xbe_f264, 0xa3_e635, 0x84_cc16, 0x65_a30d, 0x4d_7c0f,
            0x3f_6212, 0x36_5314, 0x1a_2e05,
        ],
        "green" => &[
            0xf0_fdf4, 0xdc_fce7, 0xbb_f7d0, 0x86_efac, 0x4a_de80, 0x22_c55e, 0x16_a34a, 0x15_803d,
            0x16_6534, 0x14_532d, 0x05_2e16,
        ],
        "emerald" => &[
            0xec_fdf5, 0xd1_fae5, 0xa7_f3d0, 0x6e_e7b7, 0x34_d399, 0x10_b981, 0x05_9669, 0x04_7857,
            0x06_5f46, 0x06_4e3b, 0x02_2c22,
        ],
        "teal" => &[
            0xf0_fdfa, 0xcc_fbf1, 0x99_f6e4, 0x5e_ead4, 0x2d_d4bf, 0x14_b8a6, 0x0d_9488, 0x0f_766e,
            0x11_5e59, 0x13_4e4a, 0x04_2f2e,
        ],
        "cyan" => &[
            0xec_feff, 0xcf_fafe, 0xa5_f3fc, 0x67_e8f9, 0x22_d3ee, 0x06_b6d4, 0x08_91b2, 0x0e_7490,
            0x15_5e75, 0x16_4e63, 0x08_3344,
        ],
        "sky" => &[
            0xf0_f9ff, 0xe0_f2fe, 0xba_e6fd, 0x7d_d3fc, 0x38_bdf8, 0x0e_a5e9, 0x02_84c7, 0x03_69a1,
            0x07_5985, 0x0c_4a6e, 0x08_2f49,
        ],
        "blue" => &[
            0xef_f6ff, 0xdb_eafe, 0xbf_dbfe, 0x93_c5fd, 0x60_a5fa, 0x3b_82f6, 0x25_63eb, 0x1d_4ed8,
            0x1e_40af, 0x1e_3a8a, 0x17_2554,
        ],
        "indigo" => &[
            0xee_f2ff, 0xe0_e7ff, 0xc7_d2fe, 0xa5_b4fc, 0x81_8cf8, 0x63_66f1, 0x4f_46e5, 0x43_38ca,
            0x37_30a3, 0x31_2e81, 0x1e_1b4b,
        ],
        "violet" => &[
            0xf5_f3ff, 0xed_e9fe, 0xdd_d6fe, 0xc4_b5fd, 0xa7_8bfa, 0x8b_5cf6, 0x7c_3aed, 0x6d_28d9,
            0x5b_21b6, 0x4c_1d95, 0x2e_1065,
        ],
        "purple" => &[
            0xfa_f5ff, 0xf3_e8ff, 0xe9_d5ff, 0xd8_b4fe, 0xc0_84fc, 0xa8_55f7, 0x93_33ea, 0x7e_22ce,
            0x6b_21a8, 0x58_1c87, 0x3b_0764,
        ],
        "fuchsia" => &[
            0xfd_f4ff, 0xfa_e8ff, 0xf5_d0fe, 0xf0_abfc, 0xe8_79f9, 0xd9_46ef, 0xc0_26d3, 0xa2_1caf,
            0x86_198f, 0x70_1a75, 0x4a_044e,
        ],
        "pink" => &[
            0xfd_f2f8, 0xfc_e7f3, 0xfb_cfe8, 0xf9_a8d4, 0xf4_72b6, 0xec_4899, 0xdb_2777, 0xbe_185d,
            0x9d_174d, 0x83_1843, 0x50_0724,
        ],
        "rose" => &[
            0xff_f1f2, 0xff_e4e6, 0xfe_cdd3, 0xfd_a4af, 0xfb_7185, 0xf4_3f5e, 0xe1_1d48, 0xbe_123c,
            0x9f_1239, 0x88_1337, 0x4c_0519,
        ],
        _ => return None,
    })
}

pub(super) fn hex(text: &str) -> Option<u32> {
    let source = text.trim_end().strip_prefix('#')?;
    if !source.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    match source.len() {
        3 | 4 => {
            let rgba = source.chars().try_fold(0_u32, |acc, c| {
                let nibble = c.to_digit(16)?;
                Some((acc << 8) | (nibble << 4) | nibble)
            })?;
            Some(if source.len() == 3 {
                (rgba << 8) | 255
            } else {
                rgba
            })
        }
        6 => Some((u32::from_str_radix(source, 16).ok()? << 8) | 255),
        8 => u32::from_str_radix(source, 16).ok(),
        _ => None,
    }
}

pub(super) fn parse(text: &str) -> Option<u32> {
    if text.starts_with('#') {
        return hex(text);
    }
    let (swatch, opacity) = text
        .split_once('/')
        .map_or((text, None), |(name, opacity)| {
            (name, opacity.parse::<f32>().ok())
        });
    let (name, scale) = swatch
        .split_once('-')
        .map_or((swatch, 500), |(name, scale)| {
            (name, scale.parse::<usize>().unwrap_or(500))
        });
    let rgb = match name.to_ascii_lowercase().as_str() {
        "black" => 0,
        "white" => 0xff_ffff,
        name => *palette(name)?.get(SCALES.iter().position(|&s| s == scale).unwrap_or(5))?,
    };
    let opacity = opacity.unwrap_or(100.);
    if opacity > 100. {
        return None;
    }
    let alpha = (opacity.max(0.) / 100. * 255.)
        .round()
        .approx_as::<u8>()
        .ok()?;
    Some((rgb << 8) | u32::from(alpha))
}
