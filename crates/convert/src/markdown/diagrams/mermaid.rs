//! What all diagrams in the Mermaid grammar share: headings, settings, comments, labels and styles.
use super::graph::Look;
use crate::markdown::board::{colour, trouble, Made};

/// Longest source of a diagram. It would take many pages to print more.
pub const LONGEST: usize = 256 * 1024;

#[derive(Debug, Clone)]
pub struct Line {
    pub no: usize,
    /// Column of the first letter.
    pub at: usize,
    pub text: String,
}
impl Line {
    pub fn bad<T>(&self, message: impl Into<String>) -> Made<T> {
        Err(trouble(self.no, self.at, message))
    }
    /// A mistake at some words of this line.
    pub fn bad_at<T>(&self, words: &str, message: impl Into<String>) -> Made<T> {
        let i = self.text.find(words).unwrap_or(0);
        let col = self.text[..i].chars().count();
        Err(trouble(self.no, self.at + col, message))
    }
    pub fn word(&self) -> (&str, &str) {
        let t = self.text.as_str();
        let i = t.find(char::is_whitespace).unwrap_or(t.len());
        (&t[..i], t[i..].trim())
    }
}
/// A diagram without its settings and comments.
#[derive(Debug, Clone, Default)]
pub struct Script {
    pub title: String,
    pub grey: bool,
    /// Words for people who cannot see the drawing.
    pub told: String,
    /// Settings by their name, without their group.
    pub settings: Vec<(String, String)>,
    /// First word and what follows it.
    pub kind: String,
    pub rest: String,
    pub first: usize,
    /// Column of the first word.
    pub at: usize,
    pub lines: Vec<Line>,
}
impl Script {
    pub fn read(source: &str) -> Made<Self> {
        if source.len() > LONGEST {
            return Err(trouble(0, 0, "this diagram is longer than 256 KB"));
        }
        let mut s = Self::default();
        let mut lines = source.lines().enumerate().peekable();
        while lines.peek().is_some_and(|l| l.1.trim().is_empty()) {
            lines.next();
        }
        if lines.peek().is_some_and(|l| l.1.trim() == "---") {
            lines.next();
            let mut closed = false;
            for (_, l) in lines.by_ref() {
                if l.trim() == "---" {
                    closed = true;
                    break;
                }
                if let Some((k, v)) = l.split_once(':') {
                    s.setting(k.trim(), v.trim());
                }
            }
            if !closed {
                return Err(trouble(0, 0, "the settings at the beginning have no end (---)"));
            }
        }
        let mut described = false;
        for (no, l) in lines {
            let t = l.trim();
            if described {
                match t.strip_suffix('}') {
                    Some(t) => {
                        s.told = format!("{} {}", s.told, t).trim().to_owned();
                        described = false;
                    }
                    None => s.told = format!("{} {t}", s.told).trim().to_owned(),
                }
                continue;
            }
            if let Some(d) = t.strip_prefix("%%{") {
                s.directive(d);
                continue;
            }
            if t.is_empty() || t.starts_with("%%") {
                continue;
            }
            if let Some(d) = t.strip_prefix("accDescr") {
                let d = d.trim_start();
                if let Some(d) = d.strip_prefix(':') {
                    s.told = d.trim().to_owned();
                    continue;
                }
                if let Some(d) = d.strip_prefix('{') {
                    described = !d.contains('}');
                    s.told = d.trim_end_matches('}').trim().to_owned();
                    continue;
                }
            }
            if let Some(d) = t
                .strip_prefix("accTitle")
                .and_then(|d| d.trim_start().strip_prefix(':'))
            {
                if s.told.is_empty() {
                    s.told = d.trim().to_owned();
                }
                continue;
            }
            // A comment at the end of a line.
            let t = match t.find(" %%") {
                Some(i) if t[..i].matches('"').count() % 2 == 0 => t[..i].trim_end(),
                _ => t,
            };
            let line = Line {
                no,
                at: l.chars().take_while(|c| c.is_whitespace()).count(),
                text: t.to_owned(),
            };
            if s.kind.is_empty() {
                let (k, r) = line.word();
                s.kind = k.trim_end_matches([':', ';']).to_owned();
                s.rest = r.to_owned();
                s.first = no;
                s.at = line.at;
            } else {
                s.lines.push(line);
            }
        }
        if s.kind.is_empty() {
            return Err(trouble(0, 0, "this drawing is empty"));
        }
        Ok(s)
    }
    fn setting(&mut self, k: &str, v: &str) {
        let v = v.trim_matches(['"', '\'', ',', ' ']);
        let k = k.trim_matches(['"', '\'', ' ']);
        match k {
            "title" => self.title = v.to_owned(),
            "theme" => self.grey = matches!(v, "neutral" | "grey" | "gray"),
            _ if !v.is_empty() && self.settings.len() < 100 => self.settings.push((k.to_owned(), v.to_owned())),
            _ => {}
        }
    }
    /// `init: {"theme": "neutral", "flowchart": {"nodeSpacing": 20}}`
    fn directive(&mut self, d: &str) {
        for p in d.split([',', '{', '}']) {
            if let Some((k, v)) = p.split_once(':') {
                self.setting(k, v);
            }
        }
    }
    /// The statements as one text, with every sign where it stood. `word` belongs to the first line.
    pub fn body(&self, word: &str) -> String {
        let mut out = "\n".repeat(self.first);
        let start = self.at + self.kind.chars().count();
        let rest = self.rest.strip_prefix(word).unwrap_or(&self.rest);
        out += &" ".repeat(start + 1 + word.chars().count());
        out += rest;
        let mut no = self.first;
        for l in &self.lines {
            out += &"\n".repeat(l.no - no);
            no = l.no;
            out += &" ".repeat(l.at);
            out += &l.text;
        }
        out
    }
    pub fn number(&self, name: &str) -> Option<f64> {
        let v = self.settings.iter().rev().find(|s| s.0 == name)?;
        v.1.parse::<f64>().ok().filter(|v| v.is_finite())
    }
}

