mod image;
#[cfg(any(feature = "kobo", all(docsrs, target_os = "linux")))]
mod ion_sys;
#[cfg(any(feature = "kobo", all(docsrs, target_os = "linux")))]
mod kobo1;
#[cfg(any(feature = "kobo", all(docsrs, target_os = "linux")))]
mod kobo2;
#[cfg(any(feature = "kobo", all(docsrs, target_os = "linux")))]
mod linuxfb_sys;
#[cfg(any(feature = "kobo", all(docsrs, target_os = "linux")))]
mod mxcfb_sys;
#[cfg(all(
    feature = "bench",
    any(feature = "kobo", all(docsrs, target_os = "linux"))
))]
pub use mxcfb_sys::{
    HWTCON_FLAG_CFA_SKIP, HWTCON_FLAG_FORCE_A2_OUTPUT, HWTCON_FLAG_USE_DITHERING_Y8_Y1_B,
    HWTCON_FLAG_USE_DITHERING_Y8_Y1_Q, HWTCON_FLAG_USE_DITHERING_Y8_Y1_S,
    HWTCON_FLAG_USE_DITHERING_Y8_Y4_B, HWTCON_FLAG_USE_DITHERING_Y8_Y4_Q,
    HWTCON_FLAG_USE_DITHERING_Y8_Y4_S, HWTCON_WAVEFORM_MODE_A2, HWTCON_WAVEFORM_MODE_DU,
    HWTCON_WAVEFORM_MODE_GC16, HWTCON_WAVEFORM_MODE_GL16,
};
#[cfg(any(feature = "kobo", all(docsrs, target_os = "linux")))]
mod sunxi_sys;
mod transform;

cfg_select! {
    feature = "bench" => { pub use crate::color::{BLACK, Color, WHITE}; }
    _ => { use crate::color::{BLACK, Color, WHITE}; }
}
use crate::geom::{BorderSpec, ColorSource, CornerSpec, Vec2};
use crate::geom::{Point, Rectangle, lerp, nearest_segment_point, surface_area};
use anyhow::Error;

pub use self::image::Pixmap;
#[cfg(all(test, feature = "kobo", target_os = "linux"))]
pub(crate) use self::image::set_wait_hook_for_test;
#[cfg(any(feature = "kobo", all(docsrs, target_os = "linux")))]
pub use self::kobo1::KoboFramebuffer1;
#[cfg(any(feature = "kobo", all(docsrs, target_os = "linux")))]
pub use self::kobo2::KoboFramebuffer2;

#[derive(Debug, Copy, Clone)]
pub struct Display {
    pub dims: (u32, u32),
    pub rotation: i8,
}

#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash)]
pub enum UpdateMode {
    Gui,
    Partial,
    Full,
    Fast,
    FastMono,
}

fn clipped_rect(rect: &Rectangle, clip: Option<Rectangle>) -> Option<Rectangle> {
    match clip {
        Some(clip) => rect.intersection(&clip),
        None => (!rect.is_empty()).then_some(*rect),
    }
}

/// Whether drawing at a pixel is suppressed because it lies outside `clip`.
#[inline]
pub(crate) fn is_clipped(clip: Option<Rectangle>, x: u32, y: u32) -> bool {
    clip.is_some_and(|clip| !clip.includes(Point::new(x as i32, y as i32)))
}

/// Where the `frame` part of a pixmap lands when its corner is drawn at `pt`.
fn framed_dest(frame: &Rectangle, pt: Point) -> Rectangle {
    Rectangle::new(
        pt,
        Point::new(
            pt.x + frame.max.x - frame.min.x,
            pt.y + frame.max.y - frame.min.y,
        ),
    )
}

