//! The box structure shared by HEIC and AVIF files: which items there are, how they belong together, and
//! how the finished picture must be turned. Every length comes from the file and is checked.
use ff_core::{FfError, Result};
use image::DynamicImage;
use std::collections::HashMap;

const MAX_ITEMS: usize = 20_000;

fn bad() -> FfError {
    FfError::damaged("the picture container")
}

/// A checked reader over part of the file.
#[derive(Clone, Copy)]
struct Bytes<'a>(&'a [u8]);
impl<'a> Bytes<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n).ok_or_else(bad)?;
        self.0 = b;
        Ok(a)
    }
    /// A big-endian number of 0 to 8 bytes.
    fn num(&mut self, n: usize) -> Result<u64> {
        Ok(self.take(n)?.iter().fold(0, |v, b| v << 8 | *b as u64))
    }
    fn version(&mut self) -> Result<(u8, u32)> {
        let v = self.num(4)? as u32;
        Ok(((v >> 24) as u8, v & 0xFF_FFFF))
    }
    /// The next box: its name and contents.
    fn next(&mut self) -> Result<Option<([u8; 4], Bytes<'a>)>> {
        if self.0.is_empty() {
            return Ok(None);
        }
        let whole = self.0.len() as u64;
        let mut n = self.num(4)?;
        let kind: [u8; 4] = self.take(4)?.try_into().map_err(|_| bad())?;
        let mut head = 8;
        if n == 1 {
            n = self.num(8)?;
            head = 16;
        }
        let n = if n == 0 { whole } else { n };
        let body = usize::try_from(n.checked_sub(head).ok_or_else(bad)?).map_err(|_| bad())?;
        Ok(Some((kind, Bytes(self.take(body)?))))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Property {
    Size(u32, u32),
    /// Quarter turns to the left.
    Turn(u8),
    /// Swaps top and bottom, or left and right when true.
    Mirror(bool),
    /// Width, height and offsets of the visible part, as fractions.
    Clip([u32; 8]),
    Profile(Vec<u8>),
    /// Primaries, transfer, matrix and whether the full range of numbers is used.
    Colour {
        primaries: u16,
        transfer: u16,
        matrix: u16,
        full: bool,
    },
    Depth(u8),
    Purpose(String),
    Other([u8; 4]),
}

#[derive(Debug, Default)]
struct Item {
    kind: [u8; 4],
    /// Data sits in the index itself rather than elsewhere in the file.
    inside: bool,
    parts: Vec<(u64, u64)>,
    properties: Vec<usize>,
    hidden: bool,
}

pub struct Container<'a> {
    file: &'a [u8],
    index: &'a [u8],
    pub primary: u32,
    items: HashMap<u32, Item>,
    properties: Vec<Property>,
    /// Kind of link, from, to.
    links: Vec<([u8; 4], u32, Vec<u32>)>,
}

/// Pictures put together from equal tiles, as phones store them.
pub struct Grid {
    pub columns: u32,
    pub width: u32,
    pub height: u32,
    pub tiles: Vec<u32>,
}

impl<'a> Container<'a> {
    pub fn read(file: &'a [u8]) -> Result<Self> {
        let mut c = Self {
            file,
            index: &[],
            primary: 0,
            items: HashMap::new(),
            properties: vec![],
            links: vec![],
        };
        let mut top = Bytes(file);
        let mut found = false;
        while let Ok(Some((k, mut b))) = top.next() {
            if &k == b"meta" {
                b.version()?;
                c.meta(b)?;
                found = true;
                break;
            }
        }
        if !found || !c.items.contains_key(&c.primary) {
            return Err(FfError::damaged("the file names no main picture"));
        }
        Ok(c)
    }

