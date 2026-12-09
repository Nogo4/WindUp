use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D1_COLOR_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
    D2D1_ROUNDED_RECT, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, ID2D1DeviceContext,
};
use windows::Win32::Graphics::DirectComposition::IDCompositionSurface;
use windows::Win32::Graphics::DirectWrite::{DWRITE_MEASURING_MODE_NATURAL, IDWriteFactory};
use windows_numerics::Matrix3x2;

use super::image::Images;
use super::text;
use crate::render::{Color, DrawCommand, Rect, Scene};

/// Replaces the whole content of `surface` with `scene`. `scale` is physical pixels per DIP.
pub fn scene(
    surface: &IDCompositionSurface,
    dwrite: &IDWriteFactory,
    images: &Images,
    scale: f32,
    scene: &Scene,
) -> anyhow::Result<()> {
    unsafe {
        // The surface may live inside a larger shared atlas: draw at the offset it gives us.
        let mut offset = POINT::default();
        let dc: ID2D1DeviceContext = surface.BeginDraw(None, &mut offset)?;
        // Draw in DIPs: Direct2D applies the screen scale itself, the transform is in DIPs too.
        dc.SetDpi(96.0 * scale, 96.0 * scale);
        dc.SetTransform(&Matrix3x2::translation(
            offset.x as f32 / scale,
            offset.y as f32 / scale,
        ));
        // ClearType needs an opaque background to blend against; on a transparent surface
        // it must fall back to grayscale.
        dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        dc.Clear(Some(&D2D1_COLOR_F::default()));
        let drawn = scene
            .commands()
            .iter()
            .try_for_each(|c| command(&dc, dwrite, images, c));
        // EndDraw must run even if a command failed, or the surface stays locked.
        let ended = surface.EndDraw();
        drawn?;
        ended?;
    }
    Ok(())
}

fn command(
    dc: &ID2D1DeviceContext,
    dwrite: &IDWriteFactory,
    images: &Images,
    command: &DrawCommand,
) -> anyhow::Result<()> {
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
            DrawCommand::RoundedRectOutline {
                rect,
                radius,
                color,
                width,
            } => {
                let brush = dc.CreateSolidColorBrush(&d2d_color(*color), None)?;
                // Direct2D centers the stroke on the outline: move it half a width inside so
                // the border stays within `rect`, like CSS borders.
                let half = width / 2.0;
                let inner = Rect {
                    x: rect.x + half,
                    y: rect.y + half,
                    width: (rect.width - width).max(0.0),
                    height: (rect.height - width).max(0.0),
                };
                let rounded = D2D1_ROUNDED_RECT {
                    rect: d2d_rect(inner),
                    radiusX: (radius - half).max(0.0),
                    radiusY: (radius - half).max(0.0),
                };
                dc.DrawRoundedRectangle(&rounded, &brush, *width, None);
            }
            DrawCommand::Image { id, rect } => {
                // Missing or unreadable: draw nothing rather than fail the whole scene.
                if let Some(bitmap) = images.bitmap(dc, *id) {
                    dc.DrawBitmap(
                        &bitmap,
                        Some(&d2d_rect(*rect)),
                        1.0,
                        D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                        None,
                        None,
                    );
                }
            }
            DrawCommand::Text {
                text,
                rect,
                style,
                color,
            } => {
                let brush = dc.CreateSolidColorBrush(&d2d_color(*color), None)?;
                let format = text::format(dwrite, style)?;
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
