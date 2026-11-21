//! Direct2D + DirectWrite drawing into DirectComposition surfaces, composed by DWM.

mod window;

use anyhow::Context;
use windows::Win32::Foundation::{HMODULE, HWND, POINT};
use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D1_COLOR_F};
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice,
};
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM,
};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::core::{HSTRING, Interface, w};
use windows_numerics::Matrix3x2;

use super::*;

struct Layer {
    hwnd: HWND,
    // Kept alive: dropping the target detaches the visual tree from the window.
    _target: IDCompositionTarget,
    visual: IDCompositionVisual2,
    surface: IDCompositionSurface,
}

impl Drop for Layer {
    fn drop(&mut self) {
        window::destroy(self.hwnd);
    }
}

pub struct DCompBackend {
    /// Physical pixels per DIP.
    scale: f32,
    dwrite: IDWriteFactory,
    device: IDCompositionDesktopDevice,
    layers: Vec<Layer>,
}

impl DCompBackend {
    pub fn new(scale: f32) -> anyhow::Result<Self> {
        unsafe {
            let mut d3d = None;
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                // Direct2D can only share a Direct3D device created with BGRA support.
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut d3d),
                None,
                None,
            )
            .context("D3D11CreateDevice")?;
            let dxgi: IDXGIDevice = d3d
                .context("D3D11CreateDevice returned no device")?
                .cast()?;
            let d2d_factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let d2d_device = d2d_factory.CreateDevice(&dxgi)?;
            // Created from the Direct2D device, surfaces hand out a Direct2D context in BeginDraw.
            let device: IDCompositionDesktopDevice =
                DCompositionCreateDevice2(&d2d_device).context("DCompositionCreateDevice2")?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            Ok(Self {
                scale,
                dwrite,
                device,
                layers: Vec::new(),
            })
        }
    }

    fn layer(&self, id: LayerId) -> anyhow::Result<&Layer> {
        self.layers
            .get(id.0)
            .with_context(|| format!("unknown layer {id:?}"))
    }

    fn px(&self, dips: f32) -> i32 {
        (dips * self.scale).round() as i32
    }

    fn text_format(&self, style: &TextStyle) -> anyhow::Result<IDWriteTextFormat> {
        unsafe {
            let format = self.dwrite.CreateTextFormat(
                &HSTRING::from(style.family.as_str()),
                None,
                DWRITE_FONT_WEIGHT(style.weight as i32),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                style.size,
                w!("en-us"),
            )?;
            format.SetTextAlignment(match style.align {
                TextAlign::Leading => DWRITE_TEXT_ALIGNMENT_LEADING,
                TextAlign::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                TextAlign::Trailing => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            Ok(format)
        }
    }

    fn draw_command(&self, dc: &ID2D1DeviceContext, command: &DrawCommand) -> anyhow::Result<()> {
        unsafe {
            match command {
                DrawCommand::RoundedRect {
                    rect,
                    radius,
                    color,
                } => {
                    let brush = dc.CreateSolidColorBrush(&d2d_color(*color), None)?;
                    let rounded = D2D1_ROUNDED_RECT {
                        rect: d2d_rect(*rect),
                        radiusX: *radius,
                        radiusY: *radius,
                    };
                    dc.FillRoundedRectangle(&rounded, &brush);
                }
                DrawCommand::Text {
                    text,
                    rect,
                    style,
                    color,
                } => {
                    let brush = dc.CreateSolidColorBrush(&d2d_color(*color), None)?;
                    let format = self.text_format(style)?;
                    let text: Vec<u16> = text.encode_utf16().collect();
                    dc.DrawText(
                        &text,
                        &format,
                        &d2d_rect(*rect),
                        &brush,
                        D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
            }
        }
        Ok(())
    }
}

impl Backend for DCompBackend {
    fn create_layer(&mut self, bounds: Rect) -> anyhow::Result<LayerId> {
        let (width, height) = (self.px(bounds.width), self.px(bounds.height));
        let hwnd = window::create(self.px(bounds.x), self.px(bounds.y), width, height)?;
        let layer = (|| unsafe {
            let target = self.device.CreateTargetForHwnd(hwnd, true)?;
            let visual = self.device.CreateVisual()?;
            let surface = self.device.CreateSurface(
                width as u32,
                height as u32,
                DXGI_FORMAT_B8G8R8A8_UNORM,
                DXGI_ALPHA_MODE_PREMULTIPLIED,
            )?;
            visual.SetContent(&surface)?;
            target.SetRoot(&visual)?;
            windows::core::Result::Ok(Layer {
                hwnd,
                _target: target,
                visual,
                surface,
            })
        })();
        match layer {
            Ok(layer) => {
                self.layers.push(layer);
                Ok(LayerId(self.layers.len() - 1))
            }
            Err(e) => {
                window::destroy(hwnd);
                Err(e.into())
            }
        }
    }

    fn draw(&mut self, id: LayerId, scene: &Scene) -> anyhow::Result<()> {
        let layer = self.layer(id)?;
        unsafe {
            // The surface may live inside a larger shared atlas: draw at the offset it gives us.
            let mut offset = POINT::default();
            let dc: ID2D1DeviceContext = layer.surface.BeginDraw(None, &mut offset)?;
            // Draw in DIPs: Direct2D applies the screen scale itself, the transform is in DIPs too.
            dc.SetDpi(96.0 * self.scale, 96.0 * self.scale);
            dc.SetTransform(&Matrix3x2::translation(
                offset.x as f32 / self.scale,
                offset.y as f32 / self.scale,
            ));
            // ClearType needs an opaque background to blend against; on a transparent surface
            // it must fall back to grayscale.
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            dc.Clear(Some(&D2D1_COLOR_F::default()));
            let drawn = scene
                .commands()
                .iter()
                .try_for_each(|c| self.draw_command(&dc, c));
            // EndDraw must run even if a command failed, or the surface stays locked.
            let ended = layer.surface.EndDraw();
            drawn?;
            ended?;
        }
        Ok(())
    }

    fn animate(&mut self, id: LayerId, animation: &Animation) -> anyhow::Result<()> {
        let layer = self.layer(id)?;
        // DirectComposition offsets are in pixels. The curve is expressed in seconds:
        // value(t) = from + Δ·(c0 + c1·u + c2·u² + c3·u³), u = t / T, expanded in powers of t.
        let (from, to) = (animation.from * self.scale, animation.to * self.scale);
        let delta = to - from;
        let duration = animation.duration.as_secs_f32();
        let [c0, c1, c2, c3] = animation.easing.cubic();
        unsafe {
            let curve = self.device.CreateAnimation()?;
            curve.AddCubic(
                0.0,
                from + delta * c0,
                delta * c1 / duration,
                delta * c2 / duration.powi(2),
                delta * c3 / duration.powi(3),
            )?;
            curve.End(duration as f64, to)?;
            match animation.property {
                AnimatedProperty::OffsetX => layer.visual.SetOffsetX(&curve)?,
                AnimatedProperty::OffsetY => layer.visual.SetOffsetY(&curve)?,
            }
        }
        Ok(())
    }

    fn commit(&mut self) -> anyhow::Result<()> {
        unsafe { self.device.Commit()? };
        Ok(())
    }
}

impl TextMeasurer for DCompBackend {
    fn measure(&self, text: &str, style: &TextStyle) -> anyhow::Result<Size> {
        let format = self.text_format(style)?;
        let text: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            // Centered text in an unbounded box would be laid out around f32::MAX / 2.
            format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING)?;
            let layout = self
                .dwrite
                .CreateTextLayout(&text, &format, f32::MAX, f32::MAX)?;
            let mut metrics = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut metrics)?;
            Ok(Size {
                width: metrics.widthIncludingTrailingWhitespace,
                height: metrics.height,
            })
        }
    }
}

fn d2d_color(c: Color) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: c.r,
        g: c.g,
        b: c.b,
        a: c.a,
    }
}

fn d2d_rect(r: Rect) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.x,
        top: r.y,
        right: r.x + r.width,
        bottom: r.y + r.height,
    }
}
