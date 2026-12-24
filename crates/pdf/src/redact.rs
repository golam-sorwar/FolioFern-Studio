//! Permanent redaction by reconstruction, and removal of hidden or active content.
use crate::{
    doc::{name, Doc},
    images, Pdfium,
};
use ff_core::{pages::parse_set, Area, FfError, RedactMark, RepeatMark, Result, SensitiveHit, SensitiveKind};
use image::DynamicImage;
use lopdf::{Dictionary, Object};

/// Padding in points around each mark, covering antialiased edges.
const PAD: f32 = 1.0;

/// Every area to remove: single marks, the same place on several pages, and whole pages.
pub fn marks(source: &[u8], single: &[RedactMark], repeat: &[RepeatMark], whole: &str) -> Result<Vec<RedactMark>> {
    let view = Pdfium::get()?.open(source.to_vec(), None)?;
    let mut out = single.to_vec();
    for r in repeat {
        for page in parse_set(&r.pages, view.pages)? {
            let (w, h) = view.size(page)?;
            if r.area.x >= w || r.area.y >= h || r.area.right() <= 0.0 || r.area.bottom() <= 0.0 {
                return Err(FfError::invalid(format!(
                    "a repeated area lies outside page {}, which has another size",
                    page + 1
                )));
            }
            out.push(RedactMark { page, area: r.area });
        }
    }
    if !whole.trim().is_empty() {
        for page in parse_set(whole, view.pages)? {
            let (w, h) = view.size(page)?;
            out.push(RedactMark {
                page,
                area: Area { x: 0.0, y: 0.0, w, h },
            });
        }
    }
    Ok(out)
}

