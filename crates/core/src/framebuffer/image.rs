use super::{Framebuffer, UpdateMode};
use crate::color::{Color, WHITE};
use crate::geom::{Point, Rectangle, lerp};
use anyhow::{Context, Error, format_err};
#[cfg(all(test, target_os = "linux"))]
use std::collections::HashMap;
use std::fs::File;
use std::io::BufReader;
use std::io::Cursor;
use std::path::Path;
#[cfg(all(test, target_os = "linux"))]
use std::sync::{LazyLock, Mutex};

#[cfg(all(test, target_os = "linux"))]
type WaitHook = Box<dyn Fn() -> anyhow::Result<i32> + Send + Sync + 'static>;

/// Hooks are keyed by update token because the map is process-wide and tests
/// run in parallel: a wait must consume only the hook registered for its own
/// update.
#[cfg(all(test, target_os = "linux"))]
static WAIT_HOOKS: LazyLock<Mutex<HashMap<u32, WaitHook>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Installs a one-shot hook for the wait on `token`, letting tests hold that
/// marker while the runtime continues polling other work.
#[cfg(all(test, feature = "kobo", target_os = "linux"))]
pub(crate) fn set_wait_hook_for_test(
    token: u32,
    hook: impl Fn() -> anyhow::Result<i32> + Send + Sync + 'static,
) {
    WAIT_HOOKS
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .insert(token, Box::new(hook));
}

#[derive(Debug, Clone)]
pub struct Pixmap {
    pub width: u32,
    pub height: u32,
    pub samples: usize,
    pub data: Vec<u8>,
    pub(crate) clip: Option<Rectangle>,
}

impl Pixmap {
    pub fn new(width: u32, height: u32, samples: usize) -> Pixmap {
        let len = samples * (width * height) as usize;
        Pixmap {
            width,
            height,
            samples,
            data: vec![WHITE.gray(); len],
            clip: None,
        }
    }

    pub fn try_new(width: u32, height: u32, samples: usize) -> Option<Pixmap> {
        let mut data = Vec::new();
        let len = samples * (width * height) as usize;
        data.try_reserve_exact(len).ok()?;
        data.resize(len, WHITE.gray());
        Some(Pixmap {
            width,
            height,
            samples,
            data,
            clip: None,
        })
    }

    pub fn empty(width: u32, height: u32, samples: usize) -> Pixmap {
        Pixmap {
            width,
            height,
            samples,
            data: Vec::new(),
            clip: None,
        }
    }

    pub fn data(&self) -> &[u8] {
        &self.data
    }

    pub fn data_mut(&mut self) -> &mut [u8] {
        &mut self.data
    }

    pub fn from_png<P: AsRef<Path>>(path: P) -> Result<Pixmap, Error> {
        let file = File::open(path.as_ref())?;
        let decoder = png::Decoder::new(BufReader::new(file));
        let mut reader = decoder.read_info()?;
        let info = reader.info();
        let mut pixmap = Pixmap::new(info.width, info.height, info.color_type.samples());
        reader.next_frame(pixmap.data_mut())?;
        Ok(pixmap)
    }

    /// Decode a PNG-encoded buffer into a pixmap.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(bytes)))]
    pub fn from_png_bytes(bytes: &[u8]) -> Result<Pixmap, Error> {
        let cursor = Cursor::new(bytes);
        let decoder = png::Decoder::new(cursor);
        let mut reader = decoder.read_info()?;
        let info = reader.info();
        let mut pixmap = Pixmap::new(info.width, info.height, info.color_type.samples());
        reader.next_frame(pixmap.data_mut())?;
        Ok(pixmap)
    }

    /// Encode the pixmap as PNG bytes using the current pixel format.
    ///
    /// Returns an error when the pixmap has no pixel data.
    pub fn to_png_bytes(&self) -> Result<Vec<u8>, Error> {
        if self.data.is_empty() {
            return Err(format_err!("nothing to encode"));
        }

        let (width, height) = self.dims();
        let mut buffer = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut buffer, width, height);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.set_color(if self.samples == 3 {
                png::ColorType::Rgb
            } else {
                png::ColorType::Grayscale
            });

            let mut writer = encoder
                .write_header()
                .context("failed to write PNG header")?;
            writer
                .write_image_data(&self.data)
                .context("failed to write PNG data")?;
        }

        Ok(buffer)
    }

    #[inline]
    pub fn get_pixel(&self, x: u32, y: u32) -> Color {
        if self.data.is_empty() {
            return WHITE;
        }
        let addr = self.samples * (y * self.width + x) as usize;
        if self.samples == 1 {
            Color::Gray(self.data[addr])
        } else {
            Color::from_rgb(&self.data[addr..addr + 3])
        }
    }
}

#[async_trait::async_trait(?Send)]
impl Framebuffer for Pixmap {
    fn set_pixel(&mut self, x: u32, y: u32, color: Color) {
        if x >= self.width || y >= self.height {
            return;
        }
        if let Some(clip) = self.clip
            && !clip.includes(Point::new(x as i32, y as i32))
        {
            return;
        }
        if self.data.is_empty() {
            return;
        }
        let addr = self.samples * (y * self.width + x) as usize;
        if self.samples == 1 {
            self.data[addr] = color.gray();
        } else {
            let rgb = color.rgb();
            self.data[addr..addr + 3].copy_from_slice(&rgb);
        }
    }

