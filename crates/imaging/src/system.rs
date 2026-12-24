//! Picture decoding by the operating system, for formats whose codecs come with it.
//! Linux has no system decoder here, so this file stays out of that build.
#![cfg(all(not(feature = "heif"), any(target_os = "macos", windows)))]
use ff_core::{FfError, Result};
use image::{DynamicImage, ImageBuffer};

pub struct Decoded {
    pub image: DynamicImage,
    pub icc: Option<Vec<u8>>,
    /// Camera orientation still to be undone, 1 when upright or unknown.
    pub turn: u8,
}

fn failed() -> FfError {
    FfError::damaged("the system could not decode the picture")
}

fn build(w: u32, h: u32, deep: bool, px: Vec<u8>) -> Result<DynamicImage> {
    if deep {
        let v = px
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_ne_bytes([c[0], c[1]]))
            .collect();
        ImageBuffer::from_raw(w, h, v).map(DynamicImage::ImageRgba16)
    } else {
        ImageBuffer::from_raw(w, h, px).map(DynamicImage::ImageRgba8)
    }
    .ok_or_else(failed)
}

/// ImageIO. The picture keeps its own colour space, so nothing is converted twice.
#[cfg(target_os = "macos")]
pub fn read(bytes: &[u8], deep: bool) -> Result<Decoded> {
    use std::{ffi::c_void, ptr};
    type Ref = *const c_void;
    #[repr(C)]
    struct Rect {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFDataCreate(a: Ref, b: *const u8, n: isize) -> Ref;
        fn CFDataGetBytePtr(d: Ref) -> *const u8;
        fn CFDataGetLength(d: Ref) -> isize;
        fn CFDictionaryGetValue(d: Ref, k: Ref) -> Ref;
        fn CFNumberGetValue(n: Ref, kind: isize, out: *mut c_void) -> u8;
        fn CFRelease(r: Ref);
    }
    #[link(name = "ImageIO", kind = "framework")]
    extern "C" {
        static kCGImagePropertyOrientation: Ref;
        fn CGImageSourceCreateWithData(d: Ref, o: Ref) -> Ref;
        fn CGImageSourceGetPrimaryImageIndex(s: Ref) -> usize;
        fn CGImageSourceCreateImageAtIndex(s: Ref, i: usize, o: Ref) -> Ref;
        fn CGImageSourceCopyPropertiesAtIndex(s: Ref, i: usize, o: Ref) -> Ref;
    }
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        static kCGColorSpaceSRGB: Ref;
        fn CGImageGetWidth(i: Ref) -> usize;
        fn CGImageGetHeight(i: Ref) -> usize;
        fn CGImageGetColorSpace(i: Ref) -> Ref;
        fn CGColorSpaceGetModel(s: Ref) -> i32;
        fn CGColorSpaceCreateWithName(n: Ref) -> Ref;
        fn CGColorSpaceCopyICCData(s: Ref) -> Ref;
        fn CGBitmapContextCreate(
            data: *mut c_void,
            w: usize,
            h: usize,
            bits: usize,
            row: usize,
            space: Ref,
            info: u32,
        ) -> Ref;
        fn CGContextDrawImage(c: Ref, r: Rect, i: Ref);
    }
    /// Every object made here is a Core Foundation object with one owner.
    struct Own(Ref);
    impl Own {
        fn new(r: Ref) -> Result<Self> {
            if r.is_null() {
                Err(failed())
            } else {
                Ok(Self(r))
            }
        }
    }
    impl Drop for Own {
        fn drop(&mut self) {
            // SAFETY: not null, and released once.
            unsafe { CFRelease(self.0) }
        }
    }
    // SAFETY: the calls use the documented signatures. Objects are checked for null and freed by their guards, and
    // the pixel buffer is as large as the context is told and lives longer than it.
    unsafe {
        let data = Own::new(CFDataCreate(ptr::null(), bytes.as_ptr(), bytes.len() as isize))?;
        let source = Own::new(CGImageSourceCreateWithData(data.0, ptr::null()))?;
        let n = CGImageSourceGetPrimaryImageIndex(source.0);
        let img = Own::new(CGImageSourceCreateImageAtIndex(source.0, n, ptr::null()))?;
        let mut turn = 1i32;
        if let Ok(p) = Own::new(CGImageSourceCopyPropertiesAtIndex(source.0, n, ptr::null())) {
            let v = CFDictionaryGetValue(p.0, kCGImagePropertyOrientation);
            // 3 is a signed number of 32 bits.
            if v.is_null() || CFNumberGetValue(v, 3, ptr::from_mut(&mut turn).cast()) == 0 {
                turn = 1;
            }
        }
        let (w, h) = (CGImageGetWidth(img.0), CGImageGetHeight(img.0));
        let (wide, high) = (
            u32::try_from(w).map_err(|_| failed())?,
            u32::try_from(h).map_err(|_| failed())?,
        );
        crate::decode::check_budget(wide, high, 8, 3)?;
        let size = if deep { 8 } else { 4 };
        let mut px = vec![0u8; w * h * size];
        // Colours multiplied by transparency last; numbers of 16 bits in the order of this processor.
        let info = if deep { 1 | 1 << 12 } else { 1 };
        let mut draw = |space: Ref| -> bool {
            let c = CGBitmapContextCreate(px.as_mut_ptr().cast(), w, h, size * 2, w * size, space, info);
            let Ok(c) = Own::new(c) else { return false };
            let all = Rect {
                x: 0.0,
                y: 0.0,
                w: w as f64,
                h: h as f64,
            };
            CGContextDrawImage(c.0, all, img.0);
            true
        };
        let own = CGImageGetColorSpace(img.0);
        // 1 stands for red, green and blue.
        let kept = !own.is_null() && CGColorSpaceGetModel(own) == 1 && draw(own);
        if !kept {
            let plain = Own::new(CGColorSpaceCreateWithName(kCGColorSpaceSRGB))?;
            if !draw(plain.0) {
                return Err(failed());
            }
        }
        let icc = kept
            .then(|| Own::new(CGColorSpaceCopyICCData(own)).ok())
            .flatten()
            .map(|d| std::slice::from_raw_parts(CFDataGetBytePtr(d.0), CFDataGetLength(d.0) as usize).to_vec());
        let mut image = build(wide, high, deep, px)?;
        macro_rules! divide {
            ($i:expr, $t:ty) => {
                for p in $i.pixels_mut() {
                    let a = p[3] as u64;
                    if a != 0 && a != <$t>::MAX as u64 {
                        for c in 0..3 {
                            p[c] = ((p[c] as u64 * <$t>::MAX as u64 + a / 2) / a).min(<$t>::MAX as u64) as $t;
                        }
                    }
                }
            };
        }
        match &mut image {
            DynamicImage::ImageRgba8(i) => divide!(i, u8),
            DynamicImage::ImageRgba16(i) => divide!(i, u16),
            _ => {}
        }
        Ok(Decoded {
            image,
            icc,
            turn: if (1..=8).contains(&turn) { turn as u8 } else { 1 },
        })
    }
}

