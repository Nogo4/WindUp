//! Direct2D + DirectWrite drawing into DirectComposition surfaces, composed by DWM.

mod device;
mod draw;
mod frames;
mod image;
mod layer;
#[cfg(test)]
pub mod snapshot;
mod text;
mod window;

use std::time::Duration;

use anyhow::Context;
use windows::Win32::Graphics::DirectComposition::IDCompositionDesktopDevice;
use windows::Win32::Graphics::DirectWrite::IDWriteFactory;

use super::{
    AnimatedProperty, Animation, Backend, LayerId, LayerInput, LayerKind, Rect, Scene, Size,
    TextMeasurer, TextStyle,
};
use crate::model::ImageStore;
use layer::Layer;

pub struct DCompBackend {
    /// Physical pixels per DIP.
    scale: f32,
    composition: IDCompositionDesktopDevice,
    dwrite: IDWriteFactory,
    images: image::Images,
    /// Indexed by `LayerId`. A removed layer leaves a hole, filled by the next one created.
    layers: Vec<Option<Layer>>,
}

impl DCompBackend {
    pub fn new(scale: f32, images: ImageStore) -> anyhow::Result<Self> {
        let devices = device::create()?;
        let images = image::Images::new(images)?;
        Ok(Self {
            scale,
            composition: devices.composition,
            dwrite: devices.dwrite,
            images,
            layers: Vec::new(),
        })
    }

    fn layer(&self, id: LayerId) -> anyhow::Result<&Layer> {
        self.layers
            .get(id.0)
            .and_then(Option::as_ref)
            .with_context(|| format!("unknown layer {id:?}"))
    }

    fn px(&self, dips: f32) -> i32 {
        (dips * self.scale).round() as i32
    }
}

impl Backend for DCompBackend {
    fn create_layer(&mut self, bounds: Rect, kind: LayerKind) -> anyhow::Result<LayerId> {
        let pixels = (
            self.px(bounds.x),
            self.px(bounds.y),
            self.px(bounds.width),
            self.px(bounds.height),
        );
        let layer = Layer::create(&self.composition, pixels, kind)?;
        match self.layers.iter().position(Option::is_none) {
            Some(hole) => {
                self.layers[hole] = Some(layer);
                Ok(LayerId(hole))
            }
            None => {
                self.layers.push(Some(layer));
                Ok(LayerId(self.layers.len() - 1))
            }
        }
    }

    fn resize_layer(&mut self, id: LayerId, bounds: Rect) -> anyhow::Result<()> {
        let pixels = (
            self.px(bounds.x),
            self.px(bounds.y),
            self.px(bounds.width),
            self.px(bounds.height),
        );
        let layer = self
            .layers
            .get_mut(id.0)
            .and_then(Option::as_mut)
            .with_context(|| format!("unknown layer {id:?}"))?;
        layer.place(&self.composition, pixels)
    }

    fn remove_layer(&mut self, id: LayerId) {
        if let Some(slot) = self.layers.get_mut(id.0) {
            slot.take();
        }
    }

    fn set_passive(&mut self, id: LayerId, passive: bool) {
        if let Ok(layer) = self.layer(id) {
            window::set_click_through(layer.hwnd, passive);
        }
    }

    fn set_timer(&mut self, id: LayerId, delay: Duration) {
        if let Ok(layer) = self.layer(id) {
            window::set_timer(layer.hwnd, delay.as_millis().min(u32::MAX as u128) as u32);
        }
    }

    fn request_frame(&mut self, id: LayerId) {
        if let Ok(layer) = self.layer(id) {
            frames::request(layer.hwnd);
        }
    }

    fn draw(&mut self, id: LayerId, scene: &Scene) -> anyhow::Result<()> {
        let layer = self.layer(id)?;
        draw::scene(
            &layer.surface,
            layer.size,
            &self.dwrite,
            &self.images,
            self.scale,
            scene,
        )
    }

    fn animate(&mut self, id: LayerId, animation: &Animation) -> anyhow::Result<()> {
        let layer = self.layer(id)?;
        // DirectComposition offsets are in pixels. The curve is expressed in seconds:
        // value(t) = from + Δ·(c0 + c1·u + c2·u² + c3·u³), u = t / T, expanded in powers of t.
        let (from, to) = (animation.from * self.scale, animation.to * self.scale);
        // The curve divides by the duration: an instant change is a plain value.
        if animation.duration.is_zero() {
            unsafe {
                match animation.property {
                    AnimatedProperty::OffsetX => layer.visual.SetOffsetX2(to)?,
                    AnimatedProperty::OffsetY => layer.visual.SetOffsetY2(to)?,
                }
            }
            return Ok(());
        }
        let delta = to - from;
        let duration = animation.duration.as_secs_f32();
        let [c0, c1, c2, c3] = animation.easing.cubic();
        unsafe {
            let curve = self.composition.CreateAnimation()?;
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
        unsafe { self.composition.Commit()? };
        Ok(())
    }

    fn take_input(&mut self) -> Vec<(LayerId, LayerInput)> {
        window::take_input()
            .into_iter()
            .filter_map(|raw| {
                let index = self
                    .layers
                    .iter()
                    .position(|layer| layer.as_ref().is_some_and(|l| l.hwnd == raw.hwnd))?;
                let input = LayerInput {
                    kind: raw.kind,
                    x: raw.x as f32 / self.scale,
                    y: raw.y as f32 / self.scale,
                    shift: raw.shift,
                    ctrl: raw.ctrl,
                };
                Some((LayerId(index), input))
            })
            .collect()
    }
}

impl TextMeasurer for DCompBackend {
    fn measure(&self, text: &str, style: &TextStyle) -> anyhow::Result<Size> {
        text::measure(&self.dwrite, text, style)
    }
}