/// Builds a new document purely from cleaned pixels, then proves the marked areas are gone.
pub fn redact(
    source: &[u8],
    marks: &[RedactMark],
    dpi: f32,
    colour: &str,
    forbidden: &[String],
) -> Result<(Vec<u8>, usize)> {
    if marks.is_empty() {
        return Err(FfError::invalid("mark at least one area"));
    }
    if !(72.0..=600.0).contains(&dpi) {
        return Err(FfError::invalid("choose a resolution from 72 to 600 DPI"));
    }
    let c = ff_imaging::geometry::colour(colour)?;
    let lib = Pdfium::get()?;
    let view = lib.open(source.to_vec(), None)?;
    if marks.iter().any(|m| m.page >= view.pages) {
        return Err(FfError::invalid("a mark lies on a missing page"));
    }
    // PDFium renders widget appearances but does not include them in page text.
    if !forbidden.is_empty() {
        let terms: Vec<_> = forbidden.iter().map(|t| squeeze(t)).filter(|t| !t.is_empty()).collect();
        for field in crate::forms::fields(&Doc::open(source, None)?) {
            let Some(page) = field.page else { continue };
            let value = squeeze(&field.value);
            let area = field.area;
            if terms.iter().any(|term| value.contains(term))
                && !marks.iter().any(|m| {
                    m.page == page
                        && m.area.x <= area.x
                        && m.area.y <= area.y
                        && m.area.right() >= area.right()
                        && m.area.bottom() >= area.bottom()
                })
            {
                return Err(FfError::verify(format!(
                    "mark the entire affected form field on page {}",
                    page + 1
                )));
            }
        }
    }
    let mut out = Doc::blank();
    let mut ids = vec![];
    let k = dpi / 72.0;
    let mut boxes: Vec<Vec<[u32; 4]>> = vec![vec![]; view.pages];
    for (p, hidden) in boxes.iter_mut().enumerate() {
        let (w, h) = view.size(p)?;
        let mut img = view.render(p, dpi)?;
        for m in marks.iter().filter(|m| m.page == p) {
            // Padding must never turn an empty or off-page mark into a successful redaction.
            let a = m.area;
            if !(a.w > 0.0 && a.h > 0.0 && a.x < w && a.y < h && a.right() > 0.0 && a.bottom() > 0.0) {
                return Err(FfError::invalid("a mark is empty or lies outside its page"));
            }
            let f = |v: f32, max: u32| (v * k).clamp(0.0, max as f32);
            let b = [
                f(m.area.x - PAD, img.width()).floor() as u32,
                f(m.area.y - PAD, img.height()).floor() as u32,
                f(m.area.right() + PAD, img.width()).ceil() as u32,
                f(m.area.bottom() + PAD, img.height()).ceil() as u32,
            ];
            if b[2] <= b[0] || b[3] <= b[1] {
                return Err(FfError::invalid("a mark lies outside its page"));
            }
            for y in b[1]..b[3] {
                for x in b[0]..b[2] {
                    img.put_pixel(x, y, image::Rgba([c[0], c[1], c[2], 255]));
                }
            }
            hidden.push(b);
        }
        // Rebuilding removes the text layer even when a missed word is still readable in the pixels.
        // Look up occurrences in the source while the cleaned image is available. Hidden text on a
        // flat background and cropped-out words leave no visible detail in their boxes.
        if !forbidden.is_empty() {
            let text = view.text(p)?;
            for term in forbidden {
                for (areas, _) in text.find(term, false, false) {
                    for a in areas {
                        let x = |v: f32| (v * k).clamp(0.0, img.width() as f32) as u32;
                        let y = |v: f32| (v * k).clamp(0.0, img.height() as f32) as u32;
                        let (left, top, right, bottom) = (x(a.x), y(a.y), x(a.right()), y(a.bottom()));
                        if left < right && top < bottom {
                            let first = img.get_pixel(left, top);
                            if (top..bottom).any(|j| (left..right).any(|i| img.get_pixel(i, j) != first)) {
                                return Err(FfError::verify(format!(
                                    "a removed term may still be visible on page {}; mark every occurrence",
                                    p + 1
                                )));
                            }
                        }
                    }
                }
            }
        }
        // Flat pages stay sharp without loss; photographic ones would become too large.
        let flat = distinct(&img) < 4096;
        let x = images::add_pixels(&mut out, &DynamicImage::ImageRgba8(img), (!flat).then_some(90))?;
        let s = out.add_stream(
            Dictionary::new(),
            format!("q {w:.3} 0 0 {h:.3} 0 0 cm /Im0 Do Q").into_bytes(),
        );
        ids.push(out.d.add_object(Dictionary::from_iter([
            ("Type", name("Page")),
            ("MediaBox", crate::doc::rect([0.0, 0.0, w as f64, h as f64])),
            ("Contents", s.into()),
            (
                "Resources",
                Object::Dictionary(Dictionary::from_iter([(
                    "XObject",
                    Object::Dictionary(Dictionary::from_iter([("Im0", x.into())])),
                )])),
            ),
        ])));
    }
    out.set_pages(&ids)?;
    let bytes = out.save()?;
    verify(&bytes, view.pages, dpi, c, &boxes, forbidden)?;
    Ok((bytes, view.pages))
}
fn distinct(img: &image::RgbaImage) -> usize {
    let mut s = std::collections::HashSet::new();
    for p in img.pixels().step_by(7) {
        s.insert(p.0);
        if s.len() > 5000 {
            break;
        }
    }
    s.len()
}

/// Fails closed: any doubt withholds the file.
fn verify(
    bytes: &[u8],
    pages: usize,
    dpi: f32,
    c: [u8; 4],
    boxes: &[Vec<[u32; 4]>],
    forbidden: &[String],
) -> Result<()> {
    let v = Pdfium::get()?.open(bytes.to_vec(), None)?;
    if v.pages != pages {
        return Err(FfError::verify("pages are missing from the redacted copy"));
    }
    for (p, bs) in boxes.iter().enumerate() {
        if !v.text(p)?.plain().trim().is_empty() {
            return Err(FfError::verify("text survived in the redacted copy"));
        }
        if bs.is_empty() {
            continue;
        }
        let img = v.render(p, dpi)?;
        for b in bs {
            // Interior pixels must be the fill; the outermost ring may blend with neighbours.
            for y in b[1] + 2..b[3].saturating_sub(2).min(img.height()) {
                for x in b[0] + 2..b[2].saturating_sub(2).min(img.width()) {
                    let q = img.get_pixel(x, y);
                    if (0..3).any(|i| q[i].abs_diff(c[i]) > 24) {
                        return Err(FfError::verify(format!(
                            "a marked area on page {} is still visible",
                            p + 1
                        )));
                    }
                }
            }
        }
    }
    let d = Doc::open(bytes, None)?;
    if contains(&d, bytes, forbidden) {
        return Err(FfError::verify("a redacted term was found in the saved file"));
    }
    if d.info().is_some()
        || d.catalog()?
            .iter()
            .any(|(k, _)| !matches!(k.as_slice(), b"Type" | b"Pages"))
    {
        return Err(FfError::verify("unexpected document data survived"));
    }
    // The second look is the one used for any file, and knows nothing about how this one was made.
    if let Some(f) = crate::clean::find(bytes, None)?.first() {
        return Err(FfError::verify(format!(
            "hidden data was found in the result: {:?}",
            f.part
        )));
    }
    Ok(())
}

