use super::palette;
use std::num::NonZeroU16;
use vt100::{Callbacks, Parser, Screen};

/// A reply the terminal owes the program in answer to a device query that
/// arrived in its output stream.
///
/// The answers describe a dark host terminal — foot's default colors —
/// because programs probe these to pick their own themes (light vs dark
/// variants, selected-row backgrounds). On the monochrome screen the dark
/// variants are the readable ones: their highlight backgrounds invert to
/// white-on-black, while light variants paint backgrounds the renderer
/// leaves invisible on the white paper.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum DeviceResponse {
    /// Primary device attributes: VT220 level 2 with ANSI color.
    PrimaryAttributes,
    /// Cursor position report (DSR-CPR), in 1-based coordinates.
    CursorPosition { row: u16, col: u16 },
    /// OSC 10: the default foreground, foot's light gray-blue.
    DefaultForeground,
    /// OSC 11: the default background, foot's deep solarized blue.
    DefaultBackground,
    /// OSC 12: foot's default cursor, the foreground over the background.
    CursorColor,
    /// OSC 4: one report per explicitly requested palette index.
    PaletteColor { index: u8 },
    /// xterm mode-996 color-scheme report (`CSI ? 996 n`): dark, so probing
    /// programs pick their dark theme variants, whose highlight colors
    /// survive the monochrome screen.
    DarkColorScheme,
}

impl DeviceResponse {
    pub(super) fn escape_sequence(&self) -> Vec<u8> {
        fn osc_rgb(rgb: [u8; 3]) -> String {
            format!(
                "rgb:{:02x}{:02x}/{:02x}{:02x}/{:02x}{:02x}",
                rgb[0], rgb[0], rgb[1], rgb[1], rgb[2], rgb[2]
            )
        }

        match self {
            Self::PrimaryAttributes => b"\x1b[?62;22c".to_vec(),
            Self::CursorPosition { row, col } => {
                format!("\x1b[{};{}R", row + 1, col + 1).into_bytes()
            }
            Self::DefaultForeground => {
                format!("\x1b]10;{}\x1b\\", osc_rgb(palette::FOREGROUND)).into_bytes()
            }
            Self::DefaultBackground => {
                format!("\x1b]11;{}\x1b\\", osc_rgb(palette::BACKGROUND)).into_bytes()
            }
            Self::CursorColor => {
                format!("\x1b]12;{}\x1b\\", osc_rgb(palette::FOREGROUND)).into_bytes()
            }
            Self::PaletteColor { index } => format!(
                "\x1b]4;{index};{}\x1b\\",
                osc_rgb(palette::indexed_rgb(*index))
            )
            .into_bytes(),
            Self::DarkColorScheme => b"\x1b[?997;1n".to_vec(),
        }
    }
}

/// Collects device queries seen in the output stream so the session can answer
/// them on the PTY input; shells like fish stall at startup until the primary
/// device attribute query is answered.
#[derive(Default)]
struct QueryCallbacks {
    pending: Vec<DeviceResponse>,
}

impl Callbacks for QueryCallbacks {
    fn unhandled_csi(
        &mut self,
        screen: &mut Screen,
        i1: Option<u8>,
        _i2: Option<u8>,
        params: &[&[u16]],
        c: char,
    ) {
        // Per DEC STD 070, only an omitted or zero parameter makes DA a
        // request. Replies from other terminals carry a private marker
        // (`?`, `>`, `=`) in the intermediate and must not be answered.
        let request_param = params.first().and_then(|param| param.first());
        match (i1, c) {
            (None, 'c') if request_param.is_none_or(|&p| p == 0) => {
                self.pending.push(DeviceResponse::PrimaryAttributes);
            }
            (None, 'n') if request_param == Some(&6) => {
                let (row, col) = screen.cursor_position();
                self.pending
                    .push(DeviceResponse::CursorPosition { row, col });
            }
            // xterm mode-996 color-scheme query; answered with the dark
            // persona apps expect from the reported palette and defaults.
            (Some(b'?'), 'n') if request_param == Some(&996) => {
                self.pending.push(DeviceResponse::DarkColorScheme);
            }
            _ => {}
        }
    }

    fn unhandled_osc(&mut self, _screen: &mut Screen, params: &[&[u8]]) {
        // OSC parameters split on `;`, so `OSC 10 ; ?` arrives as ["10", "?"].
        let response = match params {
            [command, b"?"] => match *command {
                b"10" => Some(DeviceResponse::DefaultForeground),
                b"11" => Some(DeviceResponse::DefaultBackground),
                b"12" => Some(DeviceResponse::CursorColor),
                _ => None,
            },
            // `OSC 4 ; N ; ?` — one reply per requested palette index.
            [b"4", index, b"?"] => {
                parse_palette_index(index).map(|index| DeviceResponse::PaletteColor { index })
            }
            _ => None,
        };
        if let Some(response) = response {
            self.pending.push(response);
        }
    }
}

