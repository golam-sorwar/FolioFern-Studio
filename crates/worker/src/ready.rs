//! Reads a finished file back and compares it with what was asked for.
use crate::pipeline;
use exif::{Context, In, Tag};
use ff_core::{
    protocol::Input,
    ready::{name_pages, part, Needs, NeedsColour, NeedsMetadata, NeedsTurn, Standing, Verdict},
    *,
};
use ff_imaging::{decode, metadata, Picture};
use ff_pdf::{check, Doc, Pdfium};

/// Replaces steps that depend on the size of the picture by exact ones.
pub fn exact(op: &Operation, size: (u32, u32)) -> Result<Operation> {
    Ok(match op {
        Operation::CropToRatio { width, height, anchor } => {
            let [x, y, width, height] = part(size, (*width, *height), *anchor)?;
            Operation::Crop { x, y, width, height }
        }
        o => o.clone(),
    })
}

const DATES: [Tag; 6] = [
    Tag::DateTimeOriginal,
    Tag::DateTimeDigitized,
    Tag::OffsetTimeOriginal,
    Tag::OffsetTimeDigitized,
    Tag::SubSecTimeOriginal,
    Tag::SubSecTimeDigitized,
];
fn fields(raw: &[u8]) -> Vec<exif::Field> {
    exif::Reader::new().read_raw(raw.to_vec()).map_or(vec![], |e| {
        e.fields()
            .filter(|f| f.ifd_num == In::PRIMARY)
            .map(|f| exif::Field {
                tag: f.tag,
                ifd_num: f.ifd_num,
                value: f.value.clone(),
            })
            .collect()
    })
}
/// Leaves only the moment a photo was taken.
pub fn keep_date(p: &mut Picture) {
    let dates: Vec<_> = p
        .exif
        .take()
        .map_or(vec![], |raw| fields(&raw))
        .into_iter()
        .filter(|f| DATES.contains(&f.tag))
        .collect();
    // The original bytes may hold more, so they are never passed on as they are.
    p.touched = true;
    if !dates.iter().any(|f| f.tag == Tag::DateTimeOriginal) {
        p.warn("no-capture-date", "the photo doesn't say when it was taken");
        return;
    }
    let mut w = exif::experimental::Writer::new();
    dates.iter().for_each(|f| w.push_field(f));
    let mut out = std::io::Cursor::new(vec![]);
    p.exif = w.write(&mut out, false).ok().map(|()| out.into_inner());
}

#[derive(Default)]
struct Report(Vec<Verdict>);
impl Report {
    fn say(&mut self, check: &str, ok: bool, wanted: impl Into<String>, found: impl Into<String>) {
        self.put(
            check,
            if ok { Standing::Passed } else { Standing::Failed },
            wanted,
            found,
        );
    }
    fn put(&mut self, check: &str, state: Standing, wanted: impl Into<String>, found: impl Into<String>) {
        self.0.push(Verdict {
            check: check.into(),
            state,
            wanted: wanted.into(),
            found: found.into(),
        });
    }
}

/// Bytes with separators, because the last ones decide.
fn bytes(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out + " bytes"
}
fn list(v: &[String]) -> String {
    if v.is_empty() {
        "none".into()
    } else {
        v.join(", ")
    }
}

pub fn verify(i: &Input, needs: &Needs, quality: Option<u8>) -> Result<Vec<Verdict>> {
    let b = pipeline::read(i)?;
    let mut r = Report::default();
    if needs.kind == Kind::Pdf {
        document(&b, &i.name, needs, &mut r)?;
    } else {
        picture(&b, &i.name, needs, quality, &mut r)?;
    }
    if let Some(max) = needs.max_bytes {
        let n = b.len() as u64;
        r.say("bytes", n <= max, format!("at most {}", bytes(max)), bytes(n));
    }
    for s in &needs.review {
        r.put("person", Standing::Review, s.clone(), "");
    }
    Ok(r.0)
}

