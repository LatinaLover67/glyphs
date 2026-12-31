//! Pictures of every kind that Windows can open, for `given`.
use windows::{
    Win32::{
        Foundation::HANDLE,
        Graphics::Imaging::*,
        Security::{Authorization::ConvertStringSidToSidW, PSID, SID_AND_ATTRIBUTES, SetTokenInformation, TOKEN_ADJUST_DEFAULT, TOKEN_MANDATORY_LABEL, TOKEN_QUERY, TokenIntegrityLevel},
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
            Threading::{GetCurrentProcess, OpenProcessToken},
        },
    },
    core::{Interface, Result, w},
};

/// From here on this program may change nothing that belongs to the user or to Windows.
pub fn lock_away() -> Result<()> {
    const INTEGRITY: u32 = 0x20;
    // SAFETY: it only takes rights away from this very program.
    unsafe {
        let (mut token, mut low) = (HANDLE::default(), PSID::default());
        OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_DEFAULT | TOKEN_QUERY, &mut token)?;
        ConvertStringSidToSidW(w!("S-1-16-4096"), &mut low)?;
        let label = TOKEN_MANDATORY_LABEL { Label: SID_AND_ATTRIBUTES { Sid: low, Attributes: INTEGRITY } };
        SetTokenInformation(token, TokenIntegrityLevel, (&raw const label).cast(), size_of_val(&label) as u32)
    }
}

pub fn paint(b: &[u8], most: u32, quality: u8) -> Option<Vec<u8>> {
    crate::line::com();
    let (bgra, w, h) = pixels(b, most).ok()?;
    // JPEG knows no transparency and would make it black.
    let on_white: Vec<u8> = bgra.as_chunks::<4>().0.iter().flat_map(|p| [2, 1, 0].map(|i| p[i].saturating_add(255 - p[3]))).collect();
    let mut out = Vec::new();
    jpeg_encoder::Encoder::new(&mut out, quality).encode(&on_white, w as u16, h as u16, jpeg_encoder::ColorType::Rgb).ok()?;
    Some(out)
}

/// Its first picture, turned the way it was taken, with the colours multiplied by how solid they are.
fn pixels(b: &[u8], most: u32) -> Result<(Vec<u8>, u32, u32)> {
    // SAFETY: plain calls. The bytes outlive the stream over them.
    unsafe {
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let stream = f.CreateStream()?;
        stream.InitializeFromMemory(b)?;
        let frame = f.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
        let turn = frame.GetMetadataQueryReader().and_then(|m| {
            let mut v = Default::default();
            m.GetMetadataByName(w!("System.Photo.Orientation"), &mut v)?;
            u16::try_from(&v)
        });
        let turned = f.CreateBitmapFlipRotator()?;
        turned.Initialize(&frame, WICBitmapTransformOptions(match turn.unwrap_or(1) {
            2 => 8,
            3 => 2,
            4 => 16,
            5 => 8 | 3,
            6 => 1,
            7 => 8 | 1,
            8 => 3,
            _ => 0,
        }))?;
        let mut src: IWICBitmapSource = turned.cast()?;
        let (mut w, mut h) = (0, 0);
        src.GetSize(&mut w, &mut h)?;
        let long = w.max(h).max(1);
        if long > most {
            let small = |v: u32| ((v as u64 * most as u64 + long as u64 / 2) / long as u64).max(1) as u32;
            (w, h) = (small(w), small(h));
            let s = f.CreateBitmapScaler()?;
            s.Initialize(&src, w, h, WICBitmapInterpolationModeFant)?;
            src = s.cast()?;
        }
        let to = f.CreateFormatConverter()?;
        to.Initialize(&src, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let mut out = vec![0; w as usize * h as usize * 4];
        to.CopyPixels(std::ptr::null(), w * 4, &mut out)?;
        Ok((out, w, h))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_becomes_small_and_white() {
        let mut p = tiny_skia::Pixmap::new(300, 100).unwrap();
        p.fill_rect(tiny_skia::Rect::from_xywh(0.0, 0.0, 150.0, 100.0).unwrap(), &tiny_skia::Paint::default(), tiny_skia::Transform::identity(), None);
        let png = p.encode_png().unwrap();
        let (b, w, h) = pixels(&png, 96).unwrap();
        assert_eq!((w, h, b[3], b[4 * 90 + 3]), (96, 32, 255, 0));
        assert!(paint(&png, 96, 80).unwrap().starts_with(&[0xff, 0xd8]) && paint(b"nothing", 96, 80).is_none());
    }
}