/// Parses the requested 256-color palette index from an `OSC 4 ; N ; ?`
/// query, rejecting malformed and out-of-range values.
fn parse_palette_index(param: &[u8]) -> Option<u8> {
    if param.is_empty() || param.len() > 3 || !param.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let index = param
        .iter()
        .fold(0u16, |index, &digit| index * 10 + u16::from(digit - b'0'));
    u8::try_from(index).ok()
}

pub(super) struct Emulator {
    parser: Parser<QueryCallbacks>,
}

/// vt100 0.18 models screen dimensions as `NonZeroU16`; the renderer never
/// yields fewer than one cell, so clamp degenerate sizes to a one-cell grid.
fn grid_dimension(value: u16) -> NonZeroU16 {
    NonZeroU16::new(value).unwrap_or(NonZeroU16::MIN)
}

impl Emulator {
    pub(super) fn new(rows: u16, cols: u16) -> Self {
        Emulator {
            parser: Parser::new_with_callbacks(
                grid_dimension(rows),
                grid_dimension(cols),
                1000,
                QueryCallbacks::default(),
            ),
        }
    }

    /// Drains the device queries collected by the last feeds; each returned
    /// response must be written to the PTY input exactly once.
    pub(super) fn take_device_responses(&mut self) -> Vec<DeviceResponse> {
        std::mem::take(&mut self.parser.callbacks_mut().pending)
    }

    pub(super) fn feed(&mut self, data: &[u8]) {
        self.parser.process(data);
    }

    pub(super) fn screen(&self) -> &vt100::Screen {
        self.parser.screen()
    }

    pub(super) fn alternate_screen(&self) -> bool {
        self.parser.screen().alternate_screen()
    }

    pub(super) fn application_cursor(&self) -> bool {
        self.parser.screen().application_cursor()
    }

    pub(super) fn scrollback(&self) -> usize {
        self.parser.screen().scrollback()
    }

    pub(super) fn set_scrollback(&mut self, rows: usize) -> bool {
        let previous = self.scrollback();
        self.parser.screen_mut().set_scrollback(rows);
        self.scrollback() != previous
    }

    pub(super) fn resize(&mut self, rows: u16, cols: u16) {
        self.parser
            .screen_mut()
            .set_size(grid_dimension(rows), grid_dimension(cols));
    }
}

#[cfg(test)]
mod tests {
    use super::{DeviceResponse, Emulator};

    fn responses_after_feed(emulator: &mut Emulator, data: &[u8]) -> Vec<DeviceResponse> {
        emulator.feed(data);
        emulator.take_device_responses()
    }

    #[test]
    fn primary_device_attribute_query_is_collected() {
        let mut emulator = Emulator::new(2, 10);
        // fish sends the explicit-zero form; the omitted-parameter form is a
        // request per DEC STD 070 as well.
        emulator.feed(b"\x1b[0c\x1b[c");
        assert_eq!(
            emulator.take_device_responses(),
            vec![
                DeviceResponse::PrimaryAttributes,
                DeviceResponse::PrimaryAttributes,
            ]
        );
        // Collected queries are drained, not repeated.
        assert!(emulator.take_device_responses().is_empty());
    }

    #[test]
    fn primary_device_attribute_reply_is_not_reanswered() {
        let mut emulator = Emulator::new(2, 10);
        // xterm's own DA1 reply carries the `?` intermediate; answering it back
        // would loop replies between two terminals.
        assert!(responses_after_feed(&mut emulator, b"\x1b[?62;1;2c").is_empty());
        assert!(responses_after_feed(&mut emulator, b"\x1b[>0;276;0c").is_empty());
        assert!(responses_after_feed(&mut emulator, b"\x1b[=c").is_empty());
    }

    #[test]
    fn nonzero_primary_device_attribute_parameter_is_not_a_request() {
        let mut emulator = Emulator::new(2, 10);
        assert!(responses_after_feed(&mut emulator, b"\x1b[1c").is_empty());
    }

    #[test]
    fn cursor_position_request_is_answered_from_the_live_screen() {
        let mut emulator = Emulator::new(5, 20);
        emulator.feed(b"\x1b[3;7H");
        assert_eq!(
            responses_after_feed(&mut emulator, b"\x1b[6n"),
            vec![DeviceResponse::CursorPosition { row: 2, col: 6 }]
        );
        assert_eq!(
            DeviceResponse::CursorPosition { row: 2, col: 6 }.escape_sequence(),
            b"\x1b[3;7R"
        );
    }

