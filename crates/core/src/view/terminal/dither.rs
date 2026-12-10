use super::palette;

/// Ink coverage each hue class paints dense glyph pixels with, before the
/// user's `dither-intensity` multiplier. Tuned for e-ink glass around
/// 300 DPI, where glyph pixels are almost fully covered: the coverage is
/// the fraction of a covered pixel's grid points the blue-noise pattern
/// keeps lit, so 180 renders warm text at about 7 of 10 dots and 128
/// renders green at about 1 of 2, both dense enough to read yet plainly
/// lighter than solid plain text.
const GREEN_COVERAGE: f32 = 128.0;
const WARM_COVERAGE: f32 = 180.0;

/// The way a cell's text carries color information on the monochrome
/// screen, which has no native grayscale to distinguish a green word from
/// a red one.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum Ink {
    /// Default or tintless foreground: solid black text.
    #[default]
    Plain,
    /// Green text: black strokes thinned to an airy, near-half pattern.
    Green,
    /// Red, orange, and yellow text: a tight pattern that keeps small
    /// glyphs readable while staying clearly denser than green.
    Warm,
}

impl Ink {
    fn from_foreground(color: vt100::Color) -> Self {
        match hue(pixel_rgb(color)) {
            Hue::Green => Self::Green,
            Hue::Warm => Self::Warm,
            Hue::Neutral => Self::Plain,
        }
    }

    /// Ink coverage to spread glyph pixels with, scaled by the user's
    /// `dither-intensity`; 255 renders solid black.
    pub(super) fn coverage(self, dither_intensity: f32) -> u8 {
        const SOLID: u8 = 255;
        let hue_coverage = match self {
            Self::Plain => return SOLID,
            Self::Green => GREEN_COVERAGE,
            Self::Warm => WARM_COVERAGE,
        };
        let coverage = hue_coverage * dither_intensity;
        if !coverage.is_finite() {
            return SOLID;
        }
        coverage.clamp(1.0, f32::from(SOLID)) as u8
    }
}

enum Hue {
    Green,
    Warm,
    Neutral,
}

fn hue(rgb: [u8; 3]) -> Hue {
    let [red, green, blue] = rgb;
    let max = red.max(green).max(blue);
    let min = red.min(green).min(blue);
    // White, black, and gray carry no hue worth encoding as texture.
    if max.saturating_sub(min) < 32 {
        return Hue::Neutral;
    }
    if green > red && green > blue {
        return Hue::Green;
    }
    if red >= green && red > blue {
        return Hue::Warm;
    }
    Hue::Neutral
}

/// Resolves a terminal foreground color to display RGB, routing indexed
/// colors through the same foot palette reported over OSC 4 so what a
/// probing program chose is what gets textured.
fn pixel_rgb(color: vt100::Color) -> [u8; 3] {
    match color {
        vt100::Color::Default => [0, 0, 0],
        vt100::Color::Idx(index) => palette::indexed_rgb(index),
        vt100::Color::Rgb(red, green, blue) => [red, green, blue],
    }
}

/// Chooses the textured render path for a cell: colored text is dithered
/// with a hue-specific pattern — bold included, so headings and emphasized
/// text keep their color. Inverted cells (selected rows, dark backgrounds)
/// still need maximum contrast and stay solid.
pub(super) fn foreground_ink(cell: &vt100::Cell) -> Ink {
    let ink = Ink::from_foreground(cell.fgcolor());
    if cell.inverse() || palette::is_dark_background(cell.bgcolor()) {
        Ink::Plain
    } else {
        ink
    }
}

#[cfg(test)]
mod tests {
    use super::{Ink, foreground_ink, hue, pixel_rgb};

    /// vt100 0.18 takes `NonZeroU16` grid sizes; test grids are always non-zero.
    fn grid(value: u16) -> std::num::NonZeroU16 {
        std::num::NonZeroU16::new(value).expect("test grid dimensions must be non-zero")
    }