fn picture(b: &[u8], name: &str, n: &Needs, quality: Option<u8>, r: &mut Report) -> Result<()> {
    let ends = name.rsplit('.').next().unwrap_or("").to_lowercase();
    let label = match n.format {
        ImageFormat::Jpeg => "jpeg",
        ImageFormat::Avif => "avif",
        f => f.ext(),
    };
    let found = decode::sniff(b).map_or("unknown", |s| s.label());
    let same = found == label;
    let ending = ends == n.format.ext() || n.format == ImageFormat::Jpeg && ends == "jpeg";
    r.say(
        "format",
        same && ending,
        format!("{} with the ending .{}", label.to_uppercase(), n.format.ext()),
        format!("{} with the ending .{ends}", found.to_uppercase()),
    );
    let info = decode::inspect(b, name)?;
    let p = decode::decode(b, None)?;
    let (w, h) = p.size();
    r.say(
        "opens",
        p.orientation == 1,
        "opens and stands upright",
        if p.orientation == 1 {
            "yes"
        } else {
            "depends on a rotation mark"
        },
    );
    let near = |a: u32, b: u32| a == b;
    match (n.width, n.height) {
        (Some(x), Some(y)) if n.fit != ResizeMode::Fit => r.say(
            "pixels",
            near(w, x) && near(h, y),
            format!("{x} × {y}"),
            format!("{w} × {h}"),
        ),
        (Some(x), Some(y)) => r.say(
            "pixels",
            w <= x && h <= y && (w == x || h == y),
            format!("fits {x} × {y}"),
            format!("{w} × {h}"),
        ),
        (Some(x), None) => r.say("pixels", w == x, format!("{x} wide"), format!("{w} × {h}")),
        (None, Some(y)) => r.say("pixels", h == y, format!("{y} high"), format!("{w} × {h}")),
        _ => {}
    }
    if let Some(l) = n.longest {
        r.say(
            "longest",
            w.max(h) <= l,
            format!("at most {l} pixels"),
            format!("{w} × {h}"),
        );
    }
    if let (Some([a, c]), None) = (n.ratio, n.width.zip(n.height)) {
        // Whole pixels can miss an exact shape by one.
        let ok = (w as f32 - h as f32 * a / c).abs() <= 1.0 || (h as f32 - w as f32 * c / a).abs() <= 1.0;
        r.say("ratio", ok, format!("{a} to {c}"), format!("{w} × {h}"));
    }
    turn(n.turn, &[(w as f32, h as f32)], r);
    if let Some(ppi) = n.ppi {
        r.say(
            "density",
            info.ppi.is_some_and(|p| (p - ppi).abs() < 0.6),
            format!("{ppi} PPI"),
            info.ppi.map_or("not stated".into(), |p| format!("{p:.0} PPI")),
        );
    }
    if n.background.is_some() {
        r.say(
            "opaque",
            !p.has_alpha(),
            "no transparent areas",
            if p.has_alpha() { "transparent areas" } else { "none" },
        );
    }
    let rgba = p.image().to_rgba8();
    if n.replace_background {
        let want = n.background.as_deref().map(ff_imaging::geometry::colour).transpose()?;
        // The rim shows whether the background was replaced; hair and edges need a look.
        let rim = rgba
            .enumerate_pixels()
            .filter(|(x, y, _)| *x == 0 || *y == 0 || x + 1 == w);
        let (hit, all) = rim.fold((0u64, 0u64), |a, (_, _, p)| {
            let same = match want {
                Some(c) => (0..3).all(|i| p[i].abs_diff(c[i]) <= 12),
                None => p[3] < 20,
            };
            (a.0 + same as u64, a.1 + 1)
        });
        r.put(
            "background",
            Standing::Review,
            n.background
                .clone()
                .map_or("transparent".into(), |b| format!("even, {b}")),
            format!("{}% of the outer edge matches", hit * 100 / all.max(1)),
        );
    }
    match n.colour {
        NeedsColour::Any => {}
        NeedsColour::Srgb => {
            let named = info.profile.clone().unwrap_or_default();
            let plain = named.is_empty() || named.to_lowercase().contains("srgb");
            r.say(
                "colour",
                plain && info.channels >= 3,
                "colour, sRGB",
                match (plain, info.channels >= 3) {
                    (false, _) => named,
                    (_, false) => "grey".into(),
                    _ => "sRGB".into(),
                },
            );
        }
        NeedsColour::Grey => {
            let ok = rgba
                .pixels()
                .all(|p| p[0].abs_diff(p[1]) <= 3 && p[1].abs_diff(p[2]) <= 3);
            r.say("colour", ok, "grey", if ok { "grey" } else { "colour" });
        }
    }
    if n.metadata != NeedsMetadata::Keep {
        let raw = p.exif.as_deref();
        let tags = raw.map_or(vec![], fields);
        // Structure, not information about a person or place.
        let plain = [
            Tag::Orientation,
            Tag::ExifVersion,
            Tag::ColorSpace,
            Tag::ComponentsConfiguration,
            Tag::FlashpixVersion,
            Tag::XResolution,
            Tag::YResolution,
            Tag::ResolutionUnit,
            Tag::YCbCrPositioning,
        ];
        let dates = n.metadata == NeedsMetadata::KeepDate;
        let mut left: Vec<String> = metadata::list(b, raw).into_iter().filter(|m| m != "EXIF").collect();
        left.extend(
            tags.iter()
                .filter(|f| f.tag.context() != Context::Gps)
                .filter(|f| !plain.contains(&f.tag) && !(dates && DATES.contains(&f.tag)))
                .map(|f| f.tag.to_string()),
        );
        r.say("metadata", left.is_empty(), "no place, camera or names", list(&left));
        if dates {
            let day = tags.iter().find(|f| f.tag == Tag::DateTimeOriginal);
            // A photo that never had a date is for a person to judge, not a fault of the file.
            r.put(
                "date",
                if day.is_some() {
                    Standing::Passed
                } else {
                    Standing::Review
                },
                "capture date",
                day.map_or("the photo has none".into(), |f| f.display_value().to_string()),
            );
        }
    }
    if let Some(q) = n.min_quality {
        match quality {
            Some(v) => r.say("quality", v >= q, format!("at least {q}"), v.to_string()),
            None => r.put(
                "quality",
                Standing::Review,
                format!("at least {q}"),
                "can't be read from the file",
            ),
        }
    }
    Ok(())
}

