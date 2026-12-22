//! AVIF pictures, decoded with the same code on every system.
use crate::{
    bmff::{Container, Property},
    decode::check_budget,
    Frame, Picture,
};
use ff_core::{FfError, Result};
use image::{DynamicImage, GenericImage, ImageBuffer};
use re_rav1d::{
    include::dav1d::{
        data::Dav1dData,
        dav1d::{Dav1dContext, Dav1dSettings},
        headers::{DAV1D_PIXEL_LAYOUT_I400, DAV1D_PIXEL_LAYOUT_I420, DAV1D_PIXEL_LAYOUT_I422},
        picture::Dav1dPicture,
    },
    src::lib::*,
};
use std::ptr::NonNull;

fn broken() -> FfError {
    FfError::damaged("the AVIF picture")
}

/// Brightness and colour planes as numbers of `bits` bits, without padding.
struct Planes {
    w: usize,
    h: usize,
    bits: u32,
    /// Halved across, halved down.
    half: (bool, bool),
    /// One plane for grey pictures, otherwise three.
    p: Vec<Vec<u16>>,
    primaries: u16,
    transfer: u16,
    matrix: u16,
    full: bool,
}

/// Closes the decoder and frees its picture on every way out.
struct Decoder(Option<Dav1dContext>);
impl Drop for Decoder {
    fn drop(&mut self) {
        // SAFETY: the context came from `dav1d_open` and is closed once.
        unsafe { dav1d_close(Some(NonNull::from(&mut self.0))) };
    }
}
struct Held(Dav1dPicture);
impl Drop for Held {
    fn drop(&mut self) {
        // SAFETY: a default or filled picture may be released once.
        unsafe { dav1d_picture_unref(Some(NonNull::from(&mut self.0))) };
    }
}

fn planes(data: &[u8], limit: u32) -> Result<Planes> {
    let ok = |r: re_rav1d::Dav1dResult| if r.0 == 0 { Ok(()) } else { Err(broken()) };
    // SAFETY: the calls follow the order the decoder documents. `data` outlives the call that copies it, the
    // context and picture are released by the guards above, a logger of zeros is the documented way to have none, and every plane is read within the size, stride and
    // depth the decoder reports for it.
    unsafe {
        let mut s = std::mem::MaybeUninit::<Dav1dSettings>::uninit();
        dav1d_default_settings(NonNull::from(&mut s).cast());
        let mut s = s.assume_init();
        // One thread: a still picture is quick, and a fault in a helper thread would leave this one waiting.
        s.n_threads = 1;
        s.max_frame_delay = 1;
        s.all_layers = 0;
        s.frame_size_limit = limit;
        // A damaged file is reported by the return value; nothing is printed.
        s.logger = std::mem::zeroed();
        let mut d = Decoder(None);
        ok(dav1d_open(Some(NonNull::from(&mut d.0)), Some(NonNull::from(&mut s))))?;
        let mut input = Dav1dData::default();
        let room = dav1d_data_create(Some(NonNull::from(&mut input)), data.len());
        if room.is_null() {
            return Err(broken());
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), room, data.len());
        let mut pic = Held(Dav1dPicture::default());
        let mut got = false;
        // The whole picture is in one piece, but the decoder may ask to be emptied before it takes everything.
        for _ in 0..64 {
            if input.sz > 0 {
                let r = dav1d_send_data(d.0, Some(NonNull::from(&mut input)));
                if r.0 != 0 && r.0 != -AGAIN {
                    dav1d_data_unref(Some(NonNull::from(&mut input)));
                    return Err(broken());
                }
            }
            let r = dav1d_get_picture(d.0, Some(NonNull::from(&mut pic.0)));
            if r.0 == 0 {
                got = true;
                break;
            }
            if r.0 != -AGAIN || input.sz == 0 {
                break;
            }
        }
        dav1d_data_unref(Some(NonNull::from(&mut input)));
        if !got {
            return Err(broken());
        }
        let p = &pic.0;
        let (w, h) = (p.p.w.max(0) as usize, p.p.h.max(0) as usize);
        let head = p.seq_hdr.ok_or_else(broken)?.as_ref();
        let (grey, half) = match p.p.layout {
            DAV1D_PIXEL_LAYOUT_I400 => (true, (false, false)),
            DAV1D_PIXEL_LAYOUT_I420 => (false, (true, true)),
            DAV1D_PIXEL_LAYOUT_I422 => (false, (true, false)),
            _ => (false, (false, false)),
        };
        let mut out = vec![];
        for i in 0..if grey { 1 } else { 3 } {
            let from = p.data[i].ok_or_else(broken)?.as_ptr().cast::<u8>();
            let stride = p.stride[(i > 0) as usize];
            let (pw, ph) = if i == 0 {
                (w, h)
            } else {
                (w.div_ceil(1 + half.0 as usize), h.div_ceil(1 + half.1 as usize))
            };
            let mut v = Vec::with_capacity(pw * ph);
            for y in 0..ph {
                let row = from.offset(y as isize * stride);
                if p.p.bpc == 8 {
                    v.extend(std::slice::from_raw_parts(row, pw).iter().map(|b| *b as u16));
                } else {
                    v.extend_from_slice(std::slice::from_raw_parts(row.cast::<u16>(), pw));
                }
            }
            out.push(v);
        }
        Ok(Planes {
            w,
            h,
            bits: p.p.bpc.clamp(8, 16) as u32,
            half,
            p: out,
            primaries: head.pri as u16,
            transfer: head.trc as u16,
            matrix: head.mtrx as u16,
            full: head.color_range != 0,
        })
    }
}
/// `EAGAIN`, which the decoder returns negated.
const AGAIN: i32 = if cfg!(target_os = "macos") { 35 } else { 11 };