fn squeeze(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect()
}
/// Whether a recognised word may be kept: it must not touch a removed area.
pub fn may_keep(word: &str, a: &Area, page: usize, marks: &[RedactMark]) -> bool {
    !word.trim().is_empty() && !marks.iter().any(|m| m.page == page && m.area.intersects(a))
}
/// Checks the words added to a redacted copy on their own. Any doubt withholds the file.
pub fn verify_words(bytes: &[u8], marks: &[RedactMark], forbidden: &[String]) -> Result<()> {
    let v = Pdfium::get()?.open(bytes.to_vec(), None)?;
    let terms: Vec<String> = forbidden.iter().map(|t| squeeze(t)).filter(|t| t.len() > 1).collect();
    let mut all = String::new();
    for p in 0..v.pages {
        let t = v.text(p)?;
        for (c, a) in t.chars.iter().filter(|c| !c.0.is_whitespace() && c.0 != '\0') {
            let (x, y) = (a.x + a.w / 2.0, a.y + a.h / 2.0);
            if marks
                .iter()
                .any(|m| m.page == p && m.area.x < x && x < m.area.right() && m.area.y < y && y < m.area.bottom())
            {
                return Err(FfError::verify(format!(
                    "recognised text (“{c}”) lies inside a removed area on page {}",
                    p + 1
                )));
            }
        }
        all += &squeeze(&t.plain());
    }
    if terms.iter().any(|t| all.contains(t)) {
        return Err(FfError::verify(
            "a removed term is still readable elsewhere on the pages; mark every place where it appears",
        ));
    }
    if contains(&Doc::open(bytes, None)?, bytes, forbidden) {
        return Err(FfError::verify("a redacted term was found in the saved file"));
    }
    Ok(())
}