/// Drawing and e-ink update surface.
///
/// Uses `#[async_trait(?Send)]` because `wait` borrows `&self`. Kobo
/// framebuffers are `Send` but not `Sync`: they hold raw memory-mapped pointers,
/// so the future returned by `wait` cannot be sent between threads.
#[async_trait::async_trait(?Send)]
pub trait Framebuffer {
    fn set_pixel(&mut self, x: u32, y: u32, color: Color);
    fn set_blended_pixel(&mut self, x: u32, y: u32, color: Color, alpha: f32);
    fn invert_region(&mut self, rect: &Rectangle);
    fn shift_region(&mut self, rect: &Rectangle, drift: u8);
    fn update(&mut self, rect: &Rectangle, mode: UpdateMode) -> Result<u32, Error>;
    async fn wait(&self, token: u32) -> Result<i32, Error>;

    /// Submits an update with explicit waveform, dither mode and driver flags.
    ///
    /// Benchmark-only hook. Drivers without raw submission report it as unsupported.
    ///
    /// `dither` accepts `0` for no dithering, or one of the MediaTek Y8 values
    /// `HWTCON_FLAG_USE_DITHERING_Y8_Y4_S`,
    /// `HWTCON_FLAG_USE_DITHERING_Y8_Y1_S`, `HWTCON_FLAG_USE_DITHERING_Y8_Y4_Q`,
    /// `HWTCON_FLAG_USE_DITHERING_Y8_Y1_Q`, `HWTCON_FLAG_USE_DITHERING_Y8_Y4_B`
    /// and `HWTCON_FLAG_USE_DITHERING_Y8_Y1_B`. The `_S` variants apply
    /// Floyd-Steinberg-like error diffusion, `_Q` quantizes without error
    /// diffusion, and `_B` uses Bayer (ordered) dithering. The values come from
    /// FBInk's `eink/mtk-kobo.h`, mirrored from MediaTek's
    /// `hwtcon_ioctl_cmd.h`.
    #[cfg(feature = "bench")]
    fn send_update_raw(
        &mut self,
        _rect: &Rectangle,
        _waveform: u32,
        _dither: u32,
        _flags: u32,
    ) -> Result<u32, Error> {
        Err(anyhow::anyhow!("raw framebuffer updates are not supported"))
    }

    /// Waits until the driver has accepted an update submitted with `send_update_raw`.
    ///
    /// Benchmark-only hook. Drivers without submission tracking report it as unsupported.
    #[cfg(feature = "bench")]
    async fn wait_for_submission(&self, _token: u32) -> Result<(), Error> {
        Err(anyhow::anyhow!(
            "update submission tracking is not supported"
        ))
    }

    /// Returns the framebuffer's configured bits per pixel.
    ///
    /// Benchmark-only hook. Drivers that do not expose it return zero.
    #[cfg(feature = "bench")]
    fn bits_per_pixel(&self) -> u32 {
        0
    }

    fn save(&self, path: &str) -> Result<(), Error>;
    fn set_rotation(&mut self, n: i8) -> Result<(u32, u32), Error>;
    fn set_monochrome(&mut self, enable: bool);
    fn set_dithered(&mut self, enable: bool);
    fn set_inverted(&mut self, enable: bool);
    fn monochrome(&self) -> bool;
    fn dithered(&self) -> bool;
    fn inverted(&self) -> bool;
    fn width(&self) -> u32;
    fn height(&self) -> u32;

    /// The rectangle drawing is currently clipped to, if any.
    ///
    /// Clipping keeps a partial repaint, such as dragging one slider, from
    /// touching pixels outside the dirty rectangle. Ancestor components that
    /// overlap the dirty rectangle draw their whole shape, including a panel
    /// border; without a clip they would repaint the whole panel on every
    /// drag event and overwrite framebuffer memory that is never sent to the
    /// screen.
    fn clip(&self) -> Option<Rectangle>;

    /// Sets the drawing clip. `None` draws unclipped.
    ///
    /// [`LegacyAdapter`](crate::view::component::LegacyAdapter)'s
    /// [`View::render`](crate::view::View::render) sets this to the dirty
    /// rectangle while rendering the component tree and restores the previous
    /// clip afterwards.
    fn set_clip(&mut self, clip: Option<Rectangle>);

    fn toggle_inverted(&mut self) {
        self.set_inverted(!self.inverted());
    }

