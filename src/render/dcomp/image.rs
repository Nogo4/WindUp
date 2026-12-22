//! Pictures from the image store, decoded once and kept as Direct2D bitmaps.

use std::cell::RefCell;
use std::collections::HashMap;

use anyhow::Context;
use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
use windows::Win32::Graphics::Direct2D::{ID2D1Bitmap, ID2D1DeviceContext};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::StructuredStorage::CreateStreamOnHGlobal;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
};

use crate::model::{ImageId, ImageStore};

pub struct Images {
    store: ImageStore,
    wic: IWICImagingFactory,
    /// Ids are never reused, so a bitmap stays right for as long as it is kept. `None` for
    /// an image that could not be decoded: it is not tried again at every redraw.
    bitmaps: RefCell<HashMap<ImageId, Option<ID2D1Bitmap>>>,
}

impl Images {
    pub fn new(store: ImageStore) -> anyhow::Result<Self> {
        // WIC is a COM object: this thread must have joined COM. Another mode already chosen
        // is fine.
        let init = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if init.is_err() && init != RPC_E_CHANGED_MODE {
            init.ok().context("CoInitializeEx")?;
        }
        let wic = unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
            .context("WIC factory")?;
        Ok(Self {
            store,
            wic,
            bitmaps: RefCell::default(),
        })
    }

    /// `None` when the image is gone from the store or is not a readable picture.
    pub fn bitmap(&self, dc: &ID2D1DeviceContext, id: ImageId) -> Option<ID2D1Bitmap> {
        let mut bitmaps = self.bitmaps.borrow_mut();
        if !bitmaps.contains_key(&id) {
            // Each track brings its cover, a few megabytes once decoded: drop the ones that
            // nothing refers to any more.
            bitmaps.retain(|id, _| self.store.get(*id).is_some());
        }
        bitmaps
            .entry(id)
            .or_insert_with(|| {
                self.decode(dc, id)
                    .inspect_err(|e| log::debug!("image {id:?}: {e:#}"))
                    .ok()
            })
            .clone()
    }

    fn decode(&self, dc: &ID2D1DeviceContext, id: ImageId) -> anyhow::Result<ID2D1Bitmap> {
        let image = self.store.get(id).context("not in the store")?;
        unsafe {
            let stream = CreateStreamOnHGlobal(Default::default(), true)?;
            stream
                .Write(image.bytes.as_ptr().cast(), image.bytes.len() as u32, None)
                .ok()?;
            stream.Seek(0, windows::Win32::System::Com::STREAM_SEEK_SET, None)?;
            let decoder = self.wic.CreateDecoderFromStream(
                &stream,
                std::ptr::null(),
                WICDecodeMetadataCacheOnDemand,
            )?;
            let frame = decoder.GetFrame(0)?;
            // Direct2D wants premultiplied alpha.
            let converter = self.wic.CreateFormatConverter()?;
            converter.Initialize(
                &frame,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )?;
            Ok(dc.CreateBitmapFromWicBitmap(&converter, None)?.into())
        }
    }
}