    fn set_blended_pixel(&mut self, x: u32, y: u32, color: Color, alpha: f32) {
        if alpha >= 1.0 {
            self.set_pixel(x, y, color);
            return;
        }
        if x >= self.width || y >= self.height {
            return;
        }
        if let Some(clip) = self.clip
            && !clip.includes(Point::new(x as i32, y as i32))
        {
            return;
        }
        if self.data.is_empty() {
            return;
        }
        let addr = self.samples * (y * self.width + x) as usize;
        if self.samples == 1 {
            self.data[addr] = lerp(self.data[addr] as f32, color.gray() as f32, alpha) as u8;
        } else {
            let rgb = color.rgb();
            for (i, c) in self.data[addr..addr + 3].iter_mut().enumerate() {
                *c = lerp(*c as f32, rgb[i] as f32, alpha) as u8;
            }
        }
    }

    fn invert_region(&mut self, rect: &Rectangle) {
        if self.data.is_empty() {
            return;
        }
        for y in rect.min.y..rect.max.y {
            for x in rect.min.x..rect.max.x {
                let addr = self.samples * (y * self.width as i32 + x) as usize;
                if self.samples == 1 {
                    self.data[addr] = 255 - self.data[addr];
                } else {
                    for c in self.data[addr..addr + 3].iter_mut() {
                        *c = 255 - *c;
                    }
                }
            }
        }
    }

    fn shift_region(&mut self, rect: &Rectangle, drift: u8) {
        if self.data.is_empty() {
            return;
        }
        for y in rect.min.y..rect.max.y {
            for x in rect.min.x..rect.max.x {
                let addr = self.samples * (y * self.width as i32 + x) as usize;
                if self.samples == 1 {
                    self.data[addr] = self.data[addr].saturating_sub(drift);
                } else {
                    for c in self.data[addr..addr + 3].iter_mut() {
                        *c = c.saturating_sub(drift);
                    }
                }
            }
        }
    }

    fn update(&mut self, _rect: &Rectangle, _mode: UpdateMode) -> Result<u32, Error> {
        Ok(1)
    }

    async fn wait(&self, _token: u32) -> Result<i32, Error> {
        #[cfg(all(test, target_os = "linux"))]
        let hook = WAIT_HOOKS
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .remove(&_token);
        #[cfg(all(test, target_os = "linux"))]
        if let Some(hook) = hook {
            return crate::runtime::spawn_blocking(hook)
                .await
                .map_err(Error::new)?;
        }
        Ok(1)
    }

    fn save(&self, path: &str) -> Result<(), Error> {
        if self.data.is_empty() {
            return Err(format_err!("nothing to save"));
        }
        let (width, height) = self.dims();
        let file =
            File::create(path).with_context(|| format!("can't create output file {}", path))?;
        let mut encoder = png::Encoder::new(file, width, height);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_color(if self.samples == 3 {
            png::ColorType::Rgb
        } else {
            png::ColorType::Grayscale
        });
        let mut writer = encoder
            .write_header()
            .with_context(|| format!("can't write PNG header for {}", path))?;
        writer
            .write_image_data(&self.data)
            .with_context(|| format!("can't write PNG data to {}", path))?;
        Ok(())
    }

    fn set_rotation(&mut self, _n: i8) -> Result<(u32, u32), Error> {
        Ok((self.width, self.height))
    }

    fn set_monochrome(&mut self, _enable: bool) {}

    fn set_dithered(&mut self, _enable: bool) {}

    fn set_inverted(&mut self, _enable: bool) {}

    fn monochrome(&self) -> bool {
        false
    }

    fn dithered(&self) -> bool {
        false
    }

    fn inverted(&self) -> bool {
        false
    }

    fn rotation(&self) -> i8 {
        0
    }

    fn width(&self) -> u32 {
        self.width
    }

    fn height(&self) -> u32 {
        self.height
    }

    fn clip(&self) -> Option<Rectangle> {
        self.clip
    }

    fn set_clip(&mut self, clip: Option<Rectangle>) {
        self.clip = clip;
    }
}

#[cfg(all(test, feature = "kobo", target_os = "linux"))]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn wait_runs_only_the_hook_registered_for_its_token() {
        let ran = Arc::new(AtomicBool::new(false));
        set_wait_hook_for_test(0xA11C_E001, {
            let ran = Arc::clone(&ran);
            move || {
                ran.store(true, Ordering::SeqCst);
                Ok(3)
            }
        });
        let pixmap = Pixmap::new(1, 1, 1);

        assert_eq!(pixmap.wait(0xA11C_E002).await.expect("unhooked wait"), 1);
        assert!(!ran.load(Ordering::SeqCst));

        assert_eq!(pixmap.wait(0xA11C_E001).await.expect("hooked wait"), 3);
        assert!(ran.load(Ordering::SeqCst));
    }
}