    fn cell_with_foreground(sequence: &[u8]) -> vt100::Cell {
        let mut parser = vt100::Parser::new(grid(1), grid(6), 0);
        parser.process(sequence);
        parser.screen().cell(0, 0).expect("cell rendered").clone()
    }

    #[test]
    fn indexed_and_truecolor_greens_use_the_green_pattern() {
        assert_eq!(
            foreground_ink(&cell_with_foreground(b"\x1b[32mG")),
            Ink::Green
        );
        assert_eq!(
            foreground_ink(&cell_with_foreground(b"\x1b[38;2;71;180;19mG")),
            Ink::Green
        );
    }

    #[test]
    fn indexed_and_truecolor_reds_use_the_warm_pattern() {
        assert_eq!(
            foreground_ink(&cell_with_foreground(b"\x1b[31mR")),
            Ink::Warm
        );
        assert_eq!(
            foreground_ink(&cell_with_foreground(b"\x1b[38;2;246;43;90mR")),
            Ink::Warm
        );
    }

    #[test]
    fn blues_and_neutrals_render_as_plain_ink() {
        assert_eq!(
            foreground_ink(&cell_with_foreground(b"\x1b[34mB")),
            Ink::Plain
        );
        assert_eq!(
            foreground_ink(&cell_with_foreground(b"\x1b[37mW")),
            Ink::Plain
        );
        assert_eq!(
            foreground_ink(&cell_with_foreground(b"\x1b[38;2;255;255;255mW")),
            Ink::Plain
        );
    }

    #[test]
    fn inverse_and_dark_backgrounds_override_coloring() {
        let inverse = cell_with_foreground(b"\x1b[7;32mG");
        assert_eq!(foreground_ink(&inverse), Ink::Plain);
        let on_dark = cell_with_foreground(b"\x1b[32;48;2;26;26;26mG");
        assert_eq!(foreground_ink(&on_dark), Ink::Plain);
    }

    #[test]
    fn bold_colored_text_keeps_its_hue_pattern() {
        let bold_green = cell_with_foreground(b"\x1b[1;32mG");
        assert_eq!(foreground_ink(&bold_green), Ink::Green);
        let bold_warm = cell_with_foreground(b"\x1b[1;31mR");
        assert_eq!(foreground_ink(&bold_warm), Ink::Warm);
        // Inversion still wins over bold when combined.
        let inverse_bold = cell_with_foreground(b"\x1b[1;7;32mG");
        assert_eq!(foreground_ink(&inverse_bold), Ink::Plain);
    }

    #[test]
    fn low_saturation_colors_carry_no_hue() {
        assert!(matches!(
            hue(pixel_rgb(vt100::Color::Rgb(26, 26, 26))),
            super::Hue::Neutral
        ));
        assert!(matches!(
            hue(pixel_rgb(vt100::Color::Rgb(238, 238, 238))),
            super::Hue::Neutral
        ));
    }

    #[test]
    fn coverage_levels_stay_well_apart() {
        let plain = Ink::Plain.coverage(1.0) as u16;
        let warm = Ink::Warm.coverage(1.0) as u16;
        let green = Ink::Green.coverage(1.0) as u16;
        assert_eq!(plain, 255, "plain text must stay solid black");
        assert!(
            warm - green >= 50,
            "warm and green must read as different densities"
        );
        assert!(
            green >= 80,
            "green text must keep its strokes legible at the default intensity"
        );
    }

    #[test]
    fn dither_intensity_scales_color_coverage() {
        assert_eq!(Ink::Warm.coverage(0.5), 90);
        assert_eq!(Ink::Green.coverage(0.5), 64);
        // Denser-than-default headroom: the patterns gain dots with the
        // multiplier and saturate at solid ink, never above it.
        assert_eq!(Ink::Warm.coverage(1.5), 255);
        assert_eq!(Ink::Green.coverage(1.2), 153);
        // Malformed intensities degrade to solid ink rather than garbage.
        assert_eq!(Ink::Warm.coverage(f32::NAN), 255);
        assert_eq!(Ink::Green.coverage(f32::INFINITY), 255);
    }
}
