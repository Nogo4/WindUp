use std::mem::ManuallyDrop;

use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectComposition::IDCompositionSurface;
use windows::Win32::Graphics::DirectWrite::{DWRITE_MEASURING_MODE_NATURAL, IDWriteFactory};
use windows::core::Interface;
use windows_numerics::{Matrix3x2, Vector2};

use super::image::Images;
use super::text;
use crate::render::{Color, Corners, DrawCommand, Fit, Paint, Rect, Scene, Shadow, linear_ends};

/// Replaces the whole content of `surface`, `size` pixels large, with `scene`. `scale` is
/// physical pixels per DIP.
pub fn scene(
    surface: &IDCompositionSurface,
    size: (i32, i32),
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
        dc.Clear(Some(&D2D1_COLOR_F::default()));
        // A shadow can reach past the layer: in an atlas, that would be over another surface.
        let bounds = D2D_RECT_F {
            left: 0.0,
            top: 0.0,
            right: size.0 as f32 / scale,
            bottom: size.1 as f32 / scale,
        };
        dc.PushAxisAlignedClip(&bounds, D2D1_ANTIALIAS_MODE_ALIASED);
        let drawn = commands(&dc, dwrite, images, scene);
        dc.PopAxisAlignedClip();
        // EndDraw must run even if a command failed, or the surface stays locked.
        let ended = surface.EndDraw();
        drawn?;
        ended?;
    }
    Ok(())
}

/// Draws `scene` with a context that is already drawing, whatever its target.
pub fn commands(
    dc: &ID2D1DeviceContext,
    dwrite: &IDWriteFactory,
    images: &Images,
    scene: &Scene,
) -> anyhow::Result<()> {
    // ClearType needs an opaque background to blend against; on a transparent surface it must
    // fall back to grayscale.
    unsafe { dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE) };
    scene
        .commands()
        .iter()
        .try_for_each(|c| command(dc, dwrite, images, c))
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
                corners,
                paint,
            } => {
                let brush = brush(dc, paint, *rect)?;
                match corners.fit(*rect).uniform() {
                    Some(radius) => dc.FillRoundedRectangle(&rounded(*rect, radius), &brush),
                    None => dc.FillGeometry(&outline(dc, *rect, *corners)?, &brush, None),
                }
            }
            DrawCommand::RoundedRectOutline {
                rect,
                corners,
                paint,
                width,
            } => {
                let brush = brush(dc, paint, *rect)?;
                // Direct2D centers the stroke on the outline: move it half a width inside so
                // the border stays within `rect`, like CSS borders.
                let half = width / 2.0;
                let inner = Rect {
                    x: rect.x + half,
                    y: rect.y + half,
                    width: (rect.width - width).max(0.0),
                    height: (rect.height - width).max(0.0),
                };
                let corners = corners.grow(-half).fit(inner);
                match corners.uniform() {
                    Some(radius) => {
                        dc.DrawRoundedRectangle(&rounded(inner, radius), &brush, *width, None)
                    }
                    None => dc.DrawGeometry(&outline(dc, inner, corners)?, &brush, *width, None),
                }
            }
            DrawCommand::Shadow {
                rect,
                corners,
                shadow,
            } => draw_shadow(dc, *rect, *corners, shadow)?,
            DrawCommand::Arc {
                rect,
                start,
                sweep,
                width,
                paint,
            } => draw_arc(dc, *rect, *start, *sweep, *width, paint)?,
            DrawCommand::Image {
                id,
                rect,
                corners,
                fit,
            } => {
                // Missing or unreadable: draw nothing rather than fail the whole scene.
                let Some(bitmap) = images.bitmap(dc, *id) else {
                    return Ok(());
                };
                let size = bitmap.GetSize();
                let target = fitted((size.width, size.height), *rect, *fit);
                let draw = || {
                    dc.DrawBitmap(
                        &bitmap,
                        Some(&d2d_rect(target)),
                        1.0,
                        D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                        None,
                        None,
                    )
                };
                if *corners == Corners::default() && *fit != Fit::Cover {
                    draw();
                } else {
                    let mask = outline(dc, *rect, *corners)?;
                    masked(dc, &mask.cast()?, draw);
                }
            }
            DrawCommand::Text {
                text,
                rect,
                style,
                paint,
            } => {
                let brush = brush(dc, paint, *rect)?;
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

/// The brush for `paint`, a gradient being spread over `rect`.
fn brush(dc: &ID2D1DeviceContext, paint: &Paint, rect: Rect) -> windows::core::Result<ID2D1Brush> {
    unsafe {
        let stops = match paint {
            Paint::Solid(color) => {
                return dc.CreateSolidColorBrush(&d2d_color(*color), None)?.cast();
            }
            Paint::Linear { stops, .. } | Paint::Radial { stops } => stops,
        };
        let stops: Vec<D2D1_GRADIENT_STOP> = stops
            .as_slice()
            .iter()
            .map(|stop| D2D1_GRADIENT_STOP {
                position: stop.at,
                color: d2d_color(stop.color),
            })
            .collect();
        // The render target's own method, not the device context's newer one of the same name.
        let target: &ID2D1RenderTarget = dc;
        let stops =
            target.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
        match paint {
            Paint::Linear { angle, .. } => {
                let (start, end) = linear_ends(rect, *angle);
                let properties = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: vector(start),
                    endPoint: vector(end),
                };
                dc.CreateLinearGradientBrush(&properties, None, &stops)?
                    .cast()
            }
            _ => {
                let properties = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                    center: vector((rect.x + rect.width / 2.0, rect.y + rect.height / 2.0)),
                    gradientOriginOffset: Vector2::default(),
                    radiusX: rect.width / 2.0,
                    radiusY: rect.height / 2.0,
                };
                dc.CreateRadialGradientBrush(&properties, None, &stops)?
                    .cast()
            }
        }
    }
}

