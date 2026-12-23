//! Changes one letter in paragraphs of a file and changes it back, then compares pictures of the page:
//! `audit file.pdf [pages] [paragraphs per page]`. Prints one line of facts for each paragraph.
use ff_core::*;
use ff_pdf::{inspect, reflow, Doc, Pdfium};
use image::RgbaImage;

fn shot(d: &mut Doc, page: usize) -> Option<RgbaImage> {
    let b = d.save().ok()?;
    Pdfium::get().ok()?.open(b, None).ok()?.render(page, 96.0).ok()
}
/// Changed pixels inside and outside an area, given in points from the top left.
fn differ(a: &RgbaImage, b: &RgbaImage, area: &Area, k: f32) -> (usize, usize) {
    if a.dimensions() != b.dimensions() {
        return (usize::MAX, usize::MAX);
    }
    let (mut inside, mut outside) = (0, 0);
    for (x, y, p) in a.enumerate_pixels() {
        let q = b.get_pixel(x, y);
        if p.0.iter().zip(q.0).all(|(a, b)| a.abs_diff(b) < 48) {
            continue;
        }
        let (x, y) = (x as f32 / k, y as f32 / k);
        let near = x > area.x - 4.0 && y > area.y - 4.0 && x < area.x + area.w + 4.0 && y < area.y + area.h + 4.0;
        if near {
            inside += 1
        } else {
            outside += 1
        }
    }
    (inside, outside)
}
fn edit(d: &mut Doc, page: usize, b: &TextBlock, text: &str) -> Result<TextDraft> {
    let q = reflow::Request {
        page,
        block: b.index,
        linked: &[],
        old: &b.text,
        text,
        styles: &[],
        align: None,
        leading: None,
        area: None,
        substitute: false,
        push: false,
        fit: TextFit::Wrap,
        next: None,
    };
    reflow::edit_text(d, &q)
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let file = a[1].rsplit('/').next().unwrap_or_default().to_owned();
    let (pages, each) = (
        a.get(2).and_then(|n| n.parse().ok()).unwrap_or(2usize),
        a.get(3).and_then(|n| n.parse().ok()).unwrap_or(6usize),
    );
    let say = |kind: &str, more: String| println!("{kind}\t{file}\t{}", more.replace('\n', " "));
    let Ok(src) = std::fs::read(&a[1]) else { return };
    let Ok(d) = Doc::open(&src, None) else {
        return say("unreadable", String::new());
    };
    let k = 96.0 / 72.0;
    for page in 0..d.page_ids().len().min(pages) {
        let c = match inspect::page_content(&d, page) {
            Ok(c) => c,
            Err(e) => {
                say("page-failed", format!("{e:?}"));
                continue;
            }
        };
        let mut first = Doc::open(&src, None).unwrap();
        let Some(before) = shot(&mut first, page) else {
            say("not-drawn", String::new());
            continue;
        };
        if c.blocks.is_empty() {
            say("no-text", format!("p{page} pictures {}", c.images.len()));
        }
        let step = (c.blocks.len() / each).max(1);
        for b in c.blocks.iter().step_by(step).take(each) {
            let short: String = b.text.chars().take(50).collect();
            let at = format!(
                "p{page} b{}\t{}\t{short}",
                b.index,
                b.spans.first().map_or("", |s| &s.font)
            );
            if !b.blocked.is_empty() {
                say("blocked", format!("{at}\t{}", b.blocked));
                continue;
            }
            // Doubles a letter in the middle, which every subset must already hold.
            let chars: Vec<char> = b.text.chars().collect();
            let Some(m) = (chars.len() / 2..chars.len())
                .chain(0..chars.len() / 2)
                .find(|i| chars[*i].is_alphanumeric())
            else {
                continue;
            };
            let mut more = chars.clone();
            more.insert(m, chars[m]);
            let more: String = more.into_iter().collect();
            let mut d = Doc::open(&src, None).unwrap();
            let still = edit(&mut d, page, b, &b.text);
            let made = match edit(&mut d, page, b, &more) {
                Ok(t) => t,
                Err(e) => {
                    say("refused", format!("{at}\t{e:?}"));
                    continue;
                }
            };
            // Everything before the new letter stays; on the same line everything after moves by one distance.
            if let Ok(was) = still {
                let unit: usize = chars[..m].iter().map(|c| c.len_utf16()).sum();
                let place = |t: &TextDraft, u: usize| {
                    let l = t.lines.iter().position(|l| u >= l.from && u < l.to)?;
                    let q = &t.lines[l];
                    Some((l, q.x + q.chars.get(u - q.from)?[0], q.y))
                };
                let (mut early, mut late, mut wrapped) = (0.0f32, vec![], false);
                let n = b.text.encode_utf16().count();
                let hit = place(&was, unit).map(|p| p.0);
                for u in 0..n {
                    let (Some(p), Some(q)) = (
                        place(&was, u),
                        place(&made, if u > unit { u + chars[m].len_utf16() } else { u }),
                    ) else {
                        say("no-caret", format!("{at}\t{u}"));
                        break;
                    };
                    wrapped |= p.0 != q.0;
                    if u < unit {
                        early = early.max((q.1 - p.1).abs()).max((q.2 - p.2).abs());
                    } else if u > unit && Some(p.0) == hit && p.0 == q.0 {
                        late.push(q.1 - p.1);
                    }
                }
                let spread =
                    late.iter().copied().fold(f32::MIN, f32::max) - late.iter().copied().fold(f32::MAX, f32::min);
                let left = matches!(b.align, TextAlign::Left) && b.angle == 0.0;
                if wrapped {
                    say(
                        "wrapped",
                        format!("{at}\t{} -> {} lines", was.lines.len(), made.lines.len()),
                    );
                } else if left && early > 0.05 || b.align != TextAlign::Justify && spread > 0.05 {
                    say("moved", format!("{at}\tbefore {early:.2} after {spread:.2}"));
                }
            }
            let Some(now) = shot(&mut d, page) else {
                say("broken", at);
                continue;
            };
            let grown = Area {
                w: b.area.w * 1.3 + 30.0,
                h: b.area.h + 2.0 * b.leading.max(12.0),
                ..b.area
            };
            let (seen, spill) = differ(&before, &now, &grown, k);
            let again = inspect::page_content(&d, page).unwrap();
            let Some(b2) = again.blocks.iter().find(|x| x.text == more) else {
                let near = again.blocks.get(b.index).map_or("", |x| &x.text);
                if std::env::var_os("AUDIT_BLOCKS").is_some() {
                    for x in again
                        .blocks
                        .iter()
                        .filter(|x| (x.area.y - b.area.y).abs() < 3.0 * b.area.h)
                    {
                        println!(
                            "   {} {:?} {:?} lead {} {:?}",
                            x.index, x.text, x.area, x.leading, x.align
                        );
                    }
                }
                say("regrouped", format!("{at}\t{seen}/{spill}\t{near}"));
                continue;
            };
            let looks = |b: &TextBlock| {
                let mut v: Vec<_> = b
                    .spans
                    .iter()
                    .map(|s| {
                        format!(
                            "{} {:.1} {} {}{}{}{}",
                            s.font, s.size, s.colour, s.bold, s.italic, s.underline, s.strike
                        )
                    })
                    .collect();
                v.dedup();
                v
            };
            if looks(b) != looks(b2) {
                say("restyled", format!("{at}\t{:?} -> {:?}", looks(b), looks(b2)));
            }
            if seen == 0 {
                say("unseen", at.clone());
            }
            if let Ok(dir) = std::env::var("AUDIT_PAGES") {
                let _ = before.save(format!("{dir}/{file}-{page}-{}-a.png", b.index));
                let _ = now.save(format!("{dir}/{file}-{page}-{}-b.png", b.index));
            }
            if spill > 0 {
                say("spilled", format!("{at}\t{spill}"));
            }
            if let Err(e) = edit(&mut d, page, b2, &b.text) {
                say("one-way", format!("{at}\t{e:?}"));
                continue;
            }
            let Some(back) = shot(&mut d, page) else {
                say("broken", at);
                continue;
            };
            let (i, o) = differ(&before, &back, &grown, k);
            if let Ok(dir) = std::env::var("AUDIT_SHOTS") {
                let cut = |i: &RgbaImage| {
                    let (x, y) = (
                        (b.area.x * k - 12.0).max(0.0) as u32,
                        (b.area.y * k - 12.0).max(0.0) as u32,
                    );
                    let (w, h) = (
                        (grown.w.min(620.0) * k) as u32 + 24,
                        (b.area.h.min(110.0) * k) as u32 + 24,
                    );
                    image::imageops::crop_imm(i, x.min(i.width() - 1), y.min(i.height() - 1), w, h).to_image()
                };
                let v = [cut(&before), cut(&now), cut(&back)];
                let mut all = RgbaImage::from_pixel(v[0].width(), v[0].height() * 3 + 8, image::Rgba([255, 0, 0, 255]));
                for (n, i) in v.iter().enumerate() {
                    image::imageops::replace(&mut all, i, 0, (n as u32 * (i.height() + 4)) as i64);
                }
                let _ = all.save(format!("{dir}/{file}-{page}-{}.png", b.index));
            }
            let ink = (b.area.w * b.area.h * k * k / 12.0).max(20.0);
            if i + o > (0.03 * ink) as usize + 4 {
                let last = inspect::page_content(&d, page).unwrap();
                let rows = |b: &TextBlock| (b.lines, (b.area.w * 2.0) as i32);
                let moved = last
                    .blocks
                    .iter()
                    .find(|x| x.text == b.text)
                    .is_none_or(|x| rows(x) != rows(b));
                say(
                    if moved { "rewrapped" } else { "changed" },
                    format!("{at}\t{i} inside, {o} outside, of about {ink:.0}"),
                );
            } else {
                say("same", at);
            }
        }
    }
}