/// Digits of the scripts people write numbers in.
fn digit(c: char) -> Option<u32> {
    let c32 = c as u32;
    [0x30, 0x660, 0x6F0, 0x966, 0x9E6, 0xFF10]
        .into_iter()
        .find_map(|z| c32.checked_sub(z).filter(|d| *d < 10))
}
fn luhn(d: &[u32]) -> bool {
    let sum: u32 = d
        .iter()
        .rev()
        .enumerate()
        .map(|(i, d)| match (i % 2, *d) {
            (0, d) => d,
            (_, d) if d > 4 => d * 2 - 9,
            (_, d) => d * 2,
        })
        .sum();
    sum.is_multiple_of(10)
}
/// The check digits of an international bank account number.
fn iban(s: &str) -> bool {
    let b = s.as_bytes();
    let shape = (15..=34).contains(&b.len())
        && b[..2].iter().all(u8::is_ascii_uppercase)
        && b[2..4].iter().all(u8::is_ascii_digit)
        && b.iter().all(|c| c.is_ascii_digit() || c.is_ascii_uppercase());
    shape
        && b[4..].iter().chain(&b[..4]).fold(0u32, |r, c| match c {
            b'0'..=b'9' => (r * 10 + (c - b'0') as u32) % 97,
            c => (r * 100 + (c - b'A') as u32 + 10) % 97,
        }) == 1
}
const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];
/// Length of a date that starts here, such as 31/01/2026, 2026-01-31 or 31 January 2026.
fn date(h: &[char]) -> Option<usize> {
    let run = |i: usize| h[i.min(h.len())..].iter().take_while(|c| digit(**c).is_some()).count();
    let value = |i: usize, n: usize| h[i..i + n].iter().filter_map(|c| digit(*c)).fold(0, |a, d| a * 10 + d);
    let a = run(0);
    if a == 0 || a == 3 || a > 4 {
        return None;
    }
    let sep = *h.get(a)?;
    if matches!(sep, '/' | '-' | '.') {
        let b = run(a + 1);
        let c = run(a + b + 2);
        if (1..=2).contains(&b)
            && h.get(a + 1 + b) == Some(&sep)
            && (a == 4 && (1..=2).contains(&c) || a < 3 && (c == 4 || c == 2))
        {
            let (x, y) = (value(a + 1, b), if a == 4 { value(a + b + 2, c) } else { value(0, a) });
            return ((1..=31).contains(&x) && (1..=31).contains(&y) && x.min(y) <= 12).then_some(a + b + c + 2);
        }
        return None;
    }
    if a > 2 || sep != ' ' && !sep.is_alphabetic() {
        return None;
    }
    let mut i = a;
    while matches!(h.get(i), Some(' ' | 's' | 't' | 'n' | 'd' | 'r' | 'h')) && i < a + 3 && h.get(i) != Some(&' ') {
        i += 1;
    }
    i += usize::from(h.get(i) == Some(&' '));
    let word: String = h[i.min(h.len())..].iter().take_while(|c| c.is_alphabetic()).collect();
    if word.len() < 3 || !MONTHS.iter().any(|m| word.to_lowercase().starts_with(m)) {
        return None;
    }
    i += word.chars().count();
    while matches!(h.get(i), Some(' ' | ',' | '.')) {
        i += 1;
    }
    let y = run(i);
    (y == 4).then_some(i + y)
}
/// Length and kind of something sensitive that starts exactly here.
fn sensitive(h: &[char], kinds: &[SensitiveKind], before: Option<char>) -> Option<(SensitiveKind, usize)> {
    use SensitiveKind::*;
    let has = |k| kinds.contains(&k);
    let first = *h.first()?;
    let inside = before.is_some_and(char::is_alphanumeric);
    if inside && !matches!(first, '+' | '(') {
        return None;
    }
    if has(Web) {
        let start: String = h.iter().take(8).collect::<String>().to_lowercase();
        if ["http://", "https://", "www."].iter().any(|p| start.starts_with(p)) {
            let n = h
                .iter()
                .take_while(|c| !c.is_whitespace() && !matches!(c, '<' | '>' | '"' | '”' | ')'))
                .count();
            let n = n - h[..n].iter().rev().take_while(|c| matches!(c, '.' | ',' | ';')).count();
            return (n > 6).then_some((Web, n));
        }
    }
    if has(Email) && (first.is_alphanumeric() || first == '_') && before != Some('.') {
        let local = h
            .iter()
            .take_while(|c| c.is_alphanumeric() || matches!(c, '.' | '_' | '%' | '+' | '-'))
            .count();
        if h.get(local) == Some(&'@') {
            let host = h[local + 1..]
                .iter()
                .take_while(|c| c.is_alphanumeric() || matches!(c, '.' | '-'))
                .count();
            let host = host
                - h[local + 1..local + 1 + host]
                    .iter()
                    .rev()
                    .take_while(|c| **c == '.' || **c == '-')
                    .count();
            if h[local + 1..local + 1 + host].contains(&'.') {
                return Some((Email, local + 1 + host));
            }
        }
    }
    if has(BankAccount) && first.is_ascii_uppercase() {
        let (mut s, mut best) = (String::new(), None);
        for (i, c) in h.iter().enumerate().take(44) {
            match c {
                ' ' => continue,
                c if c.is_ascii_uppercase() || c.is_ascii_digit() => s.push(*c),
                _ => break,
            }
            if iban(&s) && !h.get(i + 1).is_some_and(|c| c.is_alphanumeric()) {
                best = Some(i + 1);
            }
        }
        if let Some(n) = best {
            return Some((BankAccount, n));
        }
    }
    let shape = |mask: &str| {
        let m: Vec<char> = mask.chars().collect();
        h.len() >= m.len()
            && h.iter().zip(&m).all(|(c, m)| match m {
                '#' => digit(*c).is_some(),
                '@' => c.is_ascii_uppercase(),
                m => c == m,
            })
            && !h.get(m.len()).is_some_and(|c| c.is_alphanumeric())
    };
    if has(Identity) {
        for m in ["###-##-####", "@@######@", "@@ ## ## ## @"] {
            if shape(m) {
                return Some((Identity, m.chars().count()));
            }
        }
    }
    if has(Date) {
        if let Some(n) = date(h).filter(|n| !h.get(*n).is_some_and(|c| c.is_alphanumeric())) {
            return Some((Date, n));
        }
    }
    if !(has(Card) || has(Phone)) || digit(first).is_none() && !matches!(first, '+' | '(') {
        return None;
    }
    // A number with its usual separators, at most two of them in a row.
    let (mut d, mut end, mut gap, mut plain) = (vec![], 0, 0, true);
    for (i, c) in h.iter().enumerate().take(40) {
        if let Some(v) = digit(*c) {
            d.push(v);
            end = i + 1;
            gap = 0;
        } else if matches!(
            c,
            ' ' | '-' | '.' | '(' | ')' | '/' | '\u{A0}' | '\u{2011}' | '\u{2013}'
        ) || i == 0 && *c == '+'
        {
            gap += 1;
            plain &= matches!(c, ' ' | '-');
            if gap > 2 {
                break;
            }
        } else {
            break;
        }
    }
    if h.get(end).is_some_and(|c| c.is_alphabetic()) {
        return None;
    }
    if has(Card) && plain && first != '+' && (13..=19).contains(&d.len()) && luhn(&d) {
        return Some((Card, end));
    }
    let grouped = h[..end].iter().any(|c| digit(*c).is_none());
    let phone = (7..=15).contains(&d.len())
        && (matches!(first, '+' | '(') || d[0] == 0 && d.len() >= 9 || grouped && d.len() >= 8);
    // Amounts and dates look similar but have other separators.
    let amount = h[..end].contains(&'/') || date(h).is_some();
    (has(Phone) && phone && !amount).then_some((Phone, end))
}

