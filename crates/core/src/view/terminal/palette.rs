use crate::color::Color;

const BASE: [[u8; 3]; 16] = [
    [0x24, 0x24, 0x24],
    [0xf6, 0x2b, 0x5a],
    [0x47, 0xb4, 0x13],
    [0xe3, 0xc4, 0x01],
    [0x24, 0xac, 0xd4],
    [0xf2, 0xaf, 0xfd],
    [0x13, 0xc2, 0x99],
    [0xe6, 0xe6, 0xe6],
    [0x61, 0x61, 0x61],
    [0xff, 0x4d, 0x51],
    [0x35, 0xd4, 0x50],
    [0xe9, 0xe8, 0x36],
    [0x5d, 0xc5, 0xf8],
    [0xfe, 0xab, 0xf2],
    [0x24, 0xdf, 0xc4],
    [0xff, 0xff, 0xff],
];
const CUBE_LEVELS: [u8; 6] = [0x00, 0x5f, 0x87, 0xaf, 0xd7, 0xff];

/// Default foreground reported for OSC 10 queries; foot's default.
pub(super) const FOREGROUND: [u8; 3] = [0x83, 0x94, 0x96];
/// Default background reported for OSC 11 queries; foot's default.
pub(super) const BACKGROUND: [u8; 3] = [0x00, 0x2b, 0x36];

/// The 256-color palette reported for `OSC 4 ; N ; ?` queries: foot's
/// default (starlight V4) palette. Multiplexers like herdr install the
/// host palette into pane terminals, so TUIs that probe both (jjui,
/// OpenCode, Helix) end up choosing colors from the exact values
/// reported here — the same values `is_dark_background` renders.
pub(super) fn indexed_rgb(index: u8) -> [u8; 3] {
    match index {
        0..=15 => BASE[usize::from(index)],
        16..=231 => {
            let color = index - 16;
            [
                CUBE_LEVELS[usize::from(color / 36)],
                CUBE_LEVELS[usize::from(color / 6 % 6)],
                CUBE_LEVELS[usize::from(color % 6)],
            ]
        }
        232..=255 => [8 + (index - 232) * 10; 3],
    }
}

/// Whether a requested background must render inverted (black) on the
/// monochrome screen. Light backgrounds are indistinguishable from the
/// paper default and render normally, so programs that paint subtle light
/// highlights keep readable black text instead of a black cell.
///
/// Indexed backgrounds resolve through the same foot palette reported
/// over OSC 4, so what a probing program chose from our answers is what
/// it gets rendered with.
pub(super) fn is_dark_background(background: vt100::Color) -> bool {
    const LIGHT_THRESHOLD: u8 = 128;
    let gray = match background {
        vt100::Color::Default => return false,
        vt100::Color::Idx(index) => Color::from_rgb(&indexed_rgb(index)).gray(),
        vt100::Color::Rgb(red, green, blue) => Color::Rgb(red, green, blue).gray(),
    };
    gray < LIGHT_THRESHOLD
}

#[cfg(test)]
mod tests {
    use super::{BACKGROUND, FOREGROUND, indexed_rgb, is_dark_background};

    #[test]
    fn matches_foot_s_default_palette() {
        assert_eq!(indexed_rgb(0), [0x24, 0x24, 0x24]); // black
        assert_eq!(indexed_rgb(7), [0xe6, 0xe6, 0xe6]); // white
        assert_eq!(indexed_rgb(8), [0x61, 0x61, 0x61]); // bright black
        assert_eq!(indexed_rgb(9), [0xff, 0x4d, 0x51]); // bright red
        assert_eq!(indexed_rgb(16), [0x00, 0x00, 0x00]);
        assert_eq!(indexed_rgb(21), [0x00, 0x00, 0xff]);
        assert_eq!(indexed_rgb(231), [0xff, 0xff, 0xff]);
        assert_eq!(indexed_rgb(232), [0x08, 0x08, 0x08]);
        assert_eq!(indexed_rgb(255), [0xee, 0xee, 0xee]);
    }

    #[test]
    fn advertised_defaults_form_a_dark_scheme() {
        assert!(is_dark_background(vt100::Color::Rgb(
            BACKGROUND[0],
            BACKGROUND[1],
            BACKGROUND[2]
        )));
        assert!(!is_dark_background(vt100::Color::Rgb(
            FOREGROUND[0],
            FOREGROUND[1],
            FOREGROUND[2]
        )));
    }

    #[test]
    fn advertised_selection_colours_stay_visible_on_the_paper() {
        // Program-reported slots that the same and other probing programs
        // use for selected-row backgrounds in each appearance: white for
        // light, bright black for dark.
        assert!(!is_dark_background(vt100::Color::Idx(7)));
        assert!(is_dark_background(vt100::Color::Idx(8)));
    }

    #[test]
    fn backgrounds_toggle_inversion_at_half_luminance() {
        assert!(!is_dark_background(vt100::Color::Default));
        // A foot-black background sits below the threshold; bright white above it.
        assert!(is_dark_background(vt100::Color::Idx(0)));
        assert!(!is_dark_background(vt100::Color::Idx(15)));
        assert!(is_dark_background(vt100::Color::Rgb(26, 26, 26)));
        assert!(!is_dark_background(vt100::Color::Rgb(238, 238, 238)));
    }
}