    fn meta(&mut self, mut b: Bytes<'a>) -> Result<()> {
        while let Some((k, mut x)) = b.next()? {
            match &k {
                b"pitm" => {
                    let (v, _) = x.version()?;
                    self.primary = x.num(if v == 0 { 2 } else { 4 })? as u32;
                }
                b"idat" => self.index = x.0,
                b"iinf" => {
                    let (v, _) = x.version()?;
                    x.num(if v == 0 { 2 } else { 4 })?;
                    while let Some((k, mut e)) = x.next()? {
                        if &k != b"infe" {
                            continue;
                        }
                        let (v, flags) = e.version()?;
                        if v < 2 {
                            continue;
                        }
                        let id = e.num(if v == 2 { 2 } else { 4 })? as u32;
                        e.num(2)?;
                        let kind = e.take(4)?.try_into().map_err(|_| bad())?;
                        let i = self.items.entry(id).or_default();
                        (i.kind, i.hidden) = (kind, flags & 1 == 1);
                        if self.items.len() > MAX_ITEMS {
                            return Err(bad());
                        }
                    }
                }
                b"iloc" => self.places(x)?,
                b"iprp" => self.described(x)?,
                b"iref" => {
                    let (v, _) = x.version()?;
                    let n = if v == 0 { 2 } else { 4 };
                    while let Some((k, mut e)) = x.next()? {
                        let from = e.num(n)? as u32;
                        let count = e.num(2)? as usize;
                        let to = (0..count).map(|_| Ok(e.num(n)? as u32)).collect::<Result<_>>()?;
                        self.links.push((k, from, to));
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn places(&mut self, mut x: Bytes) -> Result<()> {
        let (v, _) = x.version()?;
        let sizes = x.num(2)?;
        let size = |shift: u32| (sizes >> shift & 15) as usize;
        let (offset, length, base) = (size(12), size(8), size(4));
        let index = if v == 0 { 0 } else { size(0) };
        if [offset, length, base, index].iter().any(|n| ![0, 4, 8].contains(n)) {
            return Err(bad());
        }
        let wide = if v < 2 { 2 } else { 4 };
        let count = x.num(wide)? as usize;
        for _ in 0..count.min(MAX_ITEMS) {
            let id = x.num(wide)? as u32;
            let inside = v > 0 && x.num(2)? & 15 == 1;
            // Parts kept in another file are never followed.
            let elsewhere = x.num(2)? != 0;
            let start = x.num(base)?;
            let n = x.num(2)?;
            let mut parts = vec![];
            for _ in 0..n {
                x.num(index)?;
                let at = start.checked_add(x.num(offset)?).ok_or_else(bad)?;
                parts.push((at, x.num(length)?));
            }
            let i = self.items.entry(id).or_default();
            i.inside = inside;
            i.parts = if elsewhere { vec![] } else { parts };
        }
        Ok(())
    }

    fn described(&mut self, mut x: Bytes) -> Result<()> {
        while let Some((k, mut b)) = x.next()? {
            if &k == b"ipco" {
                while let Some((k, p)) = b.next()? {
                    self.properties.push(property(k, p)?);
                    if self.properties.len() > MAX_ITEMS {
                        return Err(bad());
                    }
                }
            } else if &k == b"ipma" {
                let (v, flags) = b.version()?;
                let count = b.num(4)?;
                for _ in 0..count.min(MAX_ITEMS as u64) {
                    let id = b.num(if v < 1 { 2 } else { 4 })? as u32;
                    let n = b.num(1)?;
                    let list = (0..n)
                        .map(|_| {
                            Ok(if flags & 1 == 1 {
                                b.num(2)? & 0x7FFF
                            } else {
                                b.num(1)? & 0x7F
                            } as usize)
                        })
                        .collect::<Result<Vec<_>>>()?;
                    self.items.entry(id).or_default().properties = list;
                }
            }
        }
        Ok(())
    }

    pub fn kind(&self, id: u32) -> [u8; 4] {
        self.items.get(&id).map_or([0; 4], |i| i.kind)
    }
    /// Numbered from 1 in the file; 0 means none.
    pub fn properties(&self, id: u32) -> impl Iterator<Item = &Property> {
        self.items
            .get(&id)
            .into_iter()
            .flat_map(|i| &i.properties)
            .filter_map(|n| self.properties.get(n.checked_sub(1)?))
    }
    pub fn size(&self, id: u32) -> Option<(u32, u32)> {
        self.properties(id).find_map(|p| match p {
            Property::Size(w, h) => Some((*w, *h)),
            _ => None,
        })
    }
    #[cfg(any(test, all(not(feature = "heif"), any(target_os = "macos", windows))))]
    pub fn depth(&self, id: u32) -> u8 {
        self.properties(id)
            .find_map(|p| match p {
                Property::Depth(d) => Some(*d),
                _ => None,
            })
            .unwrap_or(8)
    }
    pub fn data(&self, id: u32) -> Result<Vec<u8>> {
        let i = self.items.get(&id).ok_or_else(bad)?;
        let from = if i.inside { self.index } else { self.file };
        let mut out = vec![];
        for (at, n) in &i.parts {
            let at = usize::try_from(*at).map_err(|_| bad())?;
            let n = if *n == 0 {
                from.len().saturating_sub(at)
            } else {
                usize::try_from(*n).map_err(|_| bad())?
            };
            let part = from.get(at..at.checked_add(n).ok_or_else(bad)?).ok_or_else(bad)?;
            if out.len() + part.len() > from.len() {
                return Err(bad());
            }
            out.extend_from_slice(part);
        }
        if out.is_empty() {
            return Err(FfError::damaged("part of the picture is missing"));
        }
        Ok(out)
    }
    /// What `id` is made from (`dimg`), or the items that describe it (`auxl`, `cdsc`, `thmb`).
    fn linked(&self, kind: &[u8; 4], id: u32) -> Vec<u32> {
        if kind == b"dimg" {
            return self
                .links
                .iter()
                .find(|l| &l.0 == kind && l.1 == id)
                .map(|l| l.2.clone())
                .unwrap_or_default();
        }
        self.links
            .iter()
            .filter(|l| &l.0 == kind && l.2.contains(&id))
            .map(|l| l.1)
            .collect()
    }
    /// The picture holding the transparency of `id`.
    pub fn alpha(&self, id: u32) -> Option<u32> {
        self.linked(b"auxl", id).into_iter().find(|a| {
            self.properties(*a).any(|p| {
                matches!(p, Property::Purpose(s)
                    if s == "urn:mpeg:mpegB:cicp:systems:auxiliary:alpha" || s == "urn:mpeg:hevc:2015:auxid:1")
            })
        })
    }
    /// Colour was multiplied with transparency before saving.
    pub fn premultiplied(&self, id: u32) -> bool {
        self.links.iter().any(|l| &l.0 == b"prem" && l.1 == id)
    }
    pub fn exif(&self) -> Option<Vec<u8>> {
        let own = self.linked(b"cdsc", self.primary);
        let id = own.into_iter().find(|i| &self.kind(*i) == b"Exif")?;
        let d = self.data(id).ok()?;
        // Starts with the distance to the TIFF header.
        let skip = u32::from_be_bytes(d.get(..4)?.try_into().ok()?) as usize;
        let t = d.get(4usize.checked_add(skip)?..)?;
        let t = t.strip_prefix(b"Exif\0\0").unwrap_or(t);
        (t.starts_with(b"II*\0") || t.starts_with(b"MM\0*")).then(|| t.to_vec())
    }
    /// Whole pictures a person could choose from, without tiles, transparency and previews.
    pub fn pictures(&self) -> usize {
        let part = |id: &u32| {
            self.links
                .iter()
                .any(|l| (&l.0 == b"dimg" && l.2.contains(id)) || ([*b"auxl", *b"thmb"].contains(&l.0) && l.1 == *id))
        };
        self.items
            .iter()
            .filter(|(id, i)| [*b"hvc1", *b"av01", *b"grid", *b"iovl"].contains(&i.kind) && !i.hidden && !part(id))
            .count()
    }
    /// Whether a second picture says how much brighter an HDR screen may show parts of the first.
    pub fn gain_map(&self) -> bool {
        self.items.iter().any(|(id, i)| {
            &i.kind == b"tmap"
                || self.linked(b"auxl", self.primary).contains(id)
                    && self
                        .properties(*id)
                        .any(|p| matches!(p, Property::Purpose(s) if s.to_lowercase().contains("hdrgainmap")))
        })
    }
    /// Whether the file also holds pictures that follow each other.
    #[cfg(any(feature = "heif", target_os = "macos", windows))]
    pub fn moves(&self) -> bool {
        let mut top = Bytes(self.file);
        while let Ok(Some((k, _))) = top.next() {
            if &k == b"moov" {
                return true;
            }
        }
        false
    }
    pub fn grid(&self, id: u32) -> Result<Option<Grid>> {
        if &self.kind(id) != b"grid" {
            return Ok(None);
        }
        let d = self.data(id)?;
        let mut b = Bytes(&d);
        b.num(1)?;
        let wide = if b.num(1)? & 1 == 1 { 4 } else { 2 };
        let (rows, columns) = (b.num(1)? as u32 + 1, b.num(1)? as u32 + 1);
        let (width, height) = (b.num(wide)? as u32, b.num(wide)? as u32);
        let tiles = self.linked(b"dimg", id);
        if tiles.len() != (rows * columns) as usize || width == 0 || height == 0 {
            return Err(bad());
        }
        Ok(Some(Grid {
            columns,
            width,
            height,
            tiles,
        }))
    }
    /// Size as a person sees it, after clipping and turning.
    #[cfg(any(test, all(not(feature = "heif"), any(target_os = "macos", windows))))]
    pub fn shown(&self, id: u32) -> Option<(u32, u32)> {
        let (mut w, mut h) = self.size(id)?;
        for p in self.properties(id) {
            match p {
                Property::Clip(c) => (_, _, w, h) = clip(c, w, h).unwrap_or((0, 0, w, h)),
                Property::Turn(n) if n % 2 == 1 => std::mem::swap(&mut w, &mut h),
                _ => {}
            }
        }
        Some((w, h))
    }
    /// Clips, turns and mirrors in the order the file asks for.
    pub fn arrange(&self, id: u32, mut img: DynamicImage) -> DynamicImage {
        for p in self.properties(id) {
            img = match p {
                Property::Clip(c) => match clip(c, img.width(), img.height()) {
                    Some((x, y, w, h)) => img.crop_imm(x, y, w, h),
                    None => img,
                },
                Property::Turn(1) => img.rotate270(),
                Property::Turn(2) => img.rotate180(),
                Property::Turn(3) => img.rotate90(),
                Property::Mirror(false) => img.flipv(),
                Property::Mirror(true) => img.fliph(),
                _ => img,
            };
        }
        img
    }
}

/// Pictures that follow each other: where each one is stored and how long it stays.
#[derive(Default)]
pub struct Track<'a> {
    id: u32,
    /// The track whose transparency this one holds.
    alpha_of: Option<u32>,
    pictures: bool,
    scale: u64,
    /// Length of one turn and of the whole, in units of the file, and whether it starts again.
    turn: Option<(u64, bool)>,
    whole: Option<u64>,
    pub size: (u32, u32),
    pub kind: [u8; 4],
    pub properties: Vec<Property>,
    pub premultiplied: bool,
    pub parts: Vec<&'a [u8]>,
    pub delays_ms: Vec<u32>,
}
impl Track<'_> {
    /// How often it plays, 0 meaning without end.
    pub fn plays(&self) -> u32 {
        match (self.turn, self.whole) {
            (Some((turn, true)), Some(whole)) if turn > 0 => u32::try_from(whole.div_ceil(turn)).unwrap_or(0),
            (Some((_, false)), _) => 1,
            _ => 0,
        }
    }
}

/// The animation of a file and its transparency, if it has one.
pub fn animation(file: &[u8]) -> Result<Option<(Track<'_>, Option<Track<'_>>)>> {
    let mut top = Bytes(file);
    let mut tracks = vec![];
    while let Ok(Some((k, mut b))) = top.next() {
        if &k != b"moov" {
            continue;
        }
        while let Some((k, t)) = b.next()? {
            if &k == b"trak" && tracks.len() < 16 {
                tracks.push(track(file, t)?);
            }
        }
        break;
    }
    let Some(at) = tracks.iter().position(|t| t.pictures && t.alpha_of.is_none()) else {
        return Ok(None);
    };
    let main = tracks.swap_remove(at);
    let alpha = tracks.into_iter().find(|t| t.alpha_of == Some(main.id));
    Ok(Some((main, alpha)))
}

fn track<'a>(file: &'a [u8], mut b: Bytes<'a>) -> Result<Track<'a>> {
    let mut t = Track::default();
    let (mut sizes, mut starts, mut runs, mut times) = (vec![], vec![], vec![], vec![]);
    // The boxes wanted here have names of their own, whatever they lie in.
    let mut open = vec![];
    loop {
        let Some((k, mut x)) = b.next()? else {
            match open.pop() {
                Some(outer) => b = outer,
                None => break,
            }
            continue;
        };
        let count = |x: &mut Bytes| -> Result<usize> {
            let n = x.num(4)? as usize;
            if n > MAX_ITEMS {
                return Err(bad());
            }
            Ok(n)
        };
        match &k {
            b"edts" | b"mdia" | b"minf" | b"stbl" => {
                open.push(b);
                b = x;
            }
            b"tkhd" => {
                let (v, _) = x.version()?;
                let wide = if v == 1 { 8 } else { 4 };
                x.take(2 * wide)?;
                t.id = x.num(4)? as u32;
                x.num(4)?;
                let d = x.num(wide)?;
                // All ones stand for an unknown or endless length.
                t.whole = (d != u64::MAX >> (64 - 8 * wide)).then_some(d);
            }
            b"tref" => {
                while let Some((k, mut r)) = x.next()? {
                    match &k {
                        b"auxl" => t.alpha_of = Some(r.num(4)? as u32),
                        b"prem" => t.premultiplied = true,
                        _ => {}
                    }
                }
            }
            b"elst" => {
                let (v, flags) = x.version()?;
                if count(&mut x)? == 1 {
                    t.turn = Some((x.num(if v == 1 { 8 } else { 4 })?, flags & 1 == 1));
                }
            }
            b"mdhd" => {
                let (v, _) = x.version()?;
                x.take(if v == 1 { 16 } else { 8 })?;
                t.scale = x.num(4)?;
            }
            b"hdlr" => {
                x.take(8)?;
                t.pictures = x.take(4)? == b"pict";
            }
            b"stsd" => {
                x.take(8)?;
                if let Some((kind, mut e)) = x.next()? {
                    t.kind = kind;
                    e.take(24)?;
                    t.size = (e.num(2)? as u32, e.num(2)? as u32);
                    e.take(50)?;
                    while let Some((k, p)) = e.next()? {
                        t.properties.push(property(k, p)?);
                    }
                }
            }
            b"stts" => {
                x.version()?;
                for _ in 0..count(&mut x)? {
                    let (n, d) = (x.num(4)? as usize, x.num(4)?);
                    if times.len() + n > MAX_ITEMS {
                        return Err(bad());
                    }
                    times.extend(std::iter::repeat_n(d, n));
                }
            }
            b"stsz" => {
                x.version()?;
                let same = x.num(4)? as usize;
                for _ in 0..count(&mut x)? {
                    sizes.push(if same > 0 { same } else { x.num(4)? as usize });
                }
            }
            b"stsc" => {
                x.version()?;
                for _ in 0..count(&mut x)? {
                    runs.push((x.num(4)?, x.num(4)? as usize));
                    x.num(4)?;
                }
            }
            b"stco" | b"co64" => {
                x.version()?;
                for _ in 0..count(&mut x)? {
                    starts.push(x.num(if &k == b"stco" { 4 } else { 8 })?);
                }
            }
            _ => {}
        }
    }
    let mut left = sizes.iter();
    'all: for (n, at) in starts.iter().enumerate() {
        let each = runs.iter().rev().find(|r| r.0 <= n as u64 + 1).map_or(0, |r| r.1);
        let mut at = usize::try_from(*at).map_err(|_| bad())?;
        for _ in 0..each {
            let Some(size) = left.next() else { break 'all };
            let end = at.checked_add(*size).ok_or_else(bad)?;
            t.parts.push(file.get(at..end).ok_or_else(bad)?);
            at = end;
        }
    }
    if t.parts.len() != sizes.len() || times.len() != sizes.len() {
        return Err(bad());
    }
    // Rounding is carried on, so the whole keeps its length.
    let (mut sum, mut shown) = (0u64, 0u64);
    for d in times {
        sum = sum.saturating_add(d);
        let now = (sum as u128 * 1000 + t.scale as u128 / 2) / t.scale.max(1) as u128;
        let now = u64::try_from(now).map_err(|_| bad())?;
        t.delays_ms
            .push(u32::try_from(now.saturating_sub(shown)).map_err(|_| bad())?);
        shown = now;
    }
    Ok(t)
}

/// The visible part in whole pixels. None when the numbers make no sense.
fn clip(c: &[u32; 8], w: u32, h: u32) -> Option<(u32, u32, u32, u32)> {
    let part = |n: u32, d: u32| (d != 0).then(|| n as f64 / d as f64);
    let signed = |n: u32, d: u32| (d != 0).then(|| n as i32 as f64 / d as f64);
    let (cw, ch) = (part(c[0], c[1])?, part(c[2], c[3])?);
    let (ox, oy) = (signed(c[4], c[5])?, signed(c[6], c[7])?);
    let (x, y) = ((w as f64 - cw) / 2.0 + ox, (h as f64 - ch) / 2.0 + oy);
    let ok = cw >= 1.0 && ch >= 1.0 && x >= 0.0 && y >= 0.0 && x + cw <= w as f64 && y + ch <= h as f64;
    ok.then_some((x as u32, y as u32, cw as u32, ch as u32))
}

fn property(kind: [u8; 4], mut p: Bytes) -> Result<Property> {
    Ok(match &kind {
        b"ispe" => {
            p.version()?;
            Property::Size(p.num(4)? as u32, p.num(4)? as u32)
        }
        b"irot" => Property::Turn(p.num(1)? as u8 & 3),
        b"imir" => Property::Mirror(p.num(1)? & 1 == 1),
        b"clap" => {
            let mut c = [0; 8];
            for v in &mut c {
                *v = p.num(4)? as u32;
            }
            Property::Clip(c)
        }
        b"pixi" => {
            p.version()?;
            let n = p.num(1)?;
            Property::Depth(if n == 0 { 8 } else { p.num(1)? as u8 })
        }
        b"auxC" => {
            p.version()?;
            let end = p.0.iter().position(|b| *b == 0).unwrap_or(p.0.len());
            Property::Purpose(String::from_utf8_lossy(&p.0[..end]).into_owned())
        }
        b"colr" => match p.take(4)? {
            b"prof" | b"rICC" => Property::Profile(p.0.to_vec()),
            b"nclx" => Property::Colour {
                primaries: p.num(2)? as u16,
                transfer: p.num(2)? as u16,
                matrix: p.num(2)? as u16,
                full: p.num(1)? & 128 != 0,
            },
            _ => Property::Other(kind),
        },
        _ => Property::Other(kind),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_container_tells_size_depth_and_turning_without_decoding() {
        let read = |f: &str| std::fs::read(format!("{}/tests/made/{f}", env!("CARGO_MANIFEST_DIR"))).unwrap();
        let facts = |f: &str| {
            let b = read(f);
            let c = Container::read(&b).unwrap();
            let p = c.primary;
            (c.size(p), c.shown(p), c.depth(p), c.alpha(p).is_some(), c.pictures())
        };
        let s = Some((96, 64));
        assert_eq!(facts("plain.heic"), (s, s, 8, false, 1));
        assert_eq!(facts("alpha.heic"), (s, s, 8, true, 1));
        assert_eq!(facts("turned.avif"), (s, Some((64, 96)), 8, false, 1));
        assert_eq!(facts("full-ten.avif"), (s, s, 10, false, 1));
        assert_eq!(facts("grid.avif"), (Some((256, 128)), Some((256, 128)), 8, false, 1));
        // A quarter cut off each side, as fractions.
        assert_eq!(clip(&[48, 1, 64, 2, 0, 1, 0, 1], 96, 64), Some((24, 16, 48, 32)));
        assert_eq!(clip(&[97, 1, 64, 1, 0, 1, 0, 1], 96, 64), None);
        assert_eq!(clip(&[1, 0, 1, 0, 1, 0, 1, 0], 96, 64), None);
    }
}