/// A rectangle with a radius of its own for each corner, which Direct2D has no shape for.
fn outline(
    dc: &ID2D1DeviceContext,
    rect: Rect,
    corners: Corners,
) -> windows::core::Result<ID2D1PathGeometry> {
    let c = corners.fit(rect);
    let (left, top) = (rect.x, rect.y);
    let (right, bottom) = (rect.x + rect.width, rect.y + rect.height);
    unsafe {
        let path = dc.GetFactory()?.CreatePathGeometry()?;
        let sink = path.Open()?;
        let corner = |x: f32, y: f32, radius: f32| {
            if radius > 0.0 {
                sink.AddArc(&D2D1_ARC_SEGMENT {
                    point: vector((x, y)),
                    size: D2D_SIZE_F {
                        width: radius,
                        height: radius,
                    },
                    rotationAngle: 0.0,
                    sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                    arcSize: D2D1_ARC_SIZE_SMALL,
                });
            }
        };
        sink.BeginFigure(vector((left + c.top_left, top)), D2D1_FIGURE_BEGIN_FILLED);
        sink.AddLine(vector((right - c.top_right, top)));
        corner(right, top + c.top_right, c.top_right);
        sink.AddLine(vector((right, bottom - c.bottom_right)));
        corner(right - c.bottom_right, bottom, c.bottom_right);
        sink.AddLine(vector((left + c.bottom_left, bottom)));
        corner(left, bottom - c.bottom_left, c.bottom_left);
        sink.AddLine(vector((left, top + c.top_left)));
        corner(left + c.top_left, top, c.top_left);
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        sink.Close()?;
        Ok(path)
    }
}

/// Runs `draw` with everything outside `mask` left out.
fn masked(dc: &ID2D1DeviceContext, mask: &ID2D1Geometry, draw: impl FnOnce()) {
    let mut layer = D2D1_LAYER_PARAMETERS1 {
        // Everything: only the mask limits it.
        contentBounds: D2D_RECT_F {
            left: f32::MIN,
            top: f32::MIN,
            right: f32::MAX,
            bottom: f32::MAX,
        },
        geometricMask: ManuallyDrop::new(Some(mask.clone())),
        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
        maskTransform: Matrix3x2::identity(),
        opacity: 1.0,
        opacityBrush: ManuallyDrop::new(None),
        layerOptions: D2D1_LAYER_OPTIONS1_NONE,
    };
    unsafe {
        dc.PushLayer(&layer, None);
        draw();
        dc.PopLayer();
        // The struct does not release what it holds by itself.
        ManuallyDrop::drop(&mut layer.geometricMask);
    }
}