/// Suggests text to redact, for a person to review. `#` in a term stands for any digit.
pub fn find(
    source: &[u8],
    password: Option<&str>,
    kinds: &[SensitiveKind],
    terms: &[String],
) -> Result<Vec<SensitiveHit>> {
    let v = Pdfium::get()?.open(source.to_vec(), password)?;
    let mut out = vec![];
    for page in 0..v.pages {
        let t = v.text(page)?;
        let flow = t.flow();
        let h: Vec<char> = flow.iter().map(|c| c.0).collect();
        let mut add = |kind, r: std::ops::Range<usize>| {
            let (areas, context) = t.place(&flow, r.clone());
            out.push(SensitiveHit {
                kind,
                text: h[r].iter().collect(),
                page,
                areas,
                context,
            });
        };
        for term in terms.iter().map(|t| t.split_whitespace().collect::<Vec<_>>().join(" ")) {
            let m: Vec<char> = term.chars().flat_map(char::to_lowercase).collect();
            if m.len() < 2 {
                continue;
            }
            let mut i = 0;
            while i + m.len() <= h.len() {
                let hit = h[i..].iter().zip(&m).all(|(c, m)| {
                    if *m == '#' {
                        digit(*c).is_some()
                    } else {
                        c.to_lowercase().next() == Some(*m)
                    }
                });
                if hit {
                    add(SensitiveKind::Term, i..i + m.len());
                }
                i += if hit { m.len() } else { 1 };
            }
        }
        let mut i = 0;
        while i < h.len() {
            match sensitive(&h[i..], kinds, i.checked_sub(1).map(|k| h[k])) {
                Some((kind, n)) => {
                    add(kind, i..i + n);
                    i += n;
                }
                None => i += 1,
            }
        }
        if out.len() > 50_000 {
            return Err(FfError::invalid(
                "there are too many matches; choose fewer kinds or a longer word",
            ));
        }
    }
    Ok(out)
}