    fn toggle_monochrome(&mut self) {
        self.set_monochrome(!self.monochrome());
    }

    fn toggle_dithered(&mut self) {
        self.set_dithered(!self.dithered());
    }

    fn rotation(&self) -> i8;

    fn refresh_from_kernel(&mut self) {
        let _ = self;
    }

    fn dims(&self) -> (u32, u32) {
        (self.width(), self.height())
    }

    fn rect(&self) -> Rectangle {
        let (width, height) = self.dims();
        rect![0, 0, width as i32, height as i32]
    }

    fn clear(&mut self, color: Color) {
        let rect = self.rect();
        self.draw_rectangle(&rect, color);
    }

    fn draw_rectangle(&mut self, rect: &Rectangle, color: Color) {
        let Some(rect) = clipped_rect(rect, self.clip()) else {
            return;
        };
        for y in rect.min.y..rect.max.y {
            for x in rect.min.x..rect.max.x {
                self.set_pixel(x as u32, y as u32, color);
            }
        }
    }

    fn draw_blended_rectangle(&mut self, rect: &Rectangle, color: Color, alpha: f32) {
        let Some(rect) = clipped_rect(rect, self.clip()) else {
            return;
        };
        for y in rect.min.y..rect.max.y {
            for x in rect.min.x..rect.max.x {
                self.set_blended_pixel(x as u32, y as u32, color, alpha);
            }
        }
    }

    fn draw_rectangle_outline(&mut self, rect: &Rectangle, border: &BorderSpec) {
        let BorderSpec {
            thickness: border_thickness,
            color: border_color,
        } = *border;
        self.draw_rectangle(
            &rect![
                rect.min.x,
                rect.min.y,
                rect.max.x - border_thickness as i32,
                rect.min.y + border_thickness as i32
            ],
            border_color,
        );
        self.draw_rectangle(
            &rect![
                rect.max.x - border_thickness as i32,
                rect.min.y,
                rect.max.x,
                rect.max.y - border_thickness as i32
            ],
            border_color,
        );
        self.draw_rectangle(
            &rect![
                rect.min.x + border_thickness as i32,
                rect.max.y - border_thickness as i32,
                rect.max.x,
                rect.max.y
            ],
            border_color,
        );
        self.draw_rectangle(
            &rect![
                rect.min.x,
                rect.min.y + border_thickness as i32,
                rect.min.x + border_thickness as i32,
                rect.max.y
            ],
            border_color,
        );
    }

    fn draw_pixmap(&mut self, pixmap: &Pixmap, pt: Point) {
        let dest = rect![
            pt.x,
            pt.y,
            pt.x + pixmap.width as i32,
            pt.y + pixmap.height as i32
        ];
        let Some(dest) = clipped_rect(&dest, self.clip()) else {
            return;
        };
        for y in dest.min.y..dest.max.y {
            let source_y = (y - pt.y) as u32;
            for x in dest.min.x..dest.max.x {
                let source_x = (x - pt.x) as u32;
                let color = pixmap.get_pixel(source_x, source_y);
                self.set_pixel(x as u32, y as u32, color);
            }
        }
    }

    fn draw_framed_pixmap(&mut self, pixmap: &Pixmap, rect: &Rectangle, pt: Point) {
        let Some(dest) = clipped_rect(&framed_dest(rect, pt), self.clip()) else {
            return;
        };
        for y in dest.min.y..dest.max.y {
            let source_y = (y - pt.y + rect.min.y) as u32;
            for x in dest.min.x..dest.max.x {
                let source_x = (x - pt.x + rect.min.x) as u32;
                let color = pixmap.get_pixel(source_x, source_y);
                self.set_pixel(x as u32, y as u32, color);
            }
        }
    }

