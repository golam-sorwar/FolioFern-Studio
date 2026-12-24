//! Text that reads from the right: its order, joined letter shapes, and where it stands on a line.
//!
//! Layout works on lines whose characters follow each other in reading order. Lines with text against that order are
//! straightened first and put back afterwards. Both directions use the same rules, so a line survives the round trip.

/// Whether letters of a script read from the right.
pub fn is_rtl(c: char) -> bool {
    matches!(c, '\u{590}'..='\u{5FF}' | '\u{600}'..='\u{65F}' | '\u{66A}'..='\u{6EF}' | '\u{6FA}'..='\u{8FF}'
        | '\u{200F}' | '\u{FB1D}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFE}' | '\u{10800}'..='\u{10FFF}' | '\u{1E800}'..='\u{1EFFF}')
}
/// Letters, and digits of any kind, that read from the left.
fn is_ltr(c: char) -> bool {
    !is_rtl(c) && c.is_alphanumeric()
}
/// Whether most letters of a text read from the right.
pub fn reads_from_right<'a>(t: impl Iterator<Item = &'a str>) -> bool {
    let (mut r, mut l) = (0, 0);
    for c in t.flat_map(str::chars) {
        r += is_rtl(c) as usize;
        l += (is_ltr(c) && !c.is_numeric()) as usize;
    }
    r > l
}
/// For each piece of a line, whether it runs against the paragraph. Gives the same answer in both orders.
pub fn against(t: &[&str], rtl: bool) -> Vec<bool> {
    let kind = |s: &&str| {
        if s.chars().any(is_rtl) {
            Some(true)
        } else if s.chars().any(is_ltr) {
            Some(false)
        } else {
            None
        }
    };
    let mut k: Vec<Option<bool>> = t.iter().map(kind).collect();
    pairs(t, &mut k, rtl);
    // After Arabic letters a dash separates numbers instead of joining them.
    let arabic = t.iter().flat_map(|s| s.chars()).any(|c| is_rtl(c) && c > '\u{5FF}');
    let mut out = vec![false; t.len()];
    let mut i = 0;
    while i < t.len() {
        if let Some(d) = k[i] {
            out[i] = d != rtl;
            i += 1;
            continue;
        }
        let j = (i..t.len()).find(|j| k[*j].is_some()).unwrap_or(t.len());
        // What stands between two pieces of one direction belongs to them.
        let (before, after) = (i.checked_sub(1).and_then(|b| k[b]), k.get(j).copied().flatten());
        let digits = |x: Option<usize>| {
            x.and_then(|x| t.get(x))
                .is_some_and(|s| s.chars().all(char::is_numeric))
        };
        let joined = before == after
            && before == Some(!rtl)
            // Numbers side by side stay two numbers; only their own signs hold them together.
            && !(digits(i.checked_sub(1)) && digits(Some(j)) && t[i..j].iter().any(|s| s.contains(' ') || arabic && s.contains(['-', '+'])));
        out[i..j].iter_mut().for_each(|o| *o = joined);
        i = j;
    }
    out
}
/// Settles the direction of bracket pairs before what stands around them, so that one bracket of a pair is never
/// drawn the other way round from its partner.
fn pairs(t: &[&str], k: &mut [Option<bool>], rtl: bool) {
    let mut open: Vec<(usize, char)> = vec![];
    for (i, s) in t.iter().enumerate() {
        let mut chars = s.chars();
        let Some((c, m)) = chars
            .next()
            .filter(|_| chars.next().is_none())
            .and_then(|c| Some((c, mirrored(c)?)))
        else {
            continue;
        };
        // Either bracket may open: text may be given as it is seen or as it is meant.
        let Some(at) = open.iter().rposition(|o| o.1 == m) else {
            open.push((i, c));
            continue;
        };
        let from = open[at].0;
        open.truncate(at);
        let mut inside = t[from + 1..i].iter().flat_map(|s| s.chars());
        // As Unicode has it, numbers count with the letters from the right.
        let along = |c: char| if rtl { is_rtl(c) || c.is_numeric() } else { is_ltr(c) };
        if inside.clone().any(along) {
            (k[from], k[i]) = (Some(rtl), Some(rtl));
        } else if inside.any(|c| is_rtl(c) || is_ltr(c)) {
            // Against the paragraph only between letters that run that way too; digits don't say.
            let letter = |c: &char| is_rtl(*c) || is_ltr(*c) && !c.is_numeric();
            let before = t[..from].iter().rev().flat_map(|s| s.chars().rev()).find(letter);
            let after = t[i + 1..].iter().flat_map(|s| s.chars()).find(letter);
            let apart = [before, after].iter().all(|c| c.is_some_and(|c| is_rtl(c) != rtl));
            (k[from], k[i]) = (Some(rtl != apart), Some(rtl != apart));
        }
    }
}
/// Turns boxes along a line from where they stand into reading distances, or back. The boxes are in reading order.
pub fn mirror(boxes: &mut [[f64; 2]], against: &[bool], rtl: bool, back: bool) {
    let flip = |b: &mut [[f64; 2]]| {
        if rtl {
            for x in b {
                *x = [-x[1], -x[0]];
            }
        }
    };
    if !back {
        flip(boxes);
    }
    let mut i = 0;
    while i < boxes.len() {
        if !against[i] {
            i += 1;
            continue;
        }
        let j = (i..boxes.len()).find(|j| !against[*j]).unwrap_or(boxes.len());
        let run = &mut boxes[i..j];
        let a = run.iter().fold(f64::MAX, |m, x| m.min(x[0]));
        let b = run.iter().fold(f64::MIN, |m, x| m.max(x[1]));
        for x in run {
            *x = [a + (b - x[1]), a + (b - x[0])];
        }
        i = j;
    }
    if back {
        flip(boxes);
    }
}
/// Reading order of pieces given from left to right.
pub fn reading(t: &[&str], rtl: bool) -> (Vec<usize>, Vec<bool>) {
    let mut order: Vec<usize> = (0..t.len()).collect();
    let mut a = against(t, rtl);
    if rtl {
        order.reverse();
        a.reverse();
    }
    let mut i = 0;
    while i < a.len() {
        let j = (i..a.len()).find(|j| a[*j] != a[i]).unwrap_or(a.len());
        if a[i] {
            order[i..j].reverse();
        }
        i = j;
    }
    (order, a)
}