/// The Windows Imaging Component, with whatever codecs this computer has.
#[cfg(windows)]
pub fn read(bytes: &[u8], deep: bool) -> Result<Decoded> {
    use windows::Win32::{
        Graphics::Imaging::*,
        System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED},
    };
    let bad = |e: windows::core::Error| {
        FfError::damaged(format!("the system could not decode the picture ({:08X})", e.code().0))
    };
    // SAFETY: interfaces are counted by the bindings, `bytes` outlives the stream made over it, and the buffer is
    // sized from the numbers handed to the copy.
    unsafe {
        // A second call on this thread only reports that it was done before.
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let make: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).map_err(bad)?;
        let stream = make.CreateStream().map_err(bad)?;
        stream.InitializeFromMemory(bytes).map_err(bad)?;
        let decoder = make
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .map_err(bad)?;
        let frame = decoder.GetFrame(0).map_err(bad)?;
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h).map_err(bad)?;
        crate::decode::check_budget(w, h, 8, 3)?;
        let convert = |format: &windows::core::GUID| {
            let c = make.CreateFormatConverter()?;
            c.Initialize(
                &frame,
                format,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )?;
            Ok(c)
        };
        // A codec that cannot give 16 bits still gives a usable picture with 8.
        let wide = deep.then(|| convert(&GUID_WICPixelFormat64bppRGBA).ok()).flatten();
        let (convert, deep, size) = match wide {
            Some(c) => (c, true, 8),
            None => (convert(&GUID_WICPixelFormat32bppRGBA).map_err(bad)?, false, 4),
        };
        let mut px = vec![0u8; w as usize * h as usize * size as usize];
        convert.CopyPixels(std::ptr::null(), w * size, &mut px).map_err(bad)?;
        Ok(Decoded {
            image: build(w, h, deep, px)?,
            icc: None,
            turn: 1,
        })
    }
}

#[cfg(test)]
mod tests {
    /// PNG is read by the same path everywhere, also where the codec for HEIC is missing.
    #[test]
    fn the_system_hands_over_exact_pixels() {
        let img = image::RgbImage::from_fn(33, 17, |x, y| image::Rgb([x as u8 * 7, y as u8 * 15, 200]));
        let mut c = std::io::Cursor::new(vec![]);
        img.write_to(&mut c, image::ImageFormat::Png).unwrap();
        for deep in [false, true] {
            let d = super::read(c.get_ref(), deep).unwrap();
            assert_eq!((d.image.to_rgb8(), d.turn), (img.clone(), 1));
        }
        assert!(super::read(b"not a picture", false).is_err());
    }
}