    fn draw_framed_pixmap_contrast(
        &mut self,
        pixmap: &Pixmap,
        rect: &Rectangle,
        pt: Point,
        exponent: f32,
        gray: f32,
    ) {
        if (exponent - 1.0).abs() < f32::EPSILON {
            self.draw_framed_pixmap(pixmap, rect, pt);
            return;
        }
        let Some(dest) = clipped_rect(&framed_dest(rect, pt), self.clip()) else {
            return;
        };
        let rem_gray = 255.0 - gray;
        let inv_exponent = 1.0 / exponent;
        for y in dest.min.y..dest.max.y {
            let source_y = (y - pt.y + rect.min.y) as u32;
            for x in dest.min.x..dest.max.x {
                let source_x = (x - pt.x + rect.min.x) as u32;
                let raw_color = pixmap.get_pixel(source_x, source_y);
                let color = raw_color.apply(|comp| {
                    let c = comp as f32;
                    if c < gray {
                        (gray * (c / gray).powf(exponent)) as u8
                    } else if c > gray {
                        (gray + rem_gray * ((c - gray) / rem_gray).powf(inv_exponent)) as u8
                    } else {
                        gray as u8
                    }
                });
                self.set_pixel(x as u32, y as u32, color);
            }
        }
    }

    fn draw_framed_pixmap_halftone(&mut self, pixmap: &Pixmap, rect: &Rectangle, pt: Point) {
        let Some(dest) = clipped_rect(&framed_dest(rect, pt), self.clip()) else {
            return;
        };
        for y in dest.min.y..dest.max.y {
            let source_y = (y - pt.y + rect.min.y) as u32;
            for x in dest.min.x..dest.max.x {
                let source_x = (x - pt.x + rect.min.x) as u32;
                let source_color = pixmap.get_pixel(source_x, source_y);
                let color = if source_color == BLACK {
                    BLACK
                } else if source_color == WHITE {
                    WHITE
                } else {
                    transform::transform_dither_g2(source_x, source_y, source_color)
                };
                self.set_pixel(x as u32, y as u32, color);
            }
        }
    }

    fn draw_blended_pixmap(&mut self, pixmap: &Pixmap, pt: Point, color: Color) {
        let dest = rect![
            pt.x,
            pt.y,
            pt.x + pixmap.width as i32,
            pt.y + pixmap.height as i32
        ];
        let Some(dest) = clipped_rect(&dest, self.clip()) else {
            return;
        };
        for y in dest.min.y..dest.max.y {
            let source_y = (y - pt.y) as u32;
            for x in dest.min.x..dest.max.x {
                let source_x = (x - pt.x) as u32;
                let alpha = (255.0 - pixmap.get_pixel(source_x, source_y).gray() as f32) / 255.0;
                self.set_blended_pixel(x as u32, y as u32, color, alpha);
            }
        }
    }

    fn draw_rounded_rectangle(&mut self, rect: &Rectangle, corners: &CornerSpec, color: Color) {
        let (nw, ne, se, sw) = match *corners {
            CornerSpec::Uniform(v) => (v, v, v, v),
            CornerSpec::North(v) => (v, v, 0, 0),
            CornerSpec::East(v) => (0, v, v, 0),
            CornerSpec::South(v) => (0, 0, v, v),
            CornerSpec::West(v) => (v, 0, 0, v),
            CornerSpec::Detailed {
                north_west,
                north_east,
                south_east,
                south_west,
            } => (north_west, north_east, south_east, south_west),
        };
        let nw_c = rect.min + nw;
        let ne_c = pt!(rect.max.x - ne, rect.min.y + ne);
        let se_c = rect.max - se;
        let sw_c = pt!(rect.min.x + sw, rect.max.y - sw);
        let Some(bounds) = clipped_rect(rect, self.clip()) else {
            return;
        };
        for y in bounds.min.y..bounds.max.y {
            for x in bounds.min.x..bounds.max.x {
                let mut alpha = 1.0;
                let mut pole = None;
                if x < nw_c.x && y < nw_c.y {
                    pole = Some((nw_c, nw));
                } else if x >= ne_c.x && y < ne_c.y {
                    pole = Some((ne_c, ne));
                } else if x >= se_c.x && y >= se_c.y {
                    pole = Some((se_c, se));
                } else if x < sw_c.x && y >= sw_c.y {
                    pole = Some((sw_c, sw));
                }
                if let Some((center, radius)) = pole {
                    let v = vec2!((x - center.x) as f32, (y - center.y) as f32) + 0.5;
                    let angle = v.angle();
                    let dist = v.length() - radius as f32;
                    alpha = surface_area(dist, angle);
                }
                self.set_blended_pixel(x as u32, y as u32, color, alpha);
            }
        }
    }

