use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::DirectComposition::{
    IDCompositionDesktopDevice, IDCompositionSurface, IDCompositionTarget, IDCompositionVisual2,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM,
};

use super::window;

/// A window and the visual tree DWM composes into it.
pub struct Layer {
    pub hwnd: HWND,
    // Kept alive: dropping the target detaches the visual tree from the window.
    _target: IDCompositionTarget,
    pub visual: IDCompositionVisual2,
    pub surface: IDCompositionSurface,
}

impl Layer {
    /// Creates the layer at the given position and size, in physical pixels.
    pub fn create(
        device: &IDCompositionDesktopDevice,
        (x, y, width, height): (i32, i32, i32, i32),
        interactive: bool,
    ) -> anyhow::Result<Self> {
        let hwnd = window::create(x, y, width, height, interactive)?;
        let visuals = (|| unsafe {
            let target = device.CreateTargetForHwnd(hwnd, true)?;
            let visual = device.CreateVisual()?;
            let surface = device.CreateSurface(
                width as u32,
                height as u32,
                DXGI_FORMAT_B8G8R8A8_UNORM,
                DXGI_ALPHA_MODE_PREMULTIPLIED,
            )?;
            visual.SetContent(&surface)?;
            target.SetRoot(&visual)?;
            windows::core::Result::Ok((target, visual, surface))
        })();
        match visuals {
            Ok((target, visual, surface)) => Ok(Self {
                hwnd,
                _target: target,
                visual,
                surface,
            }),
            Err(e) => {
                window::destroy(hwnd);
                Err(e.into())
            }
        }
    }
}

impl Drop for Layer {
    fn drop(&mut self) {
        window::destroy(self.hwnd);
    }
}
