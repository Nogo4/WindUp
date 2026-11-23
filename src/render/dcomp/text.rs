use windows::Win32::Graphics::DirectWrite::*;
use windows::core::{HSTRING, w};

use crate::render::{Size, TextAlign, TextStyle};

pub fn format(dwrite: &IDWriteFactory, style: &TextStyle) -> anyhow::Result<IDWriteTextFormat> {
    unsafe {
        let format = dwrite.CreateTextFormat(
            &HSTRING::from(style.family.as_str()),
            None,
            DWRITE_FONT_WEIGHT(style.weight as i32),
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            style.size,
            w!("en-us"),
        )?;
        format.SetTextAlignment(match style.align {
            TextAlign::Leading => DWRITE_TEXT_ALIGNMENT_LEADING,
            TextAlign::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
            TextAlign::Trailing => DWRITE_TEXT_ALIGNMENT_TRAILING,
        })?;
        format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        // Every text sits on one line laid out for it: a text too long for its box is cut
        // with an ellipsis rather than wrapped onto lines drawn outside the box.
        format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        let ellipsis = dwrite.CreateEllipsisTrimmingSign(&format)?;
        let trimming = DWRITE_TRIMMING {
            granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
            delimiter: 0,
            delimiterCount: 0,
        };
        format.SetTrimming(&trimming, &ellipsis)?;
        Ok(format)
    }
}

pub fn measure(dwrite: &IDWriteFactory, text: &str, style: &TextStyle) -> anyhow::Result<Size> {
    let format = format(dwrite, style)?;
    let text: Vec<u16> = text.encode_utf16().collect();
    unsafe {
        // Centered text in an unbounded box would be laid out around f32::MAX / 2.
        format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING)?;
        let layout = dwrite.CreateTextLayout(&text, &format, f32::MAX, f32::MAX)?;
        let mut metrics = DWRITE_TEXT_METRICS::default();
        layout.GetMetrics(&mut metrics)?;
        Ok(Size {
            width: metrics.widthIncludingTrailingWhitespace,
            height: metrics.height,
        })
    }
}