    fn draw_rounded_rectangle_with_border(
        &mut self,
        rect: &Rectangle,
        corners: &CornerSpec,
        border: &BorderSpec,
        color: &dyn ColorSource,
    ) {
        let (nw, ne, se, sw) = match *corners {
            CornerSpec::Uniform(v) => (v, v, v, v),
            CornerSpec::North(v) => (v, v, 0, 0),
            CornerSpec::East(v) => (0, v, v, 0),
            CornerSpec::South(v) => (0, 0, v, v),
            CornerSpec::West(v) => (v, 0, 0, v),
            CornerSpec::Detailed {
                north_west,
                north_east,
                south_east,
                south_west,
            } => (north_west, north_east, south_east, south_west),
        };

        let BorderSpec {
            thickness: border_thickness,
            color: border_color,
        } = *border;
        let nw_c = rect.min + nw;
        let ne_c = pt!(rect.max.x - ne, rect.min.y + ne);
        let se_c = rect.max - se;
        let sw_c = pt!(rect.min.x + sw, rect.max.y - sw);
        let Some(bounds) = clipped_rect(rect, self.clip()) else {
            return;
        };

        for y in bounds.min.y..bounds.max.y {
            for x in bounds.min.x..bounds.max.x {
                let mut alpha = 1.0;
                let mut pole = None;
                let mut color = color.color(x, y);
                if x < nw_c.x && y < nw_c.y {
                    pole = Some((nw_c, nw));
                } else if x >= ne_c.x && y < ne_c.y {
                    pole = Some((ne_c, ne));
                } else if x >= se_c.x && y >= se_c.y {
                    pole = Some((se_c, se));
                } else if x < sw_c.x && y >= sw_c.y {
                    pole = Some((sw_c, sw));
                }
                if let Some((center, radius)) = pole {
                    let small_radius = radius - border_thickness as i32;
                    let mid_radius = 0.5 * (radius as f32 + small_radius as f32);
                    let v = vec2!((x - center.x) as f32, (y - center.y) as f32) + 0.5;
                    let angle = v.angle();
                    let dist = v.length();
                    if dist < mid_radius {
                        let delta_dist = small_radius as f32 - dist;
                        alpha = surface_area(delta_dist, angle);
                        color = color.lerp(border_color, alpha);
                        alpha = 1.0;
                    } else {
                        let delta_dist = dist - radius as f32;
                        color = border_color;
                        alpha = surface_area(delta_dist, angle);
                    }
                } else if x < rect.min.x + border_thickness as i32
                    || x >= rect.max.x - border_thickness as i32
                    || y < rect.min.y + border_thickness as i32
                    || y >= rect.max.y - border_thickness as i32
                {
                    color = border_color;
                }
                self.set_blended_pixel(x as u32, y as u32, color, alpha);
            }
        }
    }