fn turn(t: NeedsTurn, sizes: &[(f32, f32)], r: &mut Report) {
    let (wrong, name): (Vec<usize>, _) = match t {
        NeedsTurn::Any => return,
        NeedsTurn::Portrait => (
            (0..sizes.len()).filter(|i| sizes[*i].0 > sizes[*i].1).collect(),
            "upright",
        ),
        NeedsTurn::Landscape => (
            (0..sizes.len()).filter(|i| sizes[*i].1 > sizes[*i].0).collect(),
            "sideways",
        ),
    };
    r.say(
        "turn",
        wrong.is_empty(),
        name,
        match (wrong.is_empty(), sizes.len()) {
            (true, _) => name.into(),
            (_, 1) => "the other way".into(),
            _ => format!("the other way on {}", name_pages(&wrong)),
        },
    );
}

fn document(b: &[u8], name: &str, n: &Needs, r: &mut Report) -> Result<()> {
    let (magic, ending) = (b.starts_with(b"%PDF-"), name.to_lowercase().ends_with(".pdf"));
    r.say(
        "format",
        magic && ending,
        "PDF with the ending .pdf",
        match (magic, ending) {
            (true, true) => "PDF with the ending .pdf",
            (false, _) => "not a PDF",
            _ => "PDF with another ending",
        },
    );
    let doc = Doc::open(b, None)?;
    let view = Pdfium::get()?.open(b.to_vec(), None)?;
    let sizes: Vec<(f32, f32)> = (0..view.pages).map(|p| view.size(p)).collect::<Result<_>>()?;
    r.say("opens", !sizes.is_empty(), "opens without a password", "yes");
    let count = sizes.len() as u32;
    if n.min_pages.is_some() || n.max_pages.is_some() {
        r.say(
            "pages",
            n.min_pages.is_none_or(|m| count >= m) && n.max_pages.is_none_or(|m| count <= m),
            match (n.min_pages, n.max_pages) {
                (Some(a), Some(b)) if a == b => a.to_string(),
                (Some(a), Some(b)) => format!("{a} to {b}"),
                (Some(a), None) => format!("at least {a}"),
                (_, b) => format!("at most {}", b.unwrap_or_default()),
            },
            count.to_string(),
        );
    }
    let mm = |s: (f32, f32)| format!("{:.0} × {:.0} mm", s.0 / 72.0 * 25.4, s.1 / 72.0 * 25.4);
    if let Some([w, h]) = n.paper {
        let close = |a: f32, b: f32| (a - b).abs() <= 1.5;
        let odd: Vec<usize> = (0..sizes.len())
            .filter(|i| {
                let (a, b) = sizes[*i];
                !(close(a, w) && close(b, h) || close(a, h) && close(b, w))
            })
            .collect();
        r.say(
            "paper",
            odd.is_empty(),
            mm((w, h)),
            match odd.first() {
                None => mm((w, h)),
                Some(f) => format!("{} on {}", mm(sizes[*f]), name_pages(&odd)),
            },
        );
    }
    turn(n.turn, &sizes, r);
    let notes = check::pages(&doc);
    if let Some(min) = n.min_dpi {
        // Whole pixels round a little to either side.
        let low: Vec<usize> = (0..notes.len())
            .filter(|i| notes[*i].dpi.is_some_and(|d| d < min * 0.99))
            .collect();
        let least = notes.iter().filter_map(|p| p.dpi).fold(f32::MAX, f32::min);
        r.say(
            "dpi",
            low.is_empty(),
            format!("at least {min} DPI"),
            match (low.is_empty(), least < f32::MAX) {
                (_, false) => "no pictures".into(),
                (true, _) => format!("{least:.0} DPI or more"),
                _ => format!("{least:.0} DPI on {}", name_pages(&low)),
            },
        );
    }
    if !n.languages.is_empty() {
        let mut bare = vec![];
        for p in 0..view.pages {
            if view.text(p)?.plain().trim().is_empty() {
                bare.push(p);
            }
        }
        let state = match bare.len() {
            0 => Standing::Passed,
            // An empty or purely pictorial page has nothing to find.
            k if k < view.pages => Standing::Review,
            _ => Standing::Failed,
        };
        r.put(
            "text",
            state,
            "text can be searched",
            if bare.is_empty() {
                "on every page".into()
            } else {
                format!("nothing on {}", name_pages(&bare))
            },
        );
        r.put(
            "spelling",
            Standing::Review,
            "recognised words are right",
            "compare names and numbers yourself",
        );
    }
    if n.colour == NeedsColour::Grey {
        let mut tinted = vec![];
        for p in 0..view.pages {
            let i = view.render(p, 36.0)?;
            // JPEG leaves a trace of colour in grey areas.
            if i.pixels().any(|p| p[0].abs_diff(p[1]) > 10 || p[1].abs_diff(p[2]) > 10) {
                tinted.push(p);
            }
        }
        r.say(
            "colour",
            tinted.is_empty(),
            "grey",
            if tinted.is_empty() {
                "grey".into()
            } else {
                format!("colour on {}", name_pages(&tinted))
            },
        );
    }
    if n.metadata != NeedsMetadata::Keep {
        let c = check::check(b, None)?;
        let left: Vec<String> = c
            .findings
            .iter()
            .filter(|f| f.area == CheckArea::Privacy && f.level != Level::Good)
            .map(|f| match f.code.as_str() {
                "descriptive-data" => f.detail.clone(),
                o => o.replace('-', " "),
            })
            .collect();
        r.say(
            "metadata",
            left.is_empty(),
            "no names, programs or hidden parts",
            list(&left),
        );
    }
    Ok(())
}
