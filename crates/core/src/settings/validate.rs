use std::time::Duration;

use super::MAX_TIMEOUT_SECONDS;
use crate::chrono::Duration as ChronoDuration;
use crate::frontlight::LightLevel;
use crate::geolocation::Coordinates;
use crate::network_address::NetworkAddress;

fn chrono_timeout(seconds: f32) -> Option<ChronoDuration> {
    if !(0.0..=MAX_TIMEOUT_SECONDS).contains(&seconds) {
        return None;
    }
    ChronoDuration::from_std(Duration::try_from_secs_f32(seconds).ok()?).ok()
}

pub(crate) fn auto_suspend_minutes(minutes: f32) -> Result<f32, &'static str> {
    chrono_timeout(minutes * 60.0)
        .map(|_| minutes)
        .ok_or("value out of range")
}

pub(crate) fn auto_power_off_days(days: f32) -> Result<f32, &'static str> {
    chrono_timeout(days * 86_400.0)
        .map(|_| days)
        .ok_or("value out of range")
}

pub(crate) fn autosleep_grace_seconds(seconds: f32) -> Result<f32, &'static str> {
    if seconds.is_finite() && (0.0..=MAX_TIMEOUT_SECONDS).contains(&seconds) {
        Ok(seconds)
    } else {
        Err("value out of range")
    }
}

pub(crate) fn wifi_idle_timeout_minutes(minutes: f32) -> Result<f32, &'static str> {
    if minutes.is_finite() && minutes >= 0.0 && Duration::try_from_secs_f32(minutes * 60.0).is_ok()
    {
        Ok(minutes)
    } else {
        Err("value out of range")
    }
}

pub(crate) fn night_brightness(value: f32) -> Result<LightLevel, &'static str> {
    if (0.0..=100.0).contains(&value) {
        Ok(LightLevel::from(value))
    } else {
        Err("value out of range")
    }
}

pub(crate) fn coordinates(latitude: f64, longitude: f64) -> Result<Coordinates, &'static str> {
    Coordinates::new(latitude, longitude).map_err(|_| "expected latitude, longitude")
}

pub(crate) fn network_address(text: &str) -> Result<NetworkAddress, &'static str> {
    text.trim()
        .parse()
        .map_err(|_| "expected a hostname or IP address")
}

pub(crate) fn ntp_server(text: &str) -> Result<NetworkAddress, &'static str> {
    if text.trim().is_empty() {
        Ok(NetworkAddress::ntp_cloudflare())
    } else {
        network_address(text)
    }
}

pub(crate) fn endpoint(text: &str) -> Option<String> {
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_suspend_rejects_unrepresentable_durations() {
        assert!(auto_suspend_minutes(f32::NAN).is_err());
        assert!(auto_suspend_minutes(-1.0).is_err());
        assert!(auto_suspend_minutes(1e30).is_err());
        assert_eq!(auto_suspend_minutes(2.5), Ok(2.5));
    }

    #[test]
    fn autosleep_grace_rejects_negative_and_out_of_range() {
        assert_eq!(autosleep_grace_seconds(0.0), Ok(0.0));
        assert!(autosleep_grace_seconds(-1.0).is_err());
        assert!(autosleep_grace_seconds(MAX_TIMEOUT_SECONDS * 2.0).is_err());
        assert!(autosleep_grace_seconds(f32::NAN).is_err());
    }

    #[test]
    fn night_brightness_rejects_out_of_range() {
        assert!(night_brightness(101.0).is_err());
        assert!(night_brightness(-0.5).is_err());
        assert!(night_brightness(f32::NAN).is_err());
        assert!(night_brightness(50.0).is_ok());
    }

    #[test]
    fn ntp_server_defaults_when_empty() {
        assert!(ntp_server("   ").is_ok());
        assert!(ntp_server("not a host!").is_err());
    }

    #[test]
    fn endpoint_trims_and_clears_empty() {
        assert_eq!(endpoint("  http://x  "), Some("http://x".to_string()));
        assert_eq!(endpoint("   "), None);
    }
}