fn draw_shadow(
    dc: &ID2D1DeviceContext,
    rect: Rect,
    corners: Corners,
    shadow: &Shadow,
) -> anyhow::Result<()> {
    let cast = Rect {
        x: rect.x + shadow.x - shadow.spread,
        y: rect.y + shadow.y - shadow.spread,
        width: rect.width + 2.0 * shadow.spread,
        height: rect.height + 2.0 * shadow.spread,
    };
    if cast.width <= 0.0 || cast.height <= 0.0 {
        return Ok(());
    }
    unsafe {
        // The effect blurs an image: record the shape in one, with a context of its own since
        // `dc` is busy drawing on the surface.
        let recorder = dc
            .GetDevice()?
            .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
        let shape = recorder.CreateCommandList()?;
        recorder.SetTarget(&shape);
        recorder.BeginDraw();
        let black = brush(&recorder, &Color::rgba(0, 0, 0, 1.0).into(), cast)?;
        let path = outline(&recorder, cast, corners.grow(shadow.spread))?;
        recorder.FillGeometry(&path, &black, None);
        recorder.EndDraw(None, None)?;
        shape.Close()?;

        let effect = dc.CreateEffect(&CLSID_D2D1Shadow)?;
        effect.SetInput(0, &shape, true);
        // As in CSS, a blur of 10 is a standard deviation of 5.
        effect.SetValue(
            D2D1_SHADOW_PROP_BLUR_STANDARD_DEVIATION.0 as u32,
            D2D1_PROPERTY_TYPE_FLOAT,
            &(shadow.blur / 2.0).to_ne_bytes(),
        )?;
        let Color { r, g, b, a } = shadow.color;
        let color: Vec<u8> = [r, g, b, a].iter().flat_map(|c| c.to_ne_bytes()).collect();
        effect.SetValue(
            D2D1_SHADOW_PROP_COLOR.0 as u32,
            D2D1_PROPERTY_TYPE_VECTOR4,
            &color,
        )?;
        let blurred = effect.GetOutput()?;

        // Everything but the box itself: a rectangle around it all, minus the box.
        let factory = dc.GetFactory()?;
        let [top, right, bottom, left] = shadow.reach();
        let around = factory.CreateRectangleGeometry(&D2D_RECT_F {
            left: rect.x - left,
            top: rect.y - top,
            right: rect.x + rect.width + right,
            bottom: rect.y + rect.height + bottom,
        })?;
        let hole = outline(dc, rect, corners)?;
        let outside = factory.CreateGeometryGroup(
            D2D1_FILL_MODE_ALTERNATE,
            &[Some(around.cast()?), Some(hole.cast()?)],
        )?;
        masked(dc, &outside.cast()?, || {
            dc.DrawImage(
                &blurred,
                None,
                None,
                D2D1_INTERPOLATION_MODE_LINEAR,
                D2D1_COMPOSITE_MODE_SOURCE_OVER,
            );
        });
    }
    Ok(())
}

fn draw_arc(
    dc: &ID2D1DeviceContext,
    rect: Rect,
    start: f32,
    sweep: f32,
    width: f32,
    paint: &Paint,
) -> windows::core::Result<()> {
    let radius = (rect.width.min(rect.height) - width) / 2.0;
    if radius <= 0.0 || sweep <= 0.0 {
        return Ok(());
    }
    let center = (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);
    let brush = brush(dc, paint, rect)?;
    unsafe {
        // An arc that ends where it starts is no arc at all for Direct2D.
        if sweep >= 359.9 {
            let circle = D2D1_ELLIPSE {
                point: vector(center),
                radiusX: radius,
                radiusY: radius,
            };
            dc.DrawEllipse(&circle, &brush, width, None);
            return Ok(());
        }
        let at = |degrees: f32| {
            let (sin, cos) = degrees.to_radians().sin_cos();
            vector((center.0 + sin * radius, center.1 - cos * radius))
        };
        let factory = dc.GetFactory()?;
        let path = factory.CreatePathGeometry()?;
        let sink = path.Open()?;
        sink.BeginFigure(at(start), D2D1_FIGURE_BEGIN_HOLLOW);
        sink.AddArc(&D2D1_ARC_SEGMENT {
            point: at(start + sweep),
            size: D2D_SIZE_F {
                width: radius,
                height: radius,
            },
            rotationAngle: 0.0,
            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
            arcSize: if sweep > 180.0 {
                D2D1_ARC_SIZE_LARGE
            } else {
                D2D1_ARC_SIZE_SMALL
            },
        });
        sink.EndFigure(D2D1_FIGURE_END_OPEN);
        sink.Close()?;
        let round = factory.CreateStrokeStyle(
            &D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                ..Default::default()
            },
            None,
        )?;
        dc.DrawGeometry(&path, &brush, width, &round);
    }
    Ok(())
}

