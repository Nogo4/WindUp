//! An application's icon, encoded as PNG for the image store.

use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{DeleteObject, HBITMAP, HPALETTE};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA,
    IWICBitmapFrameEncode, IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapEncoderNoCache,
    WICBitmapPaletteTypeCustom, WICBitmapUsePremultipliedAlpha,
};
use windows::Win32::System::Com::StructuredStorage::CreateStreamOnHGlobal;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, IStream, STATFLAG_NONAME, STREAM_SEEK_SET,
};
use windows::Win32::UI::Shell::{IShellItem, IShellItemImageFactory, SIIGBF_ICONONLY};
use windows::core::Interface;

use crate::model::Image;

/// Large enough for a launcher grid; Windows scales its icons down to it.
const SIZE_PX: i32 = 64;

pub struct Encoder {
    factory: IWICImagingFactory,
}

impl Encoder {
    pub fn new() -> windows::core::Result<Self> {
        let factory =
            unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)? };
        Ok(Self { factory })
    }

    pub fn icon(&self, item: &IShellItem) -> windows::core::Result<Image> {
        let images: IShellItemImageFactory = item.cast()?;
        // Only the icon: a thumbnail would mean opening the program's file.
        let bitmap = Bitmap(unsafe {
            images.GetImage(
                SIZE {
                    cx: SIZE_PX,
                    cy: SIZE_PX,
                },
                SIIGBF_ICONONLY,
            )?
        });
        Ok(Image {
            bytes: self.png(bitmap.0)?.into(),
            format: "image/png".into(),
        })
    }

    fn png(&self, bitmap: HBITMAP) -> windows::core::Result<Vec<u8>> {
        unsafe {
            // The shell draws its icons with premultiplied alpha, which PNG does not store.
            let source = self.factory.CreateBitmapFromHBITMAP(
                bitmap,
                HPALETTE::default(),
                WICBitmapUsePremultipliedAlpha,
            )?;
            let straight = self.factory.CreateFormatConverter()?;
            straight.Initialize(
                &source,
                &GUID_WICPixelFormat32bppBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )?;

            let stream = CreateStreamOnHGlobal(Default::default(), true)?;
            let encoder = self
                .factory
                .CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
            encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
            let mut frame: Option<IWICBitmapFrameEncode> = None;
            encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
            let frame = frame.ok_or_else(windows::core::Error::empty)?;
            frame.Initialize(None)?;
            frame.WriteSource(&straight, std::ptr::null())?;
            frame.Commit()?;
            encoder.Commit()?;
            read_all(&stream)
        }
    }
}

fn read_all(stream: &IStream) -> windows::core::Result<Vec<u8>> {
    unsafe {
        let mut stat = Default::default();
        stream.Stat(&mut stat, STATFLAG_NONAME)?;
        stream.Seek(0, STREAM_SEEK_SET, None)?;
        let mut bytes = vec![0; stat.cbSize as usize];
        let mut read = 0;
        stream
            .Read(
                bytes.as_mut_ptr().cast(),
                bytes.len() as u32,
                Some(&mut read),
            )
            .ok()?;
        bytes.truncate(read as usize);
        Ok(bytes)
    }
}

/// The caller of `GetImage` owns the bitmap.
struct Bitmap(HBITMAP);

impl Drop for Bitmap {
    fn drop(&mut self) {
        let _ = unsafe { DeleteObject(self.0.into()) };
    }
}