impl Planes {
    /// Red, green and blue as fractions, for one row.
    fn row(&self, y: usize, out: &mut Vec<[f32; 3]>) {
        out.clear();
        let max = ((1u32 << self.bits) - 1) as f32;
        let step = (1u32 << (self.bits - 8)) as f32;
        let (y0, ys, cs) = if self.full {
            (0.0, 1.0 / max, 1.0 / max)
        } else {
            (16.0 * step, 1.0 / (219.0 * step), 1.0 / (224.0 * step))
        };
        let mid = 128.0 * step;
        let light = &self.p[0][y * self.w..(y + 1) * self.w];
        if self.p.len() < 3 {
            out.extend(light.iter().map(|v| [((*v as f32 - y0) * ys).clamp(0.0, 1.0); 3]));
            return;
        }
        let cw = self.w.div_ceil(1 + self.half.0 as usize);
        let ch = self.h.div_ceil(1 + self.half.1 as usize);
        // Colour between two samples is blended, so edges of colour don't show steps.
        let near = |at: usize, half: bool, n: usize| {
            if !half {
                return (at, at, 0.0);
            }
            let f = (at as f32 - 0.5) / 2.0;
            let a = f.floor();
            (a.max(0.0) as usize, ((a + 1.0) as usize).min(n - 1), f - a)
        };
        let (r0, r1, fy) = near(y, self.half.1, ch);
        let chroma = |p: usize, x: usize| {
            let (c0, c1, fx) = near(x, self.half.0, cw);
            let at = |r: usize, c: usize| self.p[p][r * cw + c] as f32;
            let a = at(r0, c0) * (1.0 - fx) + at(r0, c1) * fx;
            let b = at(r1, c0) * (1.0 - fx) + at(r1, c1) * fx;
            a * (1.0 - fy) + b * fy
        };
        // Weights of red and blue in brightness.
        let (kr, kb) = match self.matrix {
            1 => (0.2126, 0.0722),
            4 => (0.30, 0.11),
            7 => (0.212, 0.087),
            9 | 10 => (0.2627, 0.0593),
            _ => (0.299, 0.114),
        };
        let kg = 1.0 - kr - kb;
        for (x, l) in light.iter().enumerate() {
            let c = |v: f32| v.clamp(0.0, 1.0);
            if self.matrix == 0 {
                // The planes hold green, blue and red themselves.
                let s = |v: f32| c((v - y0) * ys);
                out.push([s(chroma(2, x)), s(*l as f32), s(chroma(1, x))]);
                continue;
            }
            let l = (*l as f32 - y0) * ys;
            let (cb, cr) = ((chroma(1, x) - mid) * cs, (chroma(2, x) - mid) * cs);
            if self.matrix == 8 {
                let t = l - cb;
                out.push([c(t + cr), c(l + cb), c(t - cr)]);
                continue;
            }
            let r = l + 2.0 * (1.0 - kr) * cr;
            let b = l + 2.0 * (1.0 - kb) * cb;
            out.push([c(r), c((l - kr * r - kb * b) / kg), c(b)]);
        }
    }
}

