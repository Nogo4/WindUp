//! Draws a scene into a picture instead of a window: what the editor shows, and a way to look at
//! what Direct2D makes of a scene without putting anything on the desktop.

use std::path::Path;

use anyhow::Context;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_WARP;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::core::{BOOL, Interface, w};

use super::{draw, image::Images, text};
use crate::model::ImageStore;
use crate::render::{Color, Scene, Size, TextMeasurer, TextStyle};

pub struct Snapshot {
    dc: ID2D1DeviceContext,
    dwrite: IDWriteFactory,
    images: Images,
}

impl TextMeasurer for Snapshot {
    fn measure(&self, text: &str, style: &TextStyle) -> anyhow::Result<Size> {
        text::measure(&self.dwrite, text, style)
    }
}

impl Snapshot {
    pub fn new(images: ImageStore) -> anyhow::Result<Self> {
        unsafe {
            let mut d3d = None;
            // In software: the same picture on every machine, and no graphics card needed.
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_WARP,
                Default::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut d3d),
                None,
                None,
            )?;
            let dxgi: IDXGIDevice = d3d.context("no device")?.cast()?;
            let factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dc = factory
                .CreateDevice(&dxgi)?
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            Ok(Self {
                dc,
                dwrite: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?,
                images: Images::new(images)?,
            })
        }
    }

    /// The names of the installed fonts, sorted.
    pub fn fonts(&self) -> anyhow::Result<Vec<String>> {
        let mut fonts = Vec::new();
        unsafe {
            let mut collection = None;
            self.dwrite
                .GetSystemFontCollection(&mut collection, false)?;
            let collection = collection.context("no font collection")?;
            for index in 0..collection.GetFontFamilyCount() {
                let names = collection.GetFontFamily(index)?.GetFamilyNames()?;
                // In English when there is one: that name works in every language of Windows.
                let (mut at, mut found) = (0, BOOL::default());
                names.FindLocaleName(w!("en-us"), &mut at, &mut found)?;
                let at = if found.as_bool() { at } else { 0 };
                let mut name = vec![0; names.GetStringLength(at)? as usize + 1];
                names.GetString(at, &mut name)?;
                name.pop();
                fonts.push(String::from_utf16_lossy(&name));
            }
        }
        fonts.sort_unstable_by_key(|name| name.to_lowercase());
        Ok(fonts)
    }

    /// The pixels, row by row, as blue, green, red, alpha, the colors multiplied by the alpha.
    pub fn pixels(
        &self,
        scene: &Scene,
        size: (u32, u32),
        background: Color,
    ) -> anyhow::Result<Vec<[u8; 4]>> {
        self.pixels_at(scene, size, 1.0, background)
    }

    /// The same with `scale` pixels per DIP, the size being in pixels.
    pub fn pixels_at(
        &self,
        scene: &Scene,
        (width, height): (u32, u32),
        scale: f32,
        background: Color,
    ) -> anyhow::Result<Vec<[u8; 4]>> {
        let dpi = 96.0 * scale;
        let size = D2D_SIZE_U { width, height };
        let properties = |options| D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: dpi,
            dpiY: dpi,
            bitmapOptions: options,
            ..Default::default()
        };
        unsafe {
            let target =
                self.dc
                    .CreateBitmap(size, None, 0, &properties(D2D1_BITMAP_OPTIONS_TARGET))?;
            self.dc.SetTarget(&target);
            self.dc.SetDpi(dpi, dpi);
            self.dc.BeginDraw();
            self.dc.Clear(Some(&D2D1_COLOR_F {
                r: background.r,
                g: background.g,
                b: background.b,
                a: background.a,
            }));
            let drawn = draw::commands(&self.dc, &self.dwrite, &self.images, scene);
            self.dc.EndDraw(None, None)?;
            drawn?;
            let readable = self.dc.CreateBitmap(
                size,
                None,
                0,
                &properties(D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW),
            )?;
            readable.CopyFromBitmap(None, &target, None)?;
            let map = readable.Map(D2D1_MAP_OPTIONS_READ)?;
            let mut pixels = Vec::new();
            for y in 0..height {
                let row = map.bits.add((y * map.pitch) as usize).cast::<[u8; 4]>();
                pixels.extend_from_slice(std::slice::from_raw_parts(row, width as usize));
            }
            readable.Unmap()?;
            Ok(pixels)
        }
    }

    /// Writes the scene to a `.bmp`.
    pub fn save(
        &self,
        scene: &Scene,
        (width, height): (u32, u32),
        background: Color,
        path: &Path,
    ) -> anyhow::Result<()> {
        let pixels = self.pixels(scene, (width, height), background)?;
        let mut file = b"BM".to_vec();
        for value in [54 + width * height * 4, 0, 54, 40, width] {
            file.extend(value.to_le_bytes());
        }
        // Negative: from the top row down.
        file.extend((-(height as i32)).to_le_bytes());
        for value in [1 | 32 << 16, 0, 0, 0, 0, 0, 0u32] {
            file.extend(value.to_le_bytes());
        }
        file.extend(pixels.into_iter().flatten());
        std::fs::write(path, file)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{Corners, DrawCommand, Paint, Rect, Shadow, Stop, Stops};

    const RECT: Rect = Rect {
        x: 20.0,
        y: 20.0,
        width: 40.0,
        height: 40.0,
    };
    const CLEAR: Color = Color::rgba(0, 0, 0, 0.0);
    const RED: Color = Color::rgba(255, 0, 0, 1.0);
    const BLUE: Color = Color::rgba(0, 0, 255, 1.0);

    /// The pixel at (x, y) of an 80 × 80 picture, as [blue, green, red, alpha].
    fn draw(scene: Scene) -> impl Fn(usize, usize) -> [u8; 4] {
        let snapshot = Snapshot::new(ImageStore::default()).unwrap();
        let pixels = snapshot.pixels(&scene, (80, 80), CLEAR).unwrap();
        move |x, y| pixels[y * 80 + x]
    }

    #[test]
    fn a_gradient_goes_from_one_color_to_the_other() {
        let stops = Stops::new(&[
            Stop {
                at: 0.0,
                color: RED,
            },
            Stop {
                at: 1.0,
                color: BLUE,
            },
        ])
        .unwrap();
        let at = draw(Scene::new().rounded_rect(RECT, 0.0, Paint::Linear { angle: 90.0, stops }));
        let (left, right) = (at(21, 40), at(58, 40));
        assert!(left[2] > 230 && left[0] < 25, "{left:?}");
        assert!(right[0] > 230 && right[2] < 25, "{right:?}");
        let at = draw(Scene::new().rounded_rect(RECT, 0.0, Paint::Radial { stops }));
        assert!(at(40, 40)[2] > 230 && at(21, 40)[0] > 230);
    }

    #[test]
    fn a_scene_can_be_drawn_larger() {
        let snapshot = Snapshot::new(ImageStore::default()).unwrap();
        let scene = Scene::new().rounded_rect(RECT, 0.0, RED);
        let pixels = snapshot.pixels_at(&scene, (160, 160), 2.0, CLEAR).unwrap();
        let at = |x: usize, y: usize| pixels[y * 160 + x][3];
        assert_eq!((at(38, 80), at(42, 80)), (0, 255));
        assert_eq!((at(118, 80), at(122, 80)), (255, 0));
    }

    #[test]
    fn each_corner_has_its_own_radius() {
        let corners = Corners {
            top_left: 20.0,
            ..Corners::default()
        };
        let at = draw(Scene::new().rounded_rect(RECT, corners, RED));
        assert_eq!(at(21, 21)[3], 0);
        assert_eq!(at(58, 21)[3], 255);
        assert_eq!(at(58, 58)[3], 255);
    }

    #[test]
    fn a_shadow_is_around_the_box_but_not_under_it() {
        let shadow = Shadow {
            color: RED,
            blur: 10.0,
            x: 0.0,
            y: 0.0,
            spread: 0.0,
        };
        let at = draw(Scene::new().shadow(RECT, Corners::default(), Some(shadow)));
        assert!(at(17, 40)[3] > 60, "{:?}", at(17, 40));
        assert!(at(17, 40)[2] > 60, "the shadow's color: {:?}", at(17, 40));
        assert!(at(12, 40)[3] < at(17, 40)[3]);
        assert_eq!(at(40, 40)[3], 0);
        assert_eq!(at(2, 40)[3], 0);
    }

    #[test]
    fn an_arc_starts_at_the_top_and_goes_clockwise() {
        let arc = |sweep| DrawCommand::Arc {
            rect: RECT,
            start: 0.0,
            sweep,
            width: 6.0,
            paint: RED.into(),
        };
        let at = draw(Scene::new().command(arc(90.0)));
        assert_eq!(at(52, 28)[3], 255, "top right");
        assert_eq!(at(28, 28)[3], 0, "top left");
        let at = draw(Scene::new().command(arc(360.0)));
        assert_eq!(at(23, 40)[3], 255, "left");
        assert_eq!(at(40, 40)[3], 0, "center");
    }
}
