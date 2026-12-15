//! Kobo battery via Linux power-supply sysfs.
//!
//! At construction, [`KoboBattery::new`] picks the first existing path among
//! known SoC fuel-gauge nodes under `/sys/class/power_supply/`
//! (`bd71827_bat`, `mc13892_bat`, then generic `battery`) and records the
//! `capacity` and `status` attribute paths.
//!
//! Each [`Battery`] read opens those files, reads once, and closes them so the
//! type stays [`Send`] + [`Sync`] without holding seekable file descriptors.
//! Capacity is a percent float; status strings map to [`Status`]
//! (`Discharging`, `Charging`, `Not charging` / `Full` → [`Status::Charged`]).
//!
//! When `has_power_cover` is true, an optional SleepCover / cilix auxiliary
//! pack is wired from `/sys/class/misc/cilix` (`cilix_conn`,
//! `cilix_bat_capacity`, `charge_status`). While connected (`cilix_conn == 1`),
//! [`Battery::capacity`] and [`Battery::status`] return `[main, cover]`;
//! otherwise only the main cell.
//!
//! On devices that must not sleep on External power,
//! [`Battery::external_power`] reads `online` from the charger node instead of
//! the battery's `status`. The MTK driver refreshes `status` every ten seconds
//! and one second after a cable change, and a suspend in between leaves it out
//! of date. It also reports `Discharging` with a cable connected while charging
//! is turned off. `online` is updated before the driver announces the cable
//! change, and the driver refuses to suspend until then.

use crate::device::battery::{Battery, Status};
use anyhow::Error;
#[cfg(not(test))]
use anyhow::format_err;
use async_trait::async_trait;
use std::path::{Path, PathBuf};

#[cfg(not(test))]
const BATTERY_INTERFACES: [&str; 3] = [
    "/sys/class/power_supply/bd71827_bat",
    "/sys/class/power_supply/mc13892_bat",
    "/sys/class/power_supply/battery",
];

/// Charger node on MTK Kobos.
#[cfg(not(test))]
const CHARGER_INTERFACE: &str = "/sys/class/power_supply/bd71827_ac";
#[cfg(not(test))]
const POWER_COVER_INTERFACE: &str = "/sys/class/misc/cilix";

#[cfg(not(test))]
const BATTERY_CAPACITY: &str = "capacity";
#[cfg(not(test))]
const BATTERY_STATUS: &str = "status";
#[cfg(not(test))]
const CHARGER_ONLINE: &str = "online";

#[cfg(not(test))]
const POWER_COVER_CAPACITY: &str = "cilix_bat_capacity";
#[cfg(not(test))]
const POWER_COVER_STATUS: &str = "charge_status";
#[cfg(not(test))]
const POWER_COVER_CONNECTED: &str = "cilix_conn";

/// Sysfs paths for the optional cilix / SleepCover battery pack.
struct PowerCover {
    capacity: PathBuf,
    status: PathBuf,
    connected: PathBuf,
}

/// Device battery backend that samples Kobo power-supply sysfs on each read.
///
/// Path discovery runs once in [`Self::new`]; subsequent reads reopen sysfs
/// files so the type is [`Send`] + [`Sync`] and safe to share via [`Arc`].
/// See the [module docs](self) for interface discovery and power-cover behavior.
// TODO: health, technology, time_to_full_now, time_to_empty_now
pub struct KoboBattery {
    capacity: PathBuf,
    status: PathBuf,
    power_cover: Option<PowerCover>,
    charger_online: Option<PathBuf>,
}

impl KoboBattery {
    /// Discovers the onboard fuel-gauge sysfs node and optional cilix paths.
    ///
    /// When `has_power_cover` is true, auxiliary SleepCover sysfs nodes are
    /// recorded; capacity and status reads include a second element only while
    /// the cover reports connected (`cilix_conn == 1`).
    ///
    /// When `reads_charger` is true, External power is read from the charger
    /// node. Other devices infer it from the battery status, because their
    /// charger nodes have not been checked.
    ///
    /// In unit tests, returns stub `/dev/null` paths so construction succeeds
    /// without hardware.
    pub fn new(has_power_cover: bool, reads_charger: bool) -> Result<KoboBattery, Error> {
        cfg_select! {
            test => {
                let _ = (has_power_cover, reads_charger);
                Ok(KoboBattery {
                    capacity: PathBuf::from("/dev/null"),
                    status: PathBuf::from("/dev/null"),
                    power_cover: None,
                    charger_online: None,
                })
            }
            _ => {
                let base = Path::new(
                    BATTERY_INTERFACES
                        .iter()
                        .find(|bi| Path::new(bi).exists())
                        .ok_or_else(|| format_err!("battery path missing"))?,
                );
                let capacity = base.join(BATTERY_CAPACITY);
                let status = base.join(BATTERY_STATUS);
                let power_cover = if has_power_cover {
                    let base = Path::new(POWER_COVER_INTERFACE);
                    Some(PowerCover {
                        capacity: base.join(POWER_COVER_CAPACITY),
                        status: base.join(POWER_COVER_STATUS),
                        connected: base.join(POWER_COVER_CONNECTED),
                    })
                } else {
                    None
                };
                let charger_online = if reads_charger {
                    let charger = Path::new(CHARGER_INTERFACE);
                    if charger.exists() {
                        Some(charger.join(CHARGER_ONLINE))
                    } else {
                        tracing::warn!(
                            "charger node missing, inferring External power from the battery status"
                        );
                        None
                    }
                } else {
                    None
                };
                Ok(KoboBattery {
                    capacity,
                    status,
                    power_cover,
                    charger_online,
                })
            }
        }
    }
}