/// One coded picture, or the tiles of a larger one, before turning. Eight bits stay eight bits.
fn whole(c: &Container, id: u32) -> Result<(DynamicImage, Option<[u16; 2]>)> {
    if let Some(g) = c.grid(id)? {
        check_budget(g.width, g.height, 8, 2)?;
        let mut out: Option<DynamicImage> = None;
        let mut colour = None;
        let mut tile = (0, 0);
        for (n, t) in g.tiles.iter().enumerate() {
            if c.grid(*t)?.is_some() {
                return Err(broken());
            }
            let (img, found) = whole(c, *t)?;
            let into = out.get_or_insert_with(|| {
                tile = (img.width(), img.height());
                colour = found;
                match &img {
                    DynamicImage::ImageRgba16(_) => DynamicImage::ImageRgba16(ImageBuffer::new(g.width, g.height)),
                    _ => DynamicImage::ImageRgba8(ImageBuffer::new(g.width, g.height)),
                }
            });
            let (x, y) = (n as u32 % g.columns * tile.0, n as u32 / g.columns * tile.1);
            if (img.width(), img.height()) != tile || x >= g.width || y >= g.height {
                return Err(broken());
            }
            // The last column and row may reach past the picture.
            let part = img.crop_imm(0, 0, tile.0.min(g.width - x), tile.1.min(g.height - y));
            match (into, part) {
                (DynamicImage::ImageRgba8(o), DynamicImage::ImageRgba8(p)) => o.copy_from(&p, x, y),
                (DynamicImage::ImageRgba16(o), DynamicImage::ImageRgba16(p)) => o.copy_from(&p, x, y),
                _ => return Err(broken()),
            }
            .map_err(|_| broken())?;
        }
        return Ok((out.ok_or_else(broken)?, colour));
    }
    if &c.kind(id) != b"av01" {
        return Err(FfError::unsupported("this kind of AVIF picture"));
    }
    let (w, h) = c.size(id).ok_or_else(broken)?;
    check_budget(w, h, 8, 3)?;
    let mut p = planes(&c.data(id)?, w.saturating_mul(h))?;
    if (p.w, p.h) != (w as usize, h as usize) {
        return Err(broken());
    }
    // What the container says about colour comes before what the picture data says.
    for x in c.properties(id) {
        if let Property::Colour {
            primaries,
            transfer,
            matrix,
            full,
        } = x
        {
            (p.primaries, p.transfer, p.matrix, p.full) = (*primaries, *transfer, *matrix, *full);
        }
    }
    let mut row = Vec::with_capacity(p.w);
    macro_rules! fill {
        ($t:ty, $kind:path) => {{
            let max = <$t>::MAX as f32;
            let mut v: Vec<$t> = Vec::with_capacity(p.w * p.h * 4);
            for y in 0..p.h {
                p.row(y, &mut row);
                for c in &row {
                    v.extend(c.map(|c| (c * max + 0.5) as $t));
                    v.push(<$t>::MAX);
                }
            }
            $kind(ImageBuffer::from_raw(w, h, v).ok_or_else(broken)?)
        }};
    }
    let img = if p.bits == 8 {
        fill!(u8, DynamicImage::ImageRgba8)
    } else {
        fill!(u16, DynamicImage::ImageRgba16)
    };
    Ok((img, Some([p.primaries, p.transfer])))
}

pub fn decode(bytes: &[u8], pic: &mut Picture) -> Result<()> {
    let c = Container::read(bytes)?;
    let id = c.primary;
    let (mut img, colour) = whole(&c, id)?;
    if let Some(a) = c.alpha(id) {
        let (mask, _) = whole(&c, a)?;
        if (mask.width(), mask.height()) != (img.width(), img.height()) {
            return Err(broken());
        }
        let over = c.premultiplied(id);
        macro_rules! apply {
            ($i:expr, $m:expr, $t:ty) => {
                for (p, m) in $i.pixels_mut().zip($m.pixels()) {
                    p[3] = m[0];
                    if over && m[0] != 0 {
                        for c in 0..3 {
                            p[c] = ((p[c] as u64 * <$t>::MAX as u64) / m[0] as u64).min(<$t>::MAX as u64) as $t;
                        }
                    }
                }
            };
        }
        match &mut img {
            DynamicImage::ImageRgba8(i) => apply!(i, mask.to_rgba8(), u8),
            DynamicImage::ImageRgba16(i) => apply!(i, mask.to_rgba16(), u16),
            _ => {}
        }
    }
    let colour = c
        .properties(id)
        .find_map(|p| match p {
            Property::Colour {
                primaries, transfer, ..
            } => Some([*primaries, *transfer]),
            _ => None,
        })
        .or(colour);
    pic.icc = c.properties(id).find_map(|p| match p {
        Property::Profile(p) => Some(p.clone()),
        _ => None,
    });
    if let Some([primaries, transfer]) = colour {
        if matches!(transfer, 16 | 18) {
            pic.warn("hdr-not-tone-mapped", "HDR brightness is not tone mapped");
        } else if pic.icc.is_none() {
            pic.icc = crate::metadata::named_profile(primaries, transfer);
        }
    }
    pic.exif = c.exif();
    pic.ppi = pic.exif.as_deref().and_then(crate::metadata::exif_ppi);
    if c.pictures() > 1 {
        pic.warn("primary-image-only", format!("{} pictures in the file", c.pictures()));
    }
    pic.frames.push(Frame {
        // The turn belongs to the container, so nothing is left to do for the orientation in the details.
        image: c.arrange(id, img),
        delay_ms: 0,
    });
    Ok(())
}
