// TODO(OGKevin): this shall also be in device and devce/kobo
use super::{Frontlight, LightLevel, LightLevels};
use anyhow::Error;
use nix::ioctl_write_int_bad;
use std::fs::File;
use std::fs::OpenOptions;
use std::os::unix::io::AsRawFd;
use std::sync::Arc;

/// Netronix `CM_FRONT_LIGHT_SET` request on `/dev/ntx_io`.
///
/// No header defines it: it exists only in the Kobo kernel source,
/// `kobolabs/Kobo-Reader` `hw/imx6sll-clara/kernel.tar.bz2`,
/// `arch/arm/mach-imx/imx_ntx_io.c:100` (`#define CM_FRONT_LIGHT_SET 241`).
/// It is listed in the FFI exceptions register
/// (`docs/src/contributing/thirdparty/ffi-bindings.md`).
const NTX_IO_FRONT_LIGHT_SET: libc::c_int = 241;

ioctl_write_int_bad!(write_frontlight_intensity, NTX_IO_FRONT_LIGHT_SET);
cfg_select! {
    test => {


const FRONTLIGHT_INTERFACE: &str = "/dev/null";
    }
    _ => {

const FRONTLIGHT_INTERFACE: &str = "/dev/ntx_io";
    }
}

pub struct StandardFrontlight {
    value: LightLevel,
    interface: Arc<File>,
}

impl StandardFrontlight {
    pub fn new(value: LightLevel) -> Result<StandardFrontlight, Error> {
        let interface = OpenOptions::new().write(true).open(FRONTLIGHT_INTERFACE)?;
        Ok(StandardFrontlight {
            value,
            interface: Arc::new(interface),
        })
    }
}

#[async_trait::async_trait]
impl Frontlight for StandardFrontlight {
    /// # SAFETY
    /// The blocking closure holds an `Arc` to the shared `/dev/ntx_io`
    /// descriptor, so it remains valid until the ioctl returns, even if the
    /// caller stops waiting. The ioctl request code and integer payload match
    /// the kernel frontlight brightness interface expected by
    /// `write_frontlight_intensity`.
    async fn set_intensity(&mut self, value: LightLevel) -> Result<(), Error> {
        let file = Arc::clone(&self.interface);
        crate::runtime::spawn_blocking(move || unsafe {
            write_frontlight_intensity(file.as_raw_fd(), libc::c_int::from(value))
        })
        .await
        .map_err(Error::new)??;
        self.value = value;
        Ok(())
    }

    async fn set_warmth(&mut self, _value: LightLevel) -> Result<(), Error> {
        Ok(())
    }

    fn levels(&self) -> LightLevels {
        LightLevels {
            intensity: self.value,
            warmth: LightLevel::off(),
        }
    }
}