/// Which pieces of a line, given from left to right, a reader takes for text from the right and therefore
/// mirrors. This is the rule PDFium follows: letters give the direction, digits keep it, and what has none of its
/// own goes with what was met before it, going the way the line reads.
pub fn mirrored_by_readers(t: &[&str]) -> Vec<bool> {
    #[derive(PartialEq, Clone, Copy)]
    enum Kind {
        Right,
        Left,
        Weak,
        Neutral,
    }
    let kind = |c: char| {
        if c.is_numeric() || is_mark(c) || "+-,.:/#$%\u{A0}\u{60C}".contains(c) {
            Kind::Weak
        } else if is_rtl(c) {
            Kind::Right
        } else if c.is_alphabetic() {
            Kind::Left
        } else {
            Kind::Neutral
        }
    };
    // Stretches of one kind, as the first and last piece they touch.
    let mut runs: Vec<(Kind, usize, usize)> = vec![];
    for (i, s) in t.iter().enumerate() {
        for k in s.chars().map(kind) {
            match runs.last_mut() {
                Some(r) if r.0 == k => r.2 = i,
                _ => runs.push((k, i, i)),
            }
        }
    }
    let count = |k: Kind| runs.iter().filter(|r| r.0 == k).count();
    let right = count(Kind::Right) > count(Kind::Left);
    if right {
        runs.reverse();
    }
    let mut out = vec![false; t.len()];
    let mut now = right;
    for (k, from, to) in runs {
        match k {
            Kind::Right => now = true,
            Kind::Left => now = false,
            _ => {}
        }
        if k == Kind::Right || k == Kind::Neutral && now {
            out[from..=to].fill(true);
        }
    }
    out
}

/// The bracket seen where the other one is meant, or none for other characters.
pub fn mirrored(c: char) -> Option<char> {
    const PAIRS: [(char, char); 6] = [('(', ')'), ('[', ']'), ('{', '}'), ('«', '»'), ('‹', '›'), ('<', '>')];
    PAIRS
        .iter()
        .find_map(|(a, b)| (c == *a).then_some(*b).or((c == *b).then_some(*a)))
}
/// Whether brackets among text read from the right are named after what they look like instead of what they mean.
pub fn brackets_by_look<'a>(t: impl Iterator<Item = &'a str>) -> bool {
    let first = t.flat_map(str::chars).find(|c| mirrored(*c).is_some());
    first.is_some_and(|c| ")]}»›>".contains(c))
}

