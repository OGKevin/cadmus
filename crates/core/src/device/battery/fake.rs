//! In-memory battery for emulator and unit tests.
//!
//! [`FakeBattery`] stores capacity and status behind mutexes so
//! [`Battery::capacity`] and [`Battery::status`] take `&self` and work when the
//! instance is wrapped in [`std::sync::Arc`]. Tests adjust capacity and status
//! with [`FakeBattery::set_capacity`] and [`FakeBattery::set_status`] without
//! needing `&mut`.

use super::{Battery, Status};
use anyhow::Error;
use async_trait::async_trait;
use std::sync::Mutex;

/// Configurable single-cell battery for emulator and test devices.
///
/// Defaults to 50% capacity and [`Status::Discharging`]. Share via [`std::sync::Arc`] and
/// read through [`Battery`]; use [`Self::set_capacity`], [`Self::set_status`], and
/// [`Self::set_status_unreadable`] to simulate drain, charging, and read failures in tests.
pub struct FakeBattery {
    capacity: Mutex<f32>,
    status: Mutex<Status>,
    status_unreadable: Mutex<bool>,
}

impl Default for FakeBattery {
    fn default() -> Self {
        Self {
            capacity: Mutex::new(50.0),
            status: Mutex::new(Status::Discharging),
            status_unreadable: Mutex::new(false),
        }
    }
}

impl FakeBattery {
    /// Creates a battery at the default capacity and status.
    pub fn new() -> FakeBattery {
        Self::default()
    }

    /// Sets the reported capacity percent (visible to subsequent shared reads).
    pub fn set_capacity(&self, capacity: f32) {
        *self.capacity.lock().unwrap_or_else(|e| e.into_inner()) = capacity;
    }

    /// Sets the reported charge status (visible to subsequent shared reads).
    pub fn set_status(&self, status: Status) {
        *self.status.lock().unwrap_or_else(|e| e.into_inner()) = status;
    }

    /// Makes [`Battery::status`] fail until this is turned off again.
    pub fn set_status_unreadable(&self, unreadable: bool) {
        *self
            .status_unreadable
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = unreadable;
    }
}

#[async_trait]
impl Battery for FakeBattery {
    async fn capacity(&self) -> Result<Vec<f32>, Error> {
        Ok(vec![
            *self.capacity.lock().unwrap_or_else(|e| e.into_inner()),
        ])
    }

    async fn status(&self) -> Result<Vec<Status>, Error> {
        if *self
            .status_unreadable
            .lock()
            .unwrap_or_else(|e| e.into_inner())
        {
            return Err(anyhow::anyhow!("battery status unreadable"));
        }
        Ok(vec![*self.status.lock().unwrap_or_else(|e| e.into_inner())])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[tokio::test]
    async fn shared_read_returns_default_capacity() {
        let battery = FakeBattery::new();
        assert_eq!(battery.capacity().await.unwrap(), vec![50.0]);
        assert_eq!(battery.status().await.unwrap(), vec![Status::Discharging]);
    }

    #[tokio::test]
    async fn set_capacity_visible_through_shared_read() {
        let battery = FakeBattery::new();
        battery.set_capacity(12.0);
        assert_eq!(battery.capacity().await.unwrap(), vec![12.0]);
    }

    #[tokio::test]
    async fn arc_shared_capacity_read() {
        let battery = Arc::new(FakeBattery::new());
        let cloned = Arc::clone(&battery);
        assert_eq!(cloned.capacity().await.unwrap(), vec![50.0]);
    }

    #[tokio::test]
    async fn set_status_visible_through_shared_read() {
        let battery = FakeBattery::new();
        battery.set_status(Status::Charged);
        assert_eq!(battery.status().await.unwrap(), vec![Status::Charged]);
    }

    #[tokio::test]
    async fn unreadable_status_is_reported_as_error() {
        let battery = FakeBattery::new();
        battery.set_status(Status::Charging);
        battery.set_status_unreadable(true);
        assert!(battery.status().await.is_err());
        battery.set_status_unreadable(false);
        assert_eq!(battery.status().await.unwrap(), vec![Status::Charging]);
    }
}