    #[test]
    fn cursor_position_request_ignores_scrollback_view() {
        let mut emulator = Emulator::new(2, 10);
        emulator.feed(b"one\r\ntwo\r\nthree\r\nfour");
        assert!(emulator.set_scrollback(1));
        assert_eq!(
            responses_after_feed(&mut emulator, b"\x1b[6n"),
            vec![DeviceResponse::CursorPosition { row: 1, col: 4 }]
        );
    }

    #[test]
    fn device_responses_use_ansi_escape_sequences() {
        assert_eq!(
            DeviceResponse::PrimaryAttributes.escape_sequence(),
            b"\x1b[?62;22c"
        );
    }

    #[test]
    fn herdr_theme_queries_are_answered_with_foot_s_defaults() {
        let mut emulator = Emulator::new(2, 10);
        // The startup batch Herdr sends when probing the host terminal.
        emulator.feed(b"\x1b]10;?\x1b\\\x1b]11;?\x1b\\\x1b]12;?\x07");
        assert_eq!(
            emulator.take_device_responses(),
            vec![
                DeviceResponse::DefaultForeground,
                DeviceResponse::DefaultBackground,
                DeviceResponse::CursorColor,
            ]
        );
        assert_eq!(
            DeviceResponse::DefaultBackground.escape_sequence(),
            // OSC replies double each 8-bit channel into 16-bit hex.
            b"\x1b]11;rgb:0000/2b2b/3636\x1b\\"
        );
    }

    #[test]
    fn default_color_queries_accept_bel_terminators() {
        let mut emulator = Emulator::new(2, 10);
        assert_eq!(
            responses_after_feed(&mut emulator, b"\x1b]11;?\x07"),
            vec![DeviceResponse::DefaultBackground]
        );
    }

    #[test]
    fn palette_color_queries_are_answered_per_index() {
        let mut emulator = Emulator::new(2, 10);
        assert_eq!(
            responses_after_feed(&mut emulator, b"\x1b]4;1;?\x1b\\\x1b]4;255;?\x07"),
            vec![
                DeviceResponse::PaletteColor { index: 1 },
                DeviceResponse::PaletteColor { index: 255 },
            ]
        );
        assert_eq!(
            DeviceResponse::PaletteColor { index: 8 }.escape_sequence(),
            b"\x1b]4;8;rgb:6161/6161/6161\x1b\\"
        );
    }

    #[test]
    fn malformed_palette_color_queries_are_ignored() {
        let mut emulator = Emulator::new(2, 10);
        assert!(responses_after_feed(&mut emulator, b"\x1b]4;;?\x07").is_empty());
        assert!(responses_after_feed(&mut emulator, b"\x1b]4;256;?\x07").is_empty());
        assert!(responses_after_feed(&mut emulator, b"\x1b]4;999;?\x07").is_empty());
        assert!(responses_after_feed(&mut emulator, b"\x1b]4;abc;?\x07").is_empty());
        // Set (non-query) forms fall through untouched.
        assert!(responses_after_feed(&mut emulator, b"\x1b]4;1;rgb:10/20/30\x07").is_empty());
    }

    #[test]
    fn color_scheme_queries_report_the_dark_persona() {
        let mut emulator = Emulator::new(2, 10);
        assert_eq!(
            responses_after_feed(&mut emulator, b"\x1b[?996n"),
            vec![DeviceResponse::DarkColorScheme]
        );
        // Mode 996 reports use the DSR-style reply form; 1 is dark.
        assert_eq!(
            DeviceResponse::DarkColorScheme.escape_sequence(),
            b"\x1b[?997;1n"
        );
    }

    #[test]
    fn scrollback_position_changes_on_the_normal_screen() {
        let mut emulator = Emulator::new(2, 10);
        emulator.feed(b"one\r\ntwo\r\nthree\r\nfour");

        assert!(emulator.set_scrollback(1));
        assert_eq!(emulator.scrollback(), 1);
        assert!(emulator.set_scrollback(0));
        assert_eq!(emulator.scrollback(), 0);
        assert!(!emulator.set_scrollback(0));
    }

    #[test]
    fn alternate_screen_mode_is_reported() {
        let mut emulator = Emulator::new(2, 10);

        emulator.feed(b"\x1b[?1049h");
        assert!(emulator.alternate_screen());

        emulator.feed(b"\x1b[?1049l");
        assert!(!emulator.alternate_screen());
    }

    #[test]
    fn application_cursor_mode_is_reported() {
        let mut emulator = Emulator::new(2, 10);

        emulator.feed(b"\x1b[?1h");
        assert!(emulator.application_cursor());

        emulator.feed(b"\x1b[?1l");
        assert!(!emulator.application_cursor());
    }
}
