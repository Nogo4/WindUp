//! Direct2D + DirectWrite drawing into DirectComposition surfaces, composed by DWM.

mod device;
mod draw;
mod image;
mod layer;
mod text;
mod window;

use anyhow::Context;
use windows::Win32::Graphics::DirectComposition::IDCompositionDesktopDevice;
use windows::Win32::Graphics::DirectWrite::IDWriteFactory;

use super::{
    AnimatedProperty, Animation, Backend, LayerId, PointerInput, Rect, Scene, Size, TextMeasurer,
    TextStyle,
};
use crate::model::ImageStore;
use layer::Layer;

pub struct DCompBackend {
    /// Physical pixels per DIP.
    scale: f32,
    composition: IDCompositionDesktopDevice,
    dwrite: IDWriteFactory,
    images: image::Images,
    layers: Vec<Layer>,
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
            .with_context(|| format!("unknown layer {id:?}"))
    }

    fn px(&self, dips: f32) -> i32 {
        (dips * self.scale).round() as i32
    }
}

impl Backend for DCompBackend {
    fn create_layer(&mut self, bounds: Rect, interactive: bool) -> anyhow::Result<LayerId> {
        let pixels = (
            self.px(bounds.x),
            self.px(bounds.y),
            self.px(bounds.width),
            self.px(bounds.height),
        );
        self.layers
            .push(Layer::create(&self.composition, pixels, interactive)?);
        Ok(LayerId(self.layers.len() - 1))
    }

    fn draw(&mut self, id: LayerId, scene: &Scene) -> anyhow::Result<()> {
        draw::scene(
            &self.layer(id)?.surface,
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

    fn take_input(&mut self) -> Vec<(LayerId, PointerInput)> {
        window::take_input()
            .into_iter()
            .filter_map(|raw| {
                let index = self
                    .layers
                    .iter()
                    .position(|layer| layer.hwnd == raw.hwnd)?;
                let input = PointerInput {
                    kind: raw.kind,
                    x: raw.x as f32 / self.scale,
                    y: raw.y as f32 / self.scale,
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