/// Words of a label: without quotes, with entities, and with emphasis of labels in backticks.
pub fn label(t: &str) -> String {
    let t = t.trim();
    let t = match t.strip_prefix('"').and_then(|t| t.strip_suffix('"')) {
        Some(t) => t,
        None => t,
    };
    let t = match t.trim().strip_prefix('`').and_then(|t| t.strip_suffix('`')) {
        Some(m) => marked(m),
        None => t.to_owned(),
    };
    entities(&t).replace("\\n", "\n").trim().to_owned()
}
fn marked(t: &str) -> String {
    let mut out = String::new();
    let (mut bold, mut slant) = (false, false);
    let mut rest = t;
    while let Some(c) = rest.chars().next() {
        if rest.starts_with("**") {
            out += if bold { "</b>" } else { "<b>" };
            bold = !bold;
            rest = &rest[2..];
        } else if c == '*' || c == '_' {
            out += if slant { "</i>" } else { "<i>" };
            slant = !slant;
            rest = &rest[1..];
        } else {
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    out
}
/// `#quot;`, `#35;`, `&amp;` and the like.
pub fn entities(t: &str) -> String {
    if !t.contains([';']) {
        return t.to_owned();
    }
    let mut out = String::new();
    let mut rest = t;
    while let Some(i) = rest.find(['#', '&']) {
        out += &rest[..i];
        let tail = &rest[i + 1..];
        let end = tail.char_indices().take(10).find(|c| c.1 == ';').map(|c| c.0);
        let found = end.and_then(|e| {
            let name = tail[..e].trim_start_matches('#');
            let c = match name {
                "quot" => '"',
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "apos" => '\'',
                "nbsp" => '\u{A0}',
                "semi" => ';',
                _ => {
                    let n = match name.strip_prefix(['x', 'X']) {
                        Some(h) => u32::from_str_radix(h, 16).ok(),
                        None => name.parse().ok(),
                    };
                    n.and_then(char::from_u32).filter(|c| !c.is_control())?
                }
            };
            Some((c, e))
        });
        match found {
            Some((c, e)) => {
                out.push(c);
                rest = &tail[e + 1..];
            }
            None => {
                out += &rest[i..i + 1];
                rest = tail;
            }
        }
    }
    out + rest
}
/// Reads `fill:#fff,stroke:#333`. Gives the names it does not know.
pub fn look(css: &str) -> (Look, Vec<String>) {
    let mut l = Look::default();
    let mut odd = vec![];
    // Commas inside of brackets belong to a colour.
    let mut depth = 0;
    let parts = css.split(|c| {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        (c == ',' || c == ';') && depth <= 0
    });
    for p in parts {
        let Some((k, v)) = p.split_once(':') else { continue };
        let (k, v) = (k.trim(), v.trim());
        let size = || {
            v.trim_end_matches("px")
                .trim_end_matches("pt")
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
        };
        match k {
            "fill" | "background" | "background-color" => l.fill = colour(v),
            "stroke" | "border-color" => l.edge = colour(v),
            "color" => l.text = colour(v),
            "stroke-width" | "border-width" => l.width = size().map(|v| v.clamp(0.0, 12.0)),
            "stroke-dasharray" => l.dashed = Some(!matches!(v, "0" | "none" | "0 0")),
            "font-weight" => l.bold = v == "bold" || v.parse::<i32>().is_ok_and(|w| w >= 600),
            "font-style" => l.italic = v == "italic",
            _ => odd.push(k.to_owned()),
        }
    }
    (l, odd)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn settings_and_comments_are_set_apart() {
        let s = Script::read(
            "---\ntitle: Plan\nconfig:\n  theme: neutral\n---\n%% note\n%%{init: {'flowchart': {'nodeSpacing': 12}}}%%\nflowchart LR\n  accDescr { all\n of it }\n  A --> B %% why\n",
        )
        .unwrap();
        assert_eq!((s.title.as_str(), s.grey, s.told.as_str()), ("Plan", true, "all of it"));
        assert_eq!((s.kind.as_str(), s.rest.as_str(), s.first), ("flowchart", "LR", 7));
        assert_eq!(
            (s.lines[0].no, s.lines[0].at, s.lines[0].text.as_str()),
            (10, 2, "A --> B")
        );
        assert_eq!(s.number("nodeSpacing"), Some(12.0));
        assert!(Script::read("%% only\n").is_err() && Script::read("---\na: b\n").is_err());
    }
    #[test]
    fn labels_lose_quotes_and_keep_what_they_mean() {
        assert_eq!(label("\"a #quot;b#quot; #35;1 & c; &amp;\""), "a \"b\" #1 & c; &");
        assert_eq!(label("\"`a **b** *c*`\""), "a <b>b</b> <i>c</i>");
        let (l, odd) = look("fill:rgb(1, 2,3),stroke:#333,stroke-width:4px,opacity:0.5");
        assert_eq!((l.fill, l.edge, l.width), (Some([1, 2, 3]), Some([51; 3]), Some(4.0)));
        assert_eq!(odd, ["opacity"]);
    }
}
