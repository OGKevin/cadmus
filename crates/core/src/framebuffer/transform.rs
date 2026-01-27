use super::image::Pixmap;
use crate::color::Color;
use lazy_static::lazy_static;

#[cfg(any(feature = "kobo", docsrs))]
pub type ColorTransform = fn(u32, u32, Color) -> Color;

const DITHER_PITCH: u32 = 128;

#[cfg(any(feature = "kobo", docsrs))]
lazy_static! {
    // Tileable blue noise matrix.
    pub static ref DITHER_G16_DRIFTS: Vec<i8> = {
        let pixmap = Pixmap::from_png("resources/blue_noise-128.png").unwrap();
        // The gap between two succesive colors in G16 is 17.
        // Map {0 .. 255} to {-8 .. 8}.
        pixmap.data().iter().map(|&v| {
            match v {
                  0..=119 => v as i8 / 15 - 8,
                      120 => 0,
                121..=255 => ((v - 121) / 15) as i8,
            }
        }).collect()
    };
}

lazy_static! {
    // Tileable blue noise matrix.
    pub static ref DITHER_G2_DRIFTS: Vec<i8> = {
        let pixmap = Pixmap::from_png("resources/blue_noise-128.png").unwrap();
        // Map {0 .. 255} to {-128 .. 127}.
        pixmap.data().iter().map(|&v| {
            match v {
                  0..=127 => -128 + (v as i8),
                128..=255 => (v - 128) as i8,
            }
        }).collect()
    };
}

// Ordered dithering.
// The input color is in {0 .. 255}.
// The output color is in G16.
// G16 := {17 * i | i ∈ {0 .. 15}}.
#[cfg(any(feature = "kobo", docsrs))]
pub fn transform_dither_g16(x: u32, y: u32, color: Color) -> Color {
    let gray = color.gray();
    // Get the address of the drift value.
    let addr = (x % DITHER_PITCH) + (y % DITHER_PITCH) * DITHER_PITCH;
    // Apply the drift to the input color.
    let c = (gray as i16 + DITHER_G16_DRIFTS[addr as usize] as i16).clamp(0, 255);
    // Compute the distance to the previous color in G16.
    let d = c % 17;
    // Return the nearest color in G16.
    Color::Gray(if d < 9 {
        (c - d) as u8
    } else {
        (c + (17 - d)) as u8
    })
}

// Ordered dithering.
// The input color is in {0 .. 255}.
// The output color is in {0, 255}.
pub fn transform_dither_g2(x: u32, y: u32, color: Color) -> Color {
    let gray = color.gray();
    // Get the address of the drift value.
    let addr = (x % DITHER_PITCH) + (y % DITHER_PITCH) * DITHER_PITCH;
    // Apply the drift to the input color.
    quantize_g2(gray, DITHER_G2_DRIFTS[addr as usize])
}
fn quantize_g2(gray: u8, drift: i8) -> Color {
    let c = (gray as i16 + drift as i16).clamp(0, 255);
    Color::Gray(if c < 128 { 0 } else { 255 })
}

lazy_static! {
    /// Raw values of the tileable blue-noise matrix, in {0 .. 255}; they
    /// double as per-pixel thresholds for sparse ink patterns.
    ///
    /// The matrix lives in the crate instead of the runtime `resources/`
    /// bundle so every build — including host tests and CI jobs that skip
    /// `cadmuscli download-assets` — can embed it at compile time.
    pub static ref BLUE_NOISE: Vec<u8> = {
        Pixmap::from_png_bytes(include_bytes!("../../assets/blue_noise-128.png"))
            .unwrap()
            .data()
            .to_vec()
    };
}

/// Whether a pixel carrying `ink` coverage ({0 .. 255}, the combined glyph
/// blackness times the pattern's fill fraction) turns on when spread over
/// the tileable blue-noise matrix, so a fractional fill renders as an
/// ordered pattern instead of an e-ink modulation gray.
pub fn noise_bit(x: u32, y: u32, ink: u8) -> bool {
    if ink == 0 {
        return false;
    }
    let addr = (x % DITHER_PITCH) + (y % DITHER_PITCH) * DITHER_PITCH;
    BLUE_NOISE[addr as usize] < ink
}

#[cfg(any(feature = "kobo", docsrs))]
pub fn transform_identity(_x: u32, _y: u32, color: Color) -> Color {
    color
}
#[cfg(test)]
mod tests {
    use super::{BLUE_NOISE, quantize_g2};
    use crate::color::Color;

    #[test]
    fn g2_quantization_uses_only_black_and_white() {
        for drift in i8::MIN..=i8::MAX {
            for gray in 0..=u8::MAX {
                assert!(matches!(quantize_g2(gray, drift), Color::Gray(0 | 255)));
            }
        }
    }

    #[test]
    fn noise_bit_spreads_scaled_coverage_over_the_pitch() {
        assert!(!super::noise_bit(0, 0, 0));
        let lit = |ink: u8| {
            (0..128u32)
                .flat_map(|y| (0..128u32).map(move |x| (x, y)))
                .filter(|&(x, y)| super::noise_bit(x, y, ink))
                .count()
        };
        // Each of the 256 matrix values appears 64 times, so the fraction of
        // lit pixels tracks the threshold against a uniform value grid.
        assert_eq!(lit(1), 64);
        assert_eq!(lit(120), 7680);
        assert_eq!(lit(200), 12800);
        // Full ink lights all pixels but the 64 that hold the top value.
        assert_eq!(lit(255), 16320);
    }

    #[test]
    fn noise_bit_coverages_order_by_density() {
        let lit = |ink: u8| {
            (0..128u32)
                .flat_map(|y| (0..128u32).map(move |x| (x, y)))
                .filter(|&(x, y)| super::noise_bit(x, y, ink))
                .count()
        };
        assert!(lit(200) > lit(120));
        assert!(lit(120) > lit(0));
    }

    #[test]
    fn blue_noise_matrix_covers_the_threshold_range() {
        assert_eq!(BLUE_NOISE.len(), 128 * 128);
        assert_eq!(
            (
                *BLUE_NOISE.iter().min().unwrap(),
                *BLUE_NOISE.iter().max().unwrap()
            ),
            (0, 255)
        );
    }

    #[test]
    fn noise_bit_is_stable_across_pitch_tiles() {
        for x in 0..256u32 {
            for y in 0..256u32 {
                assert_eq!(
                    super::noise_bit(x, y, 100),
                    super::noise_bit(x % 128, y % 128, 100)
                );
            }
        }
    }
}
