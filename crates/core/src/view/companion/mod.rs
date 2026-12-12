//! Companion views: the starting view shown while the Companion server comes up,
//! and the running view with its QR code and addresses.

mod running;
mod starting;

pub(crate) use running::CompanionView;
pub(crate) use starting::CompanionStartingView;

use crate::device::{AppContext, DeviceIdentity as _};
use crate::fl;
use crate::font::{NORMAL_STYLE, font_from_style};
use cadmus_api_proto::cadmus::api::shared::v1::Locale;
use cadmus_api_proto::locale_dir;
use std::net::{IpAddr, SocketAddr};

/// URL the QR code encodes: this device's companion page.
///
/// `port` is the port the listener bound. The default HTTP port is left out of
/// the URL. Uses the same locale-dir helper as the public listener, so the
/// view always advertises a page the listener can serve.
pub(crate) fn companion_url(hostname: &str, port: u16, locale: Locale) -> String {
    let authority = if port == 80 {
        format!("{hostname}.local")
    } else {
        format!("{hostname}.local:{port}")
    };
    format!("http://{authority}/{}/companion/", locale_dir(locale))
}

/// Number-based companion page URL for `ip` and the bound `port`, shown next
/// to the name URL. The default HTTP port is left out, and IPv6 hosts are
/// bracketed.
pub(crate) fn companion_ip_url(ip: IpAddr, port: u16, locale: Locale) -> String {
    let authority = if port == 80 {
        match ip {
            IpAddr::V4(_) => ip.to_string(),
            IpAddr::V6(_) => format!("[{ip}]"),
        }
    } else {
        SocketAddr::new(ip, port).to_string()
    };
    format!("http://{authority}/{}/companion/", locale_dir(locale))
}

/// Text shown for a companion page `url`: its scheme and authority, without
/// the page path or a trailing slash.
///
/// The QR code keeps encoding the full `url`; the address lines only need to
/// be short enough to type.
pub(crate) fn address_line(url: &str) -> &str {
    let authority_start = url.find("://").map_or(0, |scheme_end| scheme_end + 3);
    let authority_end = url[authority_start..]
        .find('/')
        .map_or(url.len(), |slash| authority_start + slash);
    &url[..authority_end]
}

/// Size of the Stop Companion button, taken from the normal font: padding is
/// one em and height four x-heights, as the dialog buttons.
struct StopMetrics {
    padding: i32,
    height: i32,
    width: i32,
}

impl StopMetrics {
    /// Vertical space reserved at the bottom: the button plus padding above and below.
    fn zone(&self) -> i32 {
        self.height + 2 * self.padding
    }
}

fn stop_metrics(context: &mut AppContext) -> StopMetrics {
    let dpi = context.device.dpi();
    let label = fl!("companion-view-stop").to_string();
    let font = font_from_style(&mut context.fonts, &NORMAL_STYLE, dpi);
    let padding = font.em() as i32;
    StopMetrics {
        padding,
        height: 4 * font.x_heights.0 as i32,
        width: font.plan(&label, None, None).width + 2 * padding,
    }
}

#[cfg(test)]
mod tests {
    use super::address_line;

    #[test]
    fn address_line_drops_the_page_path() {
        assert_eq!(
            address_line("http://cadmus.local/en/companion/"),
            "http://cadmus.local"
        );
        assert_eq!(
            address_line("http://cadmus.local:8080/en/companion/"),
            "http://cadmus.local:8080"
        );
        assert_eq!(
            address_line("http://[fe80::1]:8080/en/companion/"),
            "http://[fe80::1]:8080"
        );
        assert_eq!(address_line("http://cadmus.local"), "http://cadmus.local");
    }
}
