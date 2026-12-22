use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::DirectComposition::{
    IDCompositionDesktopDevice, IDCompositionSurface, IDCompositionTarget, IDCompositionVisual2,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SetForegroundWindow};

use super::window;
use crate::render::{LayerKind, Rect};

/// A window and the visual tree DWM composes into it.
pub struct Layer {
    pub hwnd: HWND,
    // Kept alive: dropping the target detaches the visual tree from the window.
    _target: IDCompositionTarget,
    pub visual: IDCompositionVisual2,
    pub surface: IDCompositionSurface,
    /// The surface's size, in physical pixels.
    pub size: (i32, i32),
    /// Physical pixels per DIP on its monitor.
    pub scale: f32,
    /// For a popup: the window that had the focus before it took it.
    previous_focus: Option<HWND>,
}

impl Layer {
    /// Creates the layer at `bounds`, in DIPs of `scale` physical pixels.
    pub fn create(
        device: &IDCompositionDesktopDevice,
        bounds: Rect,
        scale: f32,
        kind: LayerKind,
    ) -> anyhow::Result<Self> {
        let (x, y, width, height) = pixels(bounds, scale);
        let previous_focus = (kind == LayerKind::Popup)
            .then(|| unsafe { GetForegroundWindow() })
            .filter(|hwnd| !hwnd.is_invalid());
        let hwnd = window::create(x, y, width, height, kind)?;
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
                size: (width, height),
                scale,
                previous_focus,
            }),
            Err(e) => {
                window::destroy(hwnd);
                Err(e.into())
            }
        }
    }
}

impl Layer {
    /// Moves the window to `bounds`, in DIPs.
    pub fn place(
        &mut self,
        device: &IDCompositionDesktopDevice,
        bounds: Rect,
    ) -> anyhow::Result<()> {
        let (x, y, width, height) = pixels(bounds, self.scale);
        // A DirectComposition surface cannot change size: a new one replaces it, shown from
        // the next commit on.
        if (width, height) != self.size {
            unsafe {
                let surface = device.CreateSurface(
                    width.max(1) as u32,
                    height.max(1) as u32,
                    DXGI_FORMAT_B8G8R8A8_UNORM,
                    DXGI_ALPHA_MODE_PREMULTIPLIED,
                )?;
                self.visual.SetContent(&surface)?;
                self.surface = surface;
            }
            self.size = (width, height);
        }
        window::place(self.hwnd, x, y, width, height)?;
        Ok(())
    }
}

/// (x, y, width, height) in physical pixels.
fn pixels(bounds: Rect, scale: f32) -> (i32, i32, i32, i32) {
    let px = |dips: f32| (dips * scale).round() as i32;
    (
        px(bounds.x),
        px(bounds.y),
        px(bounds.width),
        px(bounds.height),
    )
}

impl Drop for Layer {
    fn drop(&mut self) {
        // Still focused: the popup closed on its own (an item was chosen, Escape). Give the
        // focus back, as a menu does. Otherwise the user already focused something else.
        if let Some(previous) = self.previous_focus
            && window::is_foreground(self.hwnd)
        {
            let _ = unsafe { SetForegroundWindow(previous) };
        }
        window::destroy(self.hwnd);
    }
}
