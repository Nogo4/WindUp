use anyhow::Context;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct2D::{
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1CreateFactory, ID2D1Factory1,
};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice2, IDCompositionDesktopDevice,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWriteCreateFactory, IDWriteFactory,
};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::core::Interface;

/// The GPU objects shared by every layer.
pub struct Devices {
    pub composition: IDCompositionDesktopDevice,
    pub dwrite: IDWriteFactory,
}

pub fn create() -> anyhow::Result<Devices> {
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
        let composition: IDCompositionDesktopDevice =
            DCompositionCreateDevice2(&d2d_device).context("DCompositionCreateDevice2")?;
        let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        Ok(Devices {
            composition,
            dwrite,
        })
    }
}