    fn draw_triangle(&mut self, triangle: &[Point], color: Color) {
        let mut x_min = i32::MAX;
        let mut x_max = i32::MIN;
        let mut y_min = i32::MAX;
        let mut y_max = i32::MIN;

        for p in triangle.iter() {
            if p.x < x_min {
                x_min = p.x;
            }
            if p.x > x_max {
                x_max = p.x;
            }
            if p.y < y_min {
                y_min = p.y;
            }
            if p.y > y_max {
                y_max = p.y;
            }
        }

        x_max += 1;
        y_max += 1;
        let Some(bounds) = clipped_rect(&rect![x_min, y_min, x_max, y_max], self.clip()) else {
            return;
        };

        let mut a: Vec2 = triangle[0].into();
        let mut b: Vec2 = triangle[1].into();
        let mut c: Vec2 = triangle[2].into();

        a += 0.5;
        b += 0.5;
        c += 0.5;

        let ab = b - a;
        let ac = c - a;
        let bc = c - b;

        for y in bounds.min.y..bounds.max.y {
            for x in bounds.min.x..bounds.max.x {
                let p = vec2!(x as f32 + 0.5, y as f32 + 0.5);
                let ap = p - a;
                let bp = p - b;

                let s_ab = ab.cross(ap).is_sign_positive();
                let inside = ac.cross(ap).is_sign_positive() != s_ab
                    && bc.cross(bp).is_sign_positive() == s_ab;

                let mut dmin = f32::MAX;
                let mut nearest = None;

                for &(u, v) in &[(a, b), (b, c), (a, c)] {
                    let (n, _) = nearest_segment_point(p, u, v);
                    let d = (n - p).length();
                    if d < dmin {
                        dmin = d;
                        nearest = Some(n);
                    }
                }

                if let Some(n) = nearest {
                    let angle = (n - p).angle();
                    let delta_dist = if inside { -dmin } else { dmin };
                    let alpha = surface_area(delta_dist, angle);
                    self.set_blended_pixel(x as u32, y as u32, color, alpha);
                }
            }
        }
    }

    fn draw_disk(&mut self, center: Point, radius: i32, color: Color) {
        let rect = Rectangle::from_disk(center, radius);
        let Some(rect) = clipped_rect(&rect, self.clip()) else {
            return;
        };

        for y in rect.min.y..rect.max.y {
            for x in rect.min.x..rect.max.x {
                let v = vec2!((x - center.x) as f32, (y - center.y) as f32) + 0.5;
                let angle = v.angle();
                let delta_dist = v.length() - radius as f32;
                let alpha = surface_area(delta_dist, angle);
                self.set_blended_pixel(x as u32, y as u32, color, alpha);
            }
        }
    }

    fn draw_segment(
        &mut self,
        start: Point,
        end: Point,
        start_radius: f32,
        end_radius: f32,
        color: Color,
    ) {
        let rect = Rectangle::from_segment(
            start,
            end,
            start_radius.ceil() as i32,
            end_radius.ceil() as i32,
        );
        let Some(rect) = clipped_rect(&rect, self.clip()) else {
            return;
        };
        let a = vec2!(start.x as f32, start.y as f32) + 0.5;
        let b = vec2!(end.x as f32, end.y as f32) + 0.5;

        for y in rect.min.y..rect.max.y {
            for x in rect.min.x..rect.max.x {
                let p = vec2!(x as f32, y as f32) + 0.5;
                let (n, t) = nearest_segment_point(p, a, b);
                let radius = lerp(start_radius, end_radius, t);
                if (n - p).length() <= radius {
                    self.set_pixel(x as u32, y as u32, color);
                }
            }
        }
    }
}

