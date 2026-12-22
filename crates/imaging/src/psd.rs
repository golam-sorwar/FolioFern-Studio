//! The flattened picture that Photoshop stores next to its layers. Layers themselves are not drawn.
use crate::{decode::check_budget, Frame, Picture};
use ff_core::{FfError, Result};
use image::{DynamicImage, ImageBuffer, RgbaImage};

fn bad() -> FfError {
    FfError::damaged("the Photoshop file")
}
struct Bytes<'a>(&'a [u8]);
impl<'a> Bytes<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n).ok_or_else(bad)?;
        self.0 = b;
        Ok(a)
    }
    fn num(&mut self, n: usize) -> Result<usize> {
        Ok(self.take(n)?.iter().fold(0, |v, b| v << 8 | *b as usize))
    }
    /// A part that starts with its own length.
    fn part(&mut self, wide: usize) -> Result<Bytes<'a>> {
        let n = self.num(wide)?;
        Ok(Bytes(self.take(n)?))
    }
}

pub fn is(b: &[u8]) -> bool {
    b.starts_with(b"8BPS\0\x01") || b.starts_with(b"8BPS\0\x02")
}

pub fn decode(bytes: &[u8], pic: &mut Picture) -> Result<()> {
    let mut b = Bytes(bytes);
    b.take(4)?;
    let large = b.num(2)? == 2;
    b.take(6)?;
    let channels = b.num(2)?;
    let (h, w) = (b.num(4)?, b.num(4)?);
    let (depth, mode) = (b.num(2)?, b.num(2)?);
    let colours = match mode {
        1 | 8 => 1,
        3 => 3,
        4 => 4,
        _ => return Err(FfError::unsupported("this colour mode of Photoshop")),
    };
    if !matches!(depth, 8 | 16) {
        return Err(FfError::unsupported("this colour depth of Photoshop"));
    }
    if channels < colours || channels > 56 || w == 0 || h == 0 || w > 300_000 || h > 300_000 {
        return Err(bad());
    }
    check_budget(w as u32, h as u32, 8, 3)?;
    b.part(4)?;
    let mut merged = true;
    let mut res = b.part(4)?;
    while res.0.len() >= 12 {
        res.take(4)?;
        let id = res.num(2)?;
        let name = res.num(1)?;
        res.take(name + 1 - name % 2)?;
        let mut data = res.part(4)?;
        if data.0.len() % 2 == 1 {
            let _ = res.take(1);
        }
        match id {
            1005 => {
                let v = data.num(4)? as f32 / 65536.0;
                pic.ppi = (v >= 1.0).then_some(v);
            }
            1039 => pic.icc = Some(data.0.to_vec()),
            1058 => pic.exif = Some(data.0.to_vec()),
            1057 => merged = data.take(5)?[4] != 0,
            _ => {}
        }
    }
    let layers = b.part(if large { 8 } else { 4 })?;
    let layered = !layers.0.is_empty();
    if !merged {
        return Err(FfError::unsupported(
            "Photoshop files saved without “Maximise compatibility”; they hold layers but no finished picture",
        ));
    }
    let size = depth / 8;
    let row = w * size;
    // Further channels are selections, of which the first is the transparency when there are layers.
    let alpha = layered && channels > colours;
    let need = colours + alpha as usize;
    let mut planes: Vec<Vec<u8>> = vec![];
    match b.num(2)? {
        0 => {
            for _ in 0..need {
                planes.push(b.take(row * h)?.to_vec());
            }
        }
        1 => {
            let wide = if large { 4 } else { 2 };
            let lengths = (0..channels * h).map(|_| b.num(wide)).collect::<Result<Vec<_>>>()?;
            for c in 0..need {
                let mut p = Vec::with_capacity(row * h);
                for n in &lengths[c * h..(c + 1) * h] {
                    let end = p.len() + row;
                    let mut r = Bytes(b.take(*n)?);
                    while p.len() < end && !r.0.is_empty() {
                        match r.num(1)? {
                            128 => {}
                            n if n < 128 => p.extend_from_slice(r.take(n + 1)?),
                            n => p.resize(p.len() + 257 - n, r.take(1)?[0]),
                        }
                    }
                    if p.len() != end {
                        return Err(bad());
                    }
                }
                planes.push(p);
            }
        }
        _ => return Err(FfError::unsupported("this compression of Photoshop")),
    }
    let (wide, high) = (w as u32, h as u32);
    let image = if colours == 4 {
        // Ink is stored inverted: 0 is full.
        let ink: Vec<u8> = (0..w * h)
            .flat_map(|i| [0, 1, 2, 3].map(|c| 255 - planes[c][i * size]))
            .collect();
        let (mut img, exact) = crate::jpeg::ink_to_colour(&ink, wide, high, pic.icc.take().as_deref())?;
        if let Some(a) = planes.get(4) {
            if let DynamicImage::ImageRgba8(i) = &mut img {
                i.pixels_mut().enumerate().for_each(|(n, p)| p[3] = a[n * size]);
            }
        }
        pic.warn(
            "cmyk-converted",
            if exact {
                "converted using the embedded profile"
            } else {
                "no profile found; colours are approximate"
            },
        );
        img
    } else {
        let of = |c: usize| if colours == 1 { 0 } else { c };
        if size == 2 {
            let at = |p: &[u8], i: usize| u16::from_be_bytes([p[i * 2], p[i * 2 + 1]]);
            ImageBuffer::from_fn(wide, high, |x, y| {
                let i = (y * wide + x) as usize;
                let a = if alpha { at(&planes[colours], i) } else { u16::MAX };
                image::Rgba([at(&planes[0], i), at(&planes[of(1)], i), at(&planes[of(2)], i), a])
            })
            .into()
        } else {
            RgbaImage::from_fn(wide, high, |x, y| {
                let i = (y * wide + x) as usize;
                let a = if alpha { planes[colours][i] } else { 255 };
                image::Rgba([planes[0][i], planes[of(1)][i], planes[of(2)][i], a])
            })
            .into()
        }
    };
    if colours == 1 {
        // A profile for grey values says nothing about colour.
        pic.icc = None;
    }
    if layered {
        pic.warn("layers-merged", "the finished picture stored in the file was used");
    }
    pic.touched = true;
    pic.frames.push(Frame { image, delay_ms: 0 });
    Ok(())
}