/// Searches raw bytes, every decoded stream and every string, in common encodings.
pub fn contains(d: &Doc, raw: &[u8], terms: &[String]) -> bool {
    let needles: Vec<Vec<u8>> = terms
        .iter()
        .filter(|t| t.trim().len() > 1)
        .flat_map(|t| {
            [
                t.as_bytes().to_vec(),
                t.encode_utf16().flat_map(u16::to_be_bytes).collect(),
                t.encode_utf16().flat_map(u16::to_le_bytes).collect(),
                t.bytes().map(|b| format!("{b:02X}")).collect::<String>().into_bytes(),
            ]
        })
        .collect();
    if needles.is_empty() {
        return false;
    }
    let hit = |b: &[u8]| needles.iter().any(|n| b.windows(n.len()).any(|w| w == n.as_slice()));
    fn strings(o: &Object, hit: &dyn Fn(&[u8]) -> bool) -> bool {
        match o {
            Object::String(b, _) | Object::Name(b) => hit(b),
            Object::Array(a) => a.iter().any(|o| strings(o, hit)),
            Object::Dictionary(d) => d.iter().any(|(_, o)| strings(o, hit)),
            Object::Stream(s) => s.dict.iter().any(|(_, o)| strings(o, hit)),
            _ => false,
        }
    }
    hit(raw)
        || d.d
            .objects
            .values()
            .any(|o| strings(o, &hit) || matches!(o, Object::Stream(s) if d.stream_data(s).is_ok_and(|b| hit(&b))))
}

/// Removes active actions, attachments, hidden data and identifying metadata, keeping the visible pages.
pub fn sanitise(doc: &mut Doc) -> Result<()> {
    crate::clean::clean(doc, &crate::clean::USUAL)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sensitive_text_is_told_from_ordinary_numbers() {
        use SensitiveKind::*;
        let all = [Email, Phone, Card, BankAccount, Identity, Date, Web];
        let first = |s: &str| {
            let h: Vec<char> = s.chars().collect();
            (0..h.len()).find_map(|i| {
                sensitive(&h[i..], &all, i.checked_sub(1).map(|k| h[k]))
                    .map(|(k, n)| (k, h[i..i + n].iter().collect::<String>()))
            })
        };
        for (text, kind, hit) in [
            (
                "Write to ada.lee+x@mail.example.org.",
                Email,
                "ada.lee+x@mail.example.org",
            ),
            ("Call +353 1 555 0100, or", Phone, "+353 1 555 0100"),
            ("Call (01) 555-0100 now", Phone, "(01) 555-0100"),
            ("ফোন ০১৭১২৩৪৫৬৭৮।", Phone, "০১৭১২৩৪৫৬৭৮"),
            ("Card 4111 1111 1111 1111 expires", Card, "4111 1111 1111 1111"),
            (
                "Account GB29 NWBK 6016 1331 9268 19 at",
                BankAccount,
                "GB29 NWBK 6016 1331 9268 19",
            ),
            ("Number 078-05-1120 was", Identity, "078-05-1120"),
            ("Born 31/01/1986.", Date, "31/01/1986"),
            ("Born on 3rd March 1986 in", Date, "3rd March 1986"),
            ("On 2026-02-28, we", Date, "2026-02-28"),
            ("See https://example.org/a?b=1, then", Web, "https://example.org/a?b=1"),
        ] {
            assert_eq!(first(text), Some((kind, hit.to_string())), "{text}");
        }
        for text in [
            "1,250.00 EUR",
            "Page 12 of 40",
            "4111 1111 1111 1112 is not a card but long 9",
            "GB30NWBK60161331926819",
            "version 1.2.3",
            "room 1024",
        ] {
            assert!(
                !matches!(
                    first(text),
                    Some((Email | BankAccount | Identity | Date | Web | Card, _))
                ),
                "{text}"
            );
        }
        assert!(first("1,250.00 EUR").is_none() && first("room 1024").is_none());
    }
}