#[async_trait::async_trait(?Send)]
impl<T: Framebuffer + ?Sized> Framebuffer for Box<T> {
    fn set_pixel(&mut self, x: u32, y: u32, color: Color) {
        (**self).set_pixel(x, y, color);
    }
    fn set_blended_pixel(&mut self, x: u32, y: u32, color: Color, alpha: f32) {
        (**self).set_blended_pixel(x, y, color, alpha);
    }
    fn invert_region(&mut self, rect: &Rectangle) {
        (**self).invert_region(rect);
    }
    fn shift_region(&mut self, rect: &Rectangle, drift: u8) {
        (**self).shift_region(rect, drift);
    }
    fn update(&mut self, rect: &Rectangle, mode: UpdateMode) -> Result<u32, Error> {
        (**self).update(rect, mode)
    }
    async fn wait(&self, token: u32) -> Result<i32, Error> {
        (**self).wait(token).await
    }
    #[cfg(feature = "bench")]
    fn send_update_raw(
        &mut self,
        rect: &Rectangle,
        waveform: u32,
        dither: u32,
        flags: u32,
    ) -> Result<u32, Error> {
        (**self).send_update_raw(rect, waveform, dither, flags)
    }
    #[cfg(feature = "bench")]
    async fn wait_for_submission(&self, token: u32) -> Result<(), Error> {
        (**self).wait_for_submission(token).await
    }
    #[cfg(feature = "bench")]
    fn bits_per_pixel(&self) -> u32 {
        (**self).bits_per_pixel()
    }
    fn save(&self, path: &str) -> Result<(), Error> {
        (**self).save(path)
    }
    fn set_rotation(&mut self, n: i8) -> Result<(u32, u32), Error> {
        (**self).set_rotation(n)
    }
    fn set_monochrome(&mut self, enable: bool) {
        (**self).set_monochrome(enable);
    }
    fn set_dithered(&mut self, enable: bool) {
        (**self).set_dithered(enable);
    }
    fn set_inverted(&mut self, enable: bool) {
        (**self).set_inverted(enable);
    }
    fn monochrome(&self) -> bool {
        (**self).monochrome()
    }
    fn dithered(&self) -> bool {
        (**self).dithered()
    }
    fn inverted(&self) -> bool {
        (**self).inverted()
    }
    fn rotation(&self) -> i8 {
        (**self).rotation()
    }
    fn refresh_from_kernel(&mut self) {
        (**self).refresh_from_kernel();
    }
    fn width(&self) -> u32 {
        (**self).width()
    }
    fn height(&self) -> u32 {
        (**self).height()
    }
    fn clip(&self) -> Option<Rectangle> {
        (**self).clip()
    }
    fn set_clip(&mut self, clip: Option<Rectangle>) {
        (**self).set_clip(clip);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draw_triangle_stays_within_triangle_bounds() {
        let mut pixmap = Pixmap::new(16, 16, 1);
        let triangle = [Point::new(2, 2), Point::new(10, 2), Point::new(2, 10)];

        pixmap.draw_triangle(&triangle, BLACK);

        assert_ne!(pixmap.get_pixel(4, 4), WHITE);
        assert_eq!(pixmap.get_pixel(15, 15), WHITE);
    }

    #[test]
    fn clipped_rounded_rectangle_with_border_matches_unclipped_inside_clip() {
        let width = 64;
        let height = 48;
        let mut unclipped = Pixmap::new(width, height, 1);
        let mut clipped = Pixmap::new(width, height, 1);
        for y in 0..height {
            for x in 0..width {
                let shade = ((x * 3 + y * 5) % 256) as u8;
                unclipped.set_pixel(x, y, Color::Gray(shade));
                clipped.set_pixel(x, y, Color::Gray(shade));
            }
        }
        let shape = rect![4, 4, 60, 44];
        let clip = rect![10, 10, 40, 35];
        let corners = CornerSpec::Uniform(8);
        let border = BorderSpec {
            thickness: 3,
            color: BLACK,
        };
        let fill = |x: i32, y: i32| Color::Gray(((x * 7 + y * 11) % 256) as u8);

        unclipped.draw_rounded_rectangle_with_border(&shape, &corners, &border, &fill);
        let before = clipped.clone();
        clipped.set_clip(Some(clip));
        clipped.draw_rounded_rectangle_with_border(&shape, &corners, &border, &fill);

        assert_eq!(clipped.clip(), Some(clip));
        for y in 0..height as i32 {
            for x in 0..width as i32 {
                let pixel = clipped.get_pixel(x as u32, y as u32);
                if clip.includes(Point::new(x, y)) {
                    assert_eq!(
                        pixel,
                        unclipped.get_pixel(x as u32, y as u32),
                        "pixel ({x}, {y}) inside the clip differs"
                    );
                } else {
                    assert_eq!(
                        pixel,
                        before.get_pixel(x as u32, y as u32),
                        "pixel ({x}, {y}) outside the clip changed"
                    );
                }
            }
        }
    }
}