/// How a letter connects: to the one before it and to the one after it.
fn joins(c: char) -> (bool, bool) {
    match c {
        '\u{622}'..='\u{625}'
        | '\u{627}'
        | '\u{629}'
        | '\u{62F}'..='\u{632}'
        | '\u{648}'
        | '\u{671}'..='\u{673}'
        | '\u{675}'..='\u{677}'
        | '\u{688}'..='\u{699}'
        | '\u{6C0}'
        | '\u{6C3}'..='\u{6CB}'
        | '\u{6CD}'
        | '\u{6CF}'
        | '\u{6D2}'
        | '\u{6D3}'
        | '\u{6D5}'
        | '\u{6EE}'
        | '\u{6EF}' => (true, false),
        '\u{621}' | '\u{674}' => (false, false),
        '\u{620}'..='\u{64A}' | '\u{66E}'..='\u{6D1}' | '\u{6FA}'..='\u{6FF}' | '\u{750}'..='\u{77F}' | '\u{200D}' => {
            (true, true)
        }
        _ => (false, false),
    }
}
pub fn is_mark(c: char) -> bool {
    matches!(c, '\u{591}'..='\u{5BD}' | '\u{5BF}' | '\u{5C1}' | '\u{5C2}' | '\u{610}'..='\u{61A}' | '\u{64B}'..='\u{65F}'
        | '\u{670}' | '\u{6D6}'..='\u{6DC}' | '\u{6DF}'..='\u{6E4}' | '\u{6E7}' | '\u{6E8}' | '\u{6EA}'..='\u{6ED}')
}
/// Shape of each piece in reading order: 0 alone, 1 joined to the next, 2 to the previous, 3 to both.
pub fn shapes(t: &[&str]) -> Vec<u8> {
    let of = |s: &str, last: bool| {
        let mut c = s.chars().filter(|c| !is_mark(*c));
        let c = if last { c.next_back() } else { c.next() };
        c.map(joins)
    };
    let mut out = vec![0; t.len()];
    let mut prev: Option<usize> = None;
    for i in 0..t.len() {
        let Some(j) = of(t[i], false) else {
            // Marks do not interrupt; anything without text does.
            if t[i].is_empty() {
                prev = None;
            }
            continue;
        };
        if let Some(p) = prev {
            if j.0 && of(t[p], true).is_some_and(|q| q.1) {
                out[p] |= 1;
                out[i] |= 2;
            }
        }
        prev = Some(i);
    }
    out
}
/// Whether a letter has different shapes at all.
pub fn is_joining(t: &str) -> bool {
    t.chars().any(|c| joins(c).0)
}
/// Letters that are always written as one.
pub fn one_letter(a: char, b: char) -> bool {
    a == '\u{644}' && matches!(b, '\u{622}' | '\u{623}' | '\u{625}' | '\u{627}')
}
/// Plain letters for the ready-made shapes some fonts name.
pub fn plain(t: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    if t.chars()
        .any(|c| matches!(c, '\u{FB1D}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFE}'))
    {
        t.nfkc().filter(|c| *c != ' ' || t.contains(' ')).collect()
    } else {
        t.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn words(t: &str) -> Vec<String> {
        t.chars().map(String::from).collect()
    }
    fn read(seen: &str, rtl: bool) -> String {
        let w = words(seen);
        let w: Vec<&str> = w.iter().map(String::as_str).collect();
        reading(&w, rtl).0.into_iter().map(|i| w[i]).collect()
    }
    #[test]
    fn a_line_is_read_in_the_order_people_read_it() {
        // Written here from left to right as it stands on the page.
        assert_eq!(read("םולש", true), "שלום");
        assert_eq!(read("2024 תנש", true), "שנת 2024");
        assert_eq!(read("ףוס Fern Hill הלחתה", true), "התחלה Fern Hill סוף");
        assert_eq!(read("01/02/2024 ךיראת", true), "תאריך 01/02/2024");
        assert_eq!(read("0100-555 مقرلا", true), "الرقم 555-0100");
        assert_eq!(read("0100-555 רפסמ", true), "מספר 0100-555");
        assert_eq!(read("Say םולש now", false), "Say שלום now");
        assert_eq!(read("plain text", false), "plain text");
    }
    #[test]
    fn brackets_of_a_pair_keep_to_one_side() {
        let sides = |t: &str, rtl: bool| {
            let w = words(t);
            let a = against(&w.iter().map(String::as_str).collect::<Vec<_>>(), rtl);
            t.chars()
                .zip(a)
                .filter(|(c, _)| mirrored(*c).is_some())
                .map(|(_, a)| a != rtl)
                .collect::<Vec<_>>()
        };
        assert_eq!(sides("אב (2024) harbour", true), [true, true]);
        assert_eq!(sides("אב in (2024) וג", true), [true, true]);
        assert_eq!(sides("אב (note) x", true), [true, true]);
        assert_eq!(sides("Fern (Hill) x אב", true), [false, false]);
        assert_eq!(sides("אב Fern (Hill) Fern וג", true), [false, false]);
        assert_eq!(sides("say (שלום) now", false), [false, false]);
    }
    #[test]
    fn places_survive_the_way_there_and_back() {
        let t = ["א", "ב", " ", "1", "2", " ", "ג"];
        // On the page from the left: ג 12 בא
        let real = [
            [60.0, 70.0],
            [50.0, 60.0],
            [45.0, 50.0],
            [25.0, 35.0],
            [35.0, 45.0],
            [20.0, 25.0],
            [10.0, 20.0],
        ];
        let a = against(&t, true);
        let mut b = real;
        mirror(&mut b, &a, true, false);
        assert!(
            b.windows(2).all(|w| (w[0][1] - w[1][0]).abs() < 1e-9),
            "one follows the other: {b:?}"
        );
        mirror(&mut b, &a, true, true);
        assert_eq!(b, real);
    }
    #[test]
    fn letters_join_their_neighbours() {
        assert_eq!(shapes(&["ب", "ي", "ت"]), [1, 3, 2]);
        assert_eq!(shapes(&["د", "ا", "ر"]), [0, 0, 0]);
        assert_eq!(shapes(&["ب", "\u{64E}", "ا", "ب"]), [1, 0, 2, 0]);
        assert_eq!(shapes(&["س", "لا", "م"]), [1, 2, 0]);
        assert_eq!(plain("\u{FEFB}"), "لا");
        assert_eq!(plain("\u{FE91}"), "ب");
    }
}