/// Where a picture of `size` is drawn to fill `rect` the way `fit` says.
fn fitted(size: (f32, f32), rect: Rect, fit: Fit) -> Rect {
    if fit == Fit::Stretch || size.0 <= 0.0 || size.1 <= 0.0 {
        return rect;
    }
    let (across, down) = (rect.width / size.0, rect.height / size.1);
    let scale = if fit == Fit::Cover {
        across.max(down)
    } else {
        across.min(down)
    };
    let (width, height) = (size.0 * scale, size.1 * scale);
    Rect {
        x: rect.x + (rect.width - width) / 2.0,
        y: rect.y + (rect.height - height) / 2.0,
        width,
        height,
    }
}

fn rounded(rect: Rect, radius: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT {
        rect: d2d_rect(rect),
        radiusX: radius,
        radiusY: radius,
    }
}

fn vector((x, y): (f32, f32)) -> Vector2 {
    Vector2 { X: x, Y: y }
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

#[cfg(test)]
mod tests {
    use windows::Win32::Graphics::Dxgi::Common::*;

    use super::*;
    use crate::model::ImageStore;
    use crate::render::{Stop, Stops, TextAlign, TextStyle};

    /// Draws one of everything on a surface as layers have, which no window shows. Needs a
    /// graphics card: run by hand with `--ignored`.
    #[test]
    #[ignore]
    fn a_composition_surface_takes_every_command() {
        let devices = super::super::device::create().unwrap();
        let surface = unsafe {
            devices.composition.CreateSurface(
                150,
                150,
                DXGI_FORMAT_B8G8R8A8_UNORM,
                DXGI_ALPHA_MODE_PREMULTIPLIED,
            )
        }
        .unwrap();
        let rect = Rect {
            x: 20.0,
            y: 20.0,
            width: 60.0,
            height: 60.0,
        };
        let stop = |at| Stop {
            at,
            color: Color::rgba(255, 0, 0, at),
        };
        let paint = Paint::Linear {
            angle: 45.0,
            stops: Stops::new(&[stop(0.0), stop(1.0)]).unwrap(),
        };
        let corners = Corners {
            top_left: 9.0,
            ..Corners::default()
        };
        let shadow = Shadow {
            color: Color::rgba(0, 0, 0, 1.0),
            blur: 30.0,
            x: 0.0,
            y: 4.0,
            spread: 2.0,
        };
        let style = TextStyle {
            family: "Segoe UI".into(),
            size: 14.0,
            weight: 400,
            align: TextAlign::Center,
        };
        let all = Scene::new()
            .shadow(rect, corners, Some(shadow))
            .rounded_rect(rect, corners, paint)
            .rounded_rect_outline(rect, corners, paint, 2.0)
            .command(DrawCommand::Arc {
                rect,
                start: 0.0,
                sweep: 200.0,
                width: 4.0,
                paint,
            })
            .text("text", rect, style, paint);
        let images = Images::new(ImageStore::default()).unwrap();
        // Twice: a layer is drawn again and again on the same surface.
        for _ in 0..2 {
            scene(&surface, (150, 150), &devices.dwrite, &images, 1.5, &all).unwrap();
        }
        unsafe { devices.composition.Commit() }.unwrap();
    }
}