async fn read_sysfs(path: &Path) -> Result<String, Error> {
    Ok(tokio::fs::read_to_string(path).await?)
}

impl KoboBattery {
    async fn is_power_cover_connected(&self) -> Result<bool, Error> {
        let Some(power_cover) = self.power_cover.as_ref() else {
            return Ok(false);
        };
        let buf = read_sysfs(&power_cover.connected).await?;
        Ok(buf.trim_end().parse::<u8>().is_ok_and(|v| v == 1))
    }
}

#[async_trait]
impl Battery for KoboBattery {
    async fn capacity(&self) -> Result<Vec<f32>, Error> {
        let buf = read_sysfs(&self.capacity).await?;
        let capacity = buf.trim_end().parse::<f32>().unwrap_or(0.0);
        if matches!(self.is_power_cover_connected().await, Ok(true)) {
            let aux = match self.power_cover.as_ref() {
                Some(power_cover) => read_sysfs(&power_cover.capacity)
                    .await
                    .ok()
                    .map(|buf| buf.trim_end().parse::<f32>().unwrap_or(0.0))
                    .unwrap_or(0.0),
                None => 0.0,
            };
            Ok(vec![capacity, aux])
        } else {
            Ok(vec![capacity])
        }
    }

    async fn status(&self) -> Result<Vec<Status>, Error> {
        let buf = read_sysfs(&self.status).await?;
        let status = match buf.trim_end() {
            "Discharging" => Status::Discharging,
            "Charging" => Status::Charging,
            "Not charging" | "Full" => Status::Charged,
            _ => Status::Unknown,
        };
        if matches!(self.is_power_cover_connected().await, Ok(true)) {
            let aux_status = match self.power_cover.as_ref() {
                Some(power_cover) => read_sysfs(&power_cover.status)
                    .await
                    .ok()
                    .map(|buf| match buf.trim_end().parse::<i8>() {
                        Ok(0) => Status::Discharging,
                        Ok(2) => Status::Charging,
                        Ok(3) => Status::Charged,
                        _ => Status::Unknown,
                    })
                    .unwrap_or(Status::Unknown),
                None => Status::Unknown,
            };
            Ok(vec![status, aux_status])
        } else {
            Ok(vec![status])
        }
    }

    async fn external_power(&self) -> Result<Option<bool>, Error> {
        let Some(charger_online) = self.charger_online.as_ref() else {
            let statuses = self.status().await?;
            return Ok(statuses.first().and_then(|status| status.external_power()));
        };
        let online = read_sysfs(charger_online).await?;
        Ok(online.trim_end().parse::<u8>().ok().map(|kind| kind != 0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn battery_with(dir: &Path, status: &str, online: Option<&str>) -> KoboBattery {
        let status_path = dir.join("status");
        std::fs::write(&status_path, status).expect("write status");
        let charger_online = online.map(|online| {
            let path = dir.join("online");
            std::fs::write(&path, online).expect("write online");
            path
        });
        KoboBattery {
            capacity: dir.join("capacity"),
            status: status_path,
            power_cover: None,
            charger_online,
        }
    }

    #[tokio::test]
    async fn charger_online_wins_over_battery_status() {
        let dir = tempfile::tempdir().expect("temp dir");
        for (status, online, expected) in [
            ("Charging\n", "0\n", Some(false)),
            ("Discharging\n", "1\n", Some(true)),
            ("Discharging\n", "2\n", Some(true)),
            ("Charging\n", "\n", None),
        ] {
            let battery = battery_with(dir.path(), status, Some(online));
            assert_eq!(
                battery.external_power().await.expect("readable charger"),
                expected,
                "status {status:?}, online {online:?}"
            );
        }
    }

    #[tokio::test]
    async fn battery_status_is_used_without_a_charger_node() {
        let dir = tempfile::tempdir().expect("temp dir");
        for (status, expected) in [
            ("Charging\n", Some(true)),
            ("Not charging\n", Some(true)),
            ("Discharging\n", Some(false)),
            ("Unknown\n", None),
        ] {
            let battery = battery_with(dir.path(), status, None);
            assert_eq!(
                battery.external_power().await.expect("readable status"),
                expected,
                "status {status:?}"
            );
        }
    }
}
