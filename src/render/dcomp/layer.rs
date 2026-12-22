use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::DirectComposition::{
    IDCompositionDesktopDevice, IDCompositionSurface, IDCompositionTarget, IDCompositionVisual2,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SetForegroundWindow};

use super::window;
use crate::render::LayerKind;

/// A window and the visual tree DWM composes into it.
pub struct Layer {
    pub hwnd: HWND,
    // Kept alive: dropping the target detaches the visual tree from the window.
    _target: IDCompositionTarget,
    pub visual: IDCompositionVisual2,
    pub surface: IDCompositionSurface,
    /// The surface's size, in physical pixels.
    pub size: (i32, i32),
    /// For a popup: the window that had the focus before it took it.
    previous_focus: Option<HWND>,
}

impl Layer {
    /// Creates the layer at the given position and size, in physical pixels.
    pub fn create(
        device: &IDCompositionDesktopDevice,
        (x, y, width, height): (i32, i32, i32, i32),
        kind: LayerKind,
    ) -> anyhow::Result<Self> {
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
    /// Moves the window to the given position and size, in physical pixels.
    pub fn place(
        &mut self,
        device: &IDCompositionDesktopDevice,
        (x, y, width, height): (i32, i32, i32, i32),
    ) -> anyhow::Result<()> {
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
