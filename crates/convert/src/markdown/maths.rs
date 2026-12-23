//! Formulas in the common notation of TeX, laid out with the fonts of the application.
//!
//! Covered: letters, Greek, operators, relations and arrows; fractions, roots, raised and lowered parts,
//! limits, growing brackets, accents, matrices, cases and aligned lines, words and spacing. Macros,
//! colours, packages and commutative diagrams are not. What is not known is an error with its place, and
//! the source is shown instead: a formula is never drawn with a part missing.
use super::registry::{Drawing, Trouble};
use crate::builtin::{
    ink::{Ink, Look, Op, Seg, Stroke},
    lines::Align,
};

const DEEP: usize = 60;
const PARTS: usize = 20_000;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Class {
    Plain,
    Big,
    Binary,
    Relation,
    Open,
    Close,
    Comma,
}
#[derive(Debug, Clone, Copy, PartialEq)]
struct Face {
    italic: bool,
    bold: bool,
    family: &'static str,
}
const ROMAN: Face = Face {
    italic: false,
    bold: false,
    family: "Times New Roman",
};
#[derive(Debug, Clone)]
enum Part {
    Sign {
        text: String,
        face: Face,
        class: Class,
        size: f64,
    },
    Row(Vec<Part>),
    /// Room in ems.
    Space(f64),
    Fraction {
        over: Box<Part>,
        under: Box<Part>,
        bar: bool,
        size: f64,
    },
    Root {
        index: Option<Box<Part>>,
        inside: Box<Part>,
    },
    Scripts {
        base: Box<Part>,
        up: Option<Box<Part>>,
        down: Option<Box<Part>>,
        limits: bool,
    },
    Between {
        left: char,
        right: char,
        inside: Box<Part>,
    },
    Grid {
        rows: Vec<Vec<Part>>,
        align: Vec<Align>,
        gap: f64,
        small: bool,
    },
    Accent {
        sign: char,
        inside: Box<Part>,
    },
}

/// `size` is that of the text around it. Places in an error count from 0 in lines and letters of `tex`.
pub fn draw(ink: &mut Ink, tex: &str, size: f64, display: bool, colour: [u8; 3]) -> Result<Drawing, Trouble> {
    let c: Vec<char> = tex.chars().collect();
    let mut r = Reader {
        c: &c,
        at: 0,
        parts: 0,
        tag: None,
    };
    let whole = r.lines(None, 0).map_err(|(at, message)| trouble(&c, at, message))?;
    let mut p = Pen {
        ink,
        colour,
        failed: false,
    };
    let mut b = p.lay(&whole, size, display);
    if let Some(t) = r.tag {
        let t = p.lay(&t, size, false);
        b.join(t, size * 2.0);
    }
    if p.failed || !b.w.is_finite() || b.w > 20_000.0 || b.up + b.down > 20_000.0 {
        return Err(trouble(&c, 0, "it is too large".into()));
    }
    if b.w <= 0.0 {
        return Err(trouble(&c, 0, "it is empty".into()));
    }
    let (up, down) = (b.up.max(size * 0.7), b.down.max(size * 0.2));
    Ok(Drawing {
        w: b.w,
        h: up + down,
        drop: down,
        ops: vec![Op::moved(0.0, up, b.ops)],
        alt: tex.trim().to_owned(),
        ..Default::default()
    })
}
fn trouble(c: &[char], at: usize, message: String) -> Trouble {
    let before = &c[..at.min(c.len())];
    Trouble {
        line: before.iter().filter(|c| **c == '\n').count(),
        column: before.iter().rev().take_while(|c| **c != '\n').count(),
        message,
    }
}

type Read<T> = Result<T, (usize, String)>;
struct Reader<'a> {
    c: &'a [char],
    at: usize,
    parts: usize,
    tag: Option<Part>,
}
/// Letters by their names.
const GREEK: [(&str, char); 40] = [
    ("alpha", 'α'),
    ("beta", 'β'),
    ("gamma", 'γ'),
    ("delta", 'δ'),
    ("epsilon", 'ϵ'),
    ("varepsilon", 'ε'),
    ("zeta", 'ζ'),
    ("eta", 'η'),
    ("theta", 'θ'),
    ("vartheta", 'ϑ'),
    ("iota", 'ι'),
    ("kappa", 'κ'),
    ("lambda", 'λ'),
    ("mu", 'μ'),
    ("nu", 'ν'),
    ("xi", 'ξ'),
    ("omicron", 'ο'),
    ("pi", 'π'),
    ("rho", 'ρ'),
    ("sigma", 'σ'),
    ("varsigma", 'ς'),
    ("tau", 'τ'),
    ("upsilon", 'υ'),
    ("phi", 'φ'),
    ("varphi", 'ϕ'),
    ("chi", 'χ'),
    ("psi", 'ψ'),
    ("omega", 'ω'),
    ("Gamma", 'Γ'),
    ("Delta", 'Δ'),
    ("Theta", 'Θ'),
    ("Lambda", 'Λ'),
    ("Xi", 'Ξ'),
    ("Pi", 'Π'),
    ("Sigma", 'Σ'),
    ("Upsilon", 'Υ'),
    ("Phi", 'Φ'),
    ("Psi", 'Ψ'),
    ("Omega", 'Ω'),
    ("varpi", 'ϖ'),
];
const SIGNS: &[(&str, &str, Class)] = {
    use Class::{Big, Binary as B, Close as C, Comma, Open as O, Plain as P, Relation as R};
    &[
        ("sum", "∑", Big),
        ("prod", "∏", Big),
        ("coprod", "∐", Big),
        ("int", "∫", Big),
        ("iint", "∬", Big),
        ("iiint", "∭", Big),
        ("oint", "∮", Big),
        ("bigcup", "⋃", Big),
        ("bigcap", "⋂", Big),
        ("pm", "±", B),
        ("mp", "∓", B),
        ("times", "×", B),
        ("div", "÷", B),
        ("cdot", "·", B),
        ("ast", "∗", B),
        ("star", "⋆", B),
        ("circ", "∘", B),
        ("bullet", "•", B),
        ("oplus", "⊕", B),
        ("ominus", "⊖", B),
        ("otimes", "⊗", B),
        ("cup", "∪", B),
        ("cap", "∩", B),
        ("setminus", "∖", B),
        ("wedge", "∧", B),
        ("land", "∧", B),
        ("vee", "∨", B),
        ("lor", "∨", B),
        ("bmod", "mod", B),
        ("le", "≤", R),
        ("leq", "≤", R),
        ("ge", "≥", R),
        ("geq", "≥", R),
        ("ne", "≠", R),
        ("neq", "≠", R),
        ("approx", "≈", R),
        ("equiv", "≡", R),
        ("sim", "∼", R),
        ("simeq", "≃", R),
        ("cong", "≅", R),
        ("propto", "∝", R),
        ("ll", "≪", R),
        ("gg", "≫", R),
        ("in", "∈", R),
        ("notin", "∉", R),
        ("ni", "∋", R),
        ("subset", "⊂", R),
        ("supset", "⊃", R),
        ("subseteq", "⊆", R),
        ("supseteq", "⊇", R),
        ("mid", "|", R),
        ("parallel", "∥", R),
        ("perp", "⊥", R),
        ("vdash", "⊢", R),
        ("models", "⊨", R),
        ("prec", "≺", R),
        ("succ", "≻", R),
        ("to", "→", R),
        ("rightarrow", "→", R),
        ("leftarrow", "←", R),
        ("gets", "←", R),
        ("leftrightarrow", "↔", R),
        ("Rightarrow", "⇒", R),
        ("Leftarrow", "⇐", R),
        ("Leftrightarrow", "⇔", R),
        ("implies", "⇒", R),
        ("iff", "⇔", R),
        ("mapsto", "↦", R),
        ("longrightarrow", "⟶", R),
        ("uparrow", "↑", R),
        ("downarrow", "↓", R),
        ("coloneqq", "≔", R),
        ("langle", "⟨", O),
        ("lfloor", "⌊", O),
        ("lceil", "⌈", O),
        ("lvert", "|", O),
        ("lVert", "‖", O),
        ("lbrace", "{", O),
        ("lbrack", "[", O),
        ("rangle", "⟩", C),
        ("rfloor", "⌋", C),
        ("rceil", "⌉", C),
        ("rvert", "|", C),
        ("rVert", "‖", C),
        ("rbrace", "}", C),
        ("rbrack", "]", C),
        ("infty", "∞", P),
        ("partial", "∂", P),
        ("nabla", "∇", P),
        ("forall", "∀", P),
        ("exists", "∃", P),
        ("nexists", "∄", P),
        ("emptyset", "∅", P),
        ("varnothing", "∅", P),
        ("neg", "¬", P),
        ("lnot", "¬", P),
        ("hbar", "ħ", P),
        ("ell", "ℓ", P),
        ("Re", "ℜ", P),
        ("Im", "ℑ", P),
        ("aleph", "ℵ", P),
        ("angle", "∠", P),
        ("triangle", "△", P),
        ("prime", "′", P),
        ("degree", "°", P),
        ("dagger", "†", P),
        ("ddagger", "‡", P),
        ("ldots", "…", P),
        ("dots", "…", P),
        ("cdots", "⋯", P),
        ("vdots", "⋮", P),
        ("ddots", "⋱", P),
        ("therefore", "∴", R),
        ("because", "∵", R),
        ("Vert", "‖", P),
        ("vert", "|", P),
        ("backslash", "\\", P),
        ("colon", ":", Comma),
        ("square", "□", P),
    ]
};
const NAMES: [&str; 32] = [
    "sin", "cos", "tan", "cot", "sec", "csc", "sinh", "cosh", "tanh", "coth", "arcsin", "arccos", "arctan", "log",
    "ln", "lg", "exp", "ker", "dim", "deg", "arg", "hom", "Pr", "lim", "max", "min", "sup", "inf", "det", "gcd",
    "limsup", "liminf",
];
const LIMITS: [&str; 9] = ["lim", "max", "min", "sup", "inf", "det", "gcd", "limsup", "liminf"];
const ACCENTS: [(&str, char); 11] = [
    ("hat", '^'),
    ("widehat", '^'),
    ("bar", '-'),
    ("overline", '='),
    ("vec", '>'),
    ("overrightarrow", '>'),
    ("dot", '.'),
    ("ddot", ':'),
    ("tilde", '~'),
    ("widetilde", '~'),
    ("underline", '_'),
];
fn sign(text: impl Into<String>, face: Face, class: Class) -> Part {
    Part::Sign {
        text: text.into(),
        face,
        class,
        size: 1.0,
    }
}

impl Reader<'_> {
    fn peek(&self) -> Option<char> {
        self.c.get(self.at).copied()
    }
    fn room(&mut self) {
        loop {
            match self.peek() {
                Some(c) if c.is_whitespace() => self.at += 1,
                Some('%') => {
                    while self.peek().is_some_and(|c| c != '\n') {
                        self.at += 1;
                    }
                }
                _ => return,
            }
        }
    }
    fn fail<T>(&self, at: usize, m: impl Into<String>) -> Read<T> {
        Err((at, m.into()))
    }
    fn command(&mut self) -> String {
        // The backslash was seen.
        self.at += 1;
        let from = self.at;
        while self.peek().is_some_and(|c| c.is_ascii_alphabetic()) {
            self.at += 1;
        }
        if self.at == from && self.at < self.c.len() {
            self.at += 1;
        }
        self.c[from..self.at].iter().collect()
    }
    fn next_is(&self, s: &str) -> bool {
        let n = s.chars().count();
        self.c.len() >= self.at + n
            && s.chars().eq(self.c[self.at..self.at + n].iter().copied())
            && !(s.len() > 2 && s.starts_with('\\') && self.c.get(self.at + n).is_some_and(|c| c.is_ascii_alphabetic()))
    }
    /// Words in braces as they are written.
    fn words(&mut self) -> Read<String> {
        self.room();
        if self.peek() != Some('{') {
            return self.fail(self.at, "an opening brace is missing");
        }
        let from = self.at + 1;
        let mut deep = 0;
        while let Some(c) = self.peek() {
            self.at += 1;
            deep += (c == '{') as i32 - (c == '}') as i32;
            if deep == 0 {
                return Ok(self.c[from..self.at - 1].iter().collect());
            }
        }
        self.fail(from - 1, "a closing brace is missing")
    }
    /// Rows and columns up to the end of an environment, or of the formula.
    fn grid(&mut self, end: Option<&str>, deep: usize) -> Read<Vec<Vec<Part>>> {
        let mut rows = vec![vec![]];
        let from = self.at;
        loop {
            let cell = self.row(deep)?;
            if let Some(r) = rows.last_mut() {
                r.push(cell);
            }
            match self.peek() {
                Some('&') => self.at += 1,
                Some('\\') if self.next_is("\\\\") => {
                    self.at += 2;
                    if self.peek() == Some('*') {
                        self.at += 1;
                    }
                    if self.peek() == Some('[') {
                        while self.peek().is_some_and(|c| c != ']') {
                            self.at += 1;
                        }
                        self.at += 1;
                    }
                    rows.push(vec![]);
                }
                Some('\\') if self.next_is("\\end") => {
                    let at = self.at;
                    self.at += 4;
                    let name = self.words()?;
                    if Some(name.as_str()) != end {
                        return self.fail(at, "this end has no beginning");
                    }
                    break;
                }
                None if end.is_none() => break,
                None => return self.fail(from, format!("the end of {} is missing", end.unwrap_or(""))),
                Some(c) => return self.fail(self.at, format!("“{c}” has no partner")),
            }
        }
        // A last row without anything is only a line end too many.
        if rows.len() > 1
            && rows
                .last()
                .is_some_and(|r| r.iter().all(|c| matches!(c, Part::Row(v) if v.is_empty())))
        {
            rows.pop();
        }
        Ok(rows)
    }
    fn lines(&mut self, end: Option<&str>, deep: usize) -> Read<Part> {
        let mut rows = self.grid(end, deep)?;
        if rows.len() == 1 && rows[0].len() == 1 {
            return Ok(rows.remove(0).remove(0));
        }
        let several = rows.iter().any(|r| r.len() > 1);
        let align = if several {
            vec![Align::End, Align::Start]
        } else {
            vec![Align::Centre]
        };
        Ok(Part::Grid {
            rows,
            align,
            gap: 0.0,
            small: false,
        })
    }
    /// Everything up to a sign that ends a group.
    fn row(&mut self, deep: usize) -> Read<Part> {
        if deep > DEEP {
            return self.fail(self.at, "it is nested too deeply");
        }
        let mut out: Vec<Part> = vec![];
        loop {
            self.room();
            self.parts += 1;
            if self.parts > PARTS {
                return self.fail(self.at, "it has too many parts");
            }
            let Some(c) = self.peek() else { break };
            if matches!(c, '}' | '&') || self.next_is("\\\\") || self.next_is("\\end") || self.next_is("\\right") {
                break;
            }
            if matches!(c, '^' | '_' | '\'') {
                let base = out.pop().unwrap_or(Part::Row(vec![]));
                let p = self.scripts(base, deep)?;
                out.push(p);
                continue;
            }
            if let Some(p) = self.one(deep, false)? {
                out.push(p);
            }
        }
        Ok(Part::Row(out))
    }
    fn scripts(&mut self, base: Part, deep: usize) -> Read<Part> {
        let (mut up, mut down): (Vec<Part>, Option<Part>) = (vec![], None);
        let limits = match &base {
            Part::Sign {
                text,
                class: Class::Big,
                ..
            } => !matches!(text.as_str(), "∫" | "∬" | "∭" | "∮"),
            Part::Sign { text, .. } => LIMITS.contains(&text.as_str()),
            _ => false,
        };
        let mut raised = false;
        loop {
            self.room();
            let at = self.at;
            match self.peek() {
                Some('\'') => {
                    self.at += 1;
                    up.push(sign("′", ROMAN, Class::Plain));
                }
                Some('^') => {
                    self.at += 1;
                    if std::mem::replace(&mut raised, true) {
                        return self.fail(at, "it is raised twice; use braces");
                    }
                    up.push(self.needed(deep)?);
                }
                Some('_') => {
                    self.at += 1;
                    if down.is_some() {
                        return self.fail(at, "it is lowered twice; use braces");
                    }
                    down = Some(self.needed(deep)?);
                }
                Some('\\') if self.next_is("\\limits") => self.at += 7,
                Some('\\') if self.next_is("\\nolimits") => self.at += 9,
                _ => break,
            }
        }
        Ok(Part::Scripts {
            base: Box::new(base),
            up: (!up.is_empty()).then(|| Box::new(Part::Row(up))),
            down: down.map(Box::new),
            limits,
        })
    }
    /// The next part, which a command cannot do without.
    fn needed(&mut self, deep: usize) -> Read<Part> {
        self.room();
        let at = self.at;
        match self.peek() {
            None | Some('}' | '&' | '^' | '_') => self.fail(at, "something is missing here"),
            _ => match self.one(deep + 1, true)? {
                Some(p) => Ok(p),
                None => self.fail(at, "something is missing here"),
            },
        }
    }
    fn bracket(&mut self) -> Read<char> {
        self.room();
        let at = self.at;
        let c = match self.peek() {
            Some('\\') => {
                let name = self.command();
                let known = SIGNS.iter().find(|s| s.0 == name).and_then(|s| s.1.chars().next());
                match name.as_str() {
                    "{" | "}" => name.chars().next(),
                    "|" => Some('‖'),
                    _ => known,
                }
            }
            c => {
                self.at += 1;
                c
            }
        };
        match c {
            Some('<') => Ok('⟨'),
            Some('>') => Ok('⟩'),
            Some(c) if "()[]{}|‖/.⟨⟩⌊⌋⌈⌉".contains(c) => Ok(c),
            _ => self.fail(at, "a bracket is missing here"),
        }
    }
    fn one(&mut self, deep: usize, single: bool) -> Read<Option<Part>> {
        if deep > DEEP {
            return self.fail(self.at, "it is nested too deeply");
        }
        let at = self.at;
        let Some(c) = self.peek() else { return Ok(None) };
        let italic = Face { italic: true, ..ROMAN };
        if c == '{' {
            self.at += 1;
            let r = self.row(deep + 1)?;
            if self.peek() != Some('}') {
                return self.fail(at, "a closing brace is missing");
            }
            self.at += 1;
            return Ok(Some(r));
        }
        if c != '\\' {
            self.at += 1;
            let class = match c {
                '+' | '*' => Class::Binary,
                '-' => return Ok(Some(sign("−", ROMAN, Class::Binary))),
                '=' | '<' | '>' | ':' => Class::Relation,
                '(' | '[' => Class::Open,
                ')' | ']' | '!' => Class::Close,
                ',' | ';' => Class::Comma,
                '$' | '#' => return self.fail(at, format!("“{c}” cannot stand here")),
                '~' => return Ok(Some(Part::Space(0.3))),
                _ => Class::Plain,
            };
            if c.is_ascii_digit() && !single {
                let mut n = c.to_string();
                while let Some(d) = self.peek().filter(|d| {
                    d.is_ascii_digit() || *d == '.' && self.c.get(self.at + 1).is_some_and(char::is_ascii_digit)
                }) {
                    n.push(d);
                    self.at += 1;
                }
                return Ok(Some(sign(n, ROMAN, Class::Plain)));
            }
            let face = if c.is_alphabetic() { italic } else { ROMAN };
            return Ok(Some(sign(c, face, class)));
        }
        let name = self.command();
        if let Some(g) = GREEK.iter().find(|g| g.0 == name) {
            let face = if g.1.is_lowercase() { italic } else { ROMAN };
            return Ok(Some(sign(g.1, face, Class::Plain)));
        }
        if let Some(s) = SIGNS.iter().find(|s| s.0 == name) {
            return Ok(Some(sign(s.1, ROMAN, s.2)));
        }
        if NAMES.contains(&name.as_str()) {
            return Ok(Some(sign(name, ROMAN, Class::Big)));
        }
        if let Some(a) = ACCENTS.iter().find(|a| a.0 == name) {
            let inside = Box::new(self.needed(deep)?);
            return Ok(Some(Part::Accent { sign: a.1, inside }));
        }
        let family = |f: &'static str| Face { family: f, ..ROMAN };
        Ok(Some(match name.as_str() {
            "," | "thinspace" => Part::Space(0.167),
            ":" | ">" | "medspace" => Part::Space(0.222),
            ";" | "thickspace" => Part::Space(0.278),
            "!" => Part::Space(-0.167),
            " " | "\n" => Part::Space(0.3),
            "quad" => Part::Space(1.0),
            "qquad" => Part::Space(2.0),
            "{" => sign("{", ROMAN, Class::Open),
            "}" => sign("}", ROMAN, Class::Close),
            "|" => sign("‖", ROMAN, Class::Plain),
            "%" | "$" | "#" | "&" | "_" => sign(name, ROMAN, Class::Plain),
            "displaystyle" | "textstyle" | "scriptstyle" | "nonumber" | "notag" | "limits" | "nolimits" | "relax" => {
                return Ok(None)
            }
            "label" => {
                self.words()?;
                return Ok(None);
            }
            "tag" => {
                let t = self.words()?;
                self.tag = Some(sign(format!("({t})"), ROMAN, Class::Plain));
                return Ok(None);
            }
            "frac" | "dfrac" | "tfrac" | "cfrac" | "binom" => {
                let (over, under) = (Box::new(self.needed(deep)?), Box::new(self.needed(deep)?));
                let f = Part::Fraction {
                    over,
                    under,
                    bar: name != "binom",
                    size: if name == "tfrac" { 0.7 } else { 1.0 },
                };
                if name == "binom" {
                    Part::Between {
                        left: '(',
                        right: ')',
                        inside: Box::new(f),
                    }
                } else {
                    f
                }
            }
            "sqrt" => {
                self.room();
                let mut index = None;
                if self.peek() == Some('[') {
                    let end = self.c[self.at..].iter().position(|c| *c == ']');
                    let Some(end) = end.map(|e| self.at + e) else {
                        return self.fail(self.at, "a bracket has no partner");
                    };
                    let mut r = Reader {
                        c: &self.c[..end],
                        at: self.at + 1,
                        parts: self.parts,
                        tag: None,
                    };
                    index = Some(Box::new(r.row(deep + 1)?));
                    if r.at != end {
                        return self.fail(r.at, "this cannot stand here");
                    }
                    self.at = end + 1;
                }
                Part::Root {
                    index,
                    inside: Box::new(self.needed(deep)?),
                }
            }
            "text" | "textrm" | "mathrm" | "operatorname" | "mbox" | "textit" | "textbf" | "mathsf" | "mathtt"
            | "texttt"
                if !matches!(name.as_str(), "mathrm" | "mathsf" | "mathtt") =>
            {
                let face = match name.as_str() {
                    "textit" => italic,
                    "textbf" => Face { bold: true, ..ROMAN },
                    "texttt" => family("Courier New"),
                    _ => ROMAN,
                };
                let t = self.words()?;
                if t.contains(['\\', '$', '{']) {
                    return self.fail(at, "words here cannot hold commands");
                }
                sign(
                    t,
                    face,
                    if name == "operatorname" {
                        Class::Big
                    } else {
                        Class::Plain
                    },
                )
            }
            "mathrm" | "mathbf" | "mathit" | "boldsymbol" | "bm" | "mathsf" | "mathtt" | "mathbb" | "mathcal"
            | "mathscr" | "mathfrak" => {
                let p = self.needed(deep)?;
                dressed(p, &name).map_err(|m| (at, m))?
            }
            "stackrel" | "overset" => {
                let up = Some(Box::new(self.needed(deep)?));
                Part::Scripts {
                    base: Box::new(self.needed(deep)?),
                    up,
                    down: None,
                    limits: true,
                }
            }
            "underset" => {
                let down = Some(Box::new(self.needed(deep)?));
                Part::Scripts {
                    base: Box::new(self.needed(deep)?),
                    up: None,
                    down,
                    limits: true,
                }
            }
            "not" => match self.needed(deep)? {
                Part::Sign {
                    text,
                    face,
                    class,
                    size,
                } => {
                    const NOT: [(&str, &str); 9] = [
                        ("=", "≠"),
                        ("∈", "∉"),
                        ("<", "≮"),
                        (">", "≯"),
                        ("≤", "≰"),
                        ("≥", "≱"),
                        ("⊂", "⊄"),
                        ("≡", "≢"),
                        ("∃", "∄"),
                    ];
                    match NOT.iter().find(|n| n.0 == text) {
                        Some(n) => Part::Sign {
                            text: n.1.into(),
                            face,
                            class,
                            size,
                        },
                        None => return self.fail(at, "this cannot be crossed out here"),
                    }
                }
                _ => return self.fail(at, "this cannot be crossed out here"),
            },
            "pmod" => {
                let p = self.needed(deep)?;
                let words = Part::Row(vec![sign("mod", ROMAN, Class::Plain), Part::Space(0.3), p]);
                Part::Row(vec![
                    Part::Space(1.0),
                    Part::Between {
                        left: '(',
                        right: ')',
                        inside: Box::new(words),
                    },
                ])
            }
            "left" => {
                let left = self.bracket()?;
                let inside = self.row(deep + 1)?;
                if !self.next_is("\\right") {
                    return self.fail(at, "\\left has no \\right");
                }
                self.at += 6;
                let right = self.bracket()?;
                Part::Between {
                    left,
                    right,
                    inside: Box::new(inside),
                }
            }
            "big" | "Big" | "bigg" | "Bigg" | "bigl" | "bigr" | "Bigl" | "Bigr" | "middle" => {
                let b = self.bracket()?;
                let size = match name.to_ascii_lowercase().trim_end_matches(['l', 'r']) {
                    "bigg" => 2.0,
                    _ if name.starts_with('B') => 1.6,
                    _ => 1.25,
                };
                let class = if "([{⟨⌊⌈".contains(b) {
                    Class::Open
                } else {
                    Class::Close
                };
                Part::Sign {
                    text: b.to_string(),
                    face: ROMAN,
                    class,
                    size,
                }
            }
            "begin" => {
                let env = self.words()?;
                let kind = env.trim_end_matches('*').to_owned();
                let mut align = vec![Align::Centre];
                if kind == "array" {
                    let a = self.words()?;
                    if a.chars().any(|c| !matches!(c, 'l' | 'c' | 'r' | ' ' | '|')) {
                        return self.fail(at, "these columns are not known");
                    }
                    let one = |c| match c {
                        'l' => Some(Align::Start),
                        'r' => Some(Align::End),
                        'c' => Some(Align::Centre),
                        _ => None,
                    };
                    align = a.chars().filter_map(one).collect();
                }
                let around = match kind.as_str() {
                    "pmatrix" => ('(', ')'),
                    "bmatrix" => ('[', ']'),
                    "Bmatrix" => ('{', '}'),
                    "vmatrix" => ('|', '|'),
                    "Vmatrix" => ('‖', '‖'),
                    "cases" => ('{', '.'),
                    "matrix" | "smallmatrix" | "array" | "aligned" | "align" | "alignat" | "split" | "gathered"
                    | "gather" | "equation" | "eqnarray" => ('.', '.'),
                    _ => return self.fail(at, format!("{env} is not known")),
                };
                let rows = self.grid(Some(&env), deep + 1)?;
                let mut gap = 1.0;
                match kind.as_str() {
                    "aligned" | "align" | "split" | "eqnarray" => (align, gap) = (vec![Align::End, Align::Start], 0.0),
                    "cases" => align = vec![Align::Start],
                    _ => {}
                }
                let g = Part::Grid {
                    rows,
                    align,
                    gap,
                    small: kind == "smallmatrix",
                };
                if around == ('.', '.') {
                    g
                } else {
                    Part::Between {
                        left: around.0,
                        right: around.1,
                        inside: Box::new(g),
                    }
                }
            }
            "" => return self.fail(at, "a sign is missing after the backslash"),
            _ => return self.fail(at, format!("\\{name} is not known")),
        }))
    }
}
/// The same signs in another kind of letters.
fn dressed(p: Part, how: &str) -> Result<Part, String> {
    let double = |c: char| -> Option<char> {
        Some(match c {
            'C' => 'ℂ',
            'H' => 'ℍ',
            'N' => 'ℕ',
            'P' => 'ℙ',
            'Q' => 'ℚ',
            'R' => 'ℝ',
            'Z' => 'ℤ',
            'A'..='Z' => char::from_u32(0x1D538 + c as u32 - 'A' as u32)?,
            'a'..='z' => char::from_u32(0x1D552 + c as u32 - 'a' as u32)?,
            '1' => '𝟙',
            _ => return None,
        })
    };
    Ok(match p {
        Part::Row(v) => Part::Row(v.into_iter().map(|p| dressed(p, how)).collect::<Result<_, _>>()?),
        Part::Sign {
            text,
            mut face,
            class,
            size,
        } => {
            let mut text = text;
            match how {
                "mathrm" => face = ROMAN,
                "mathbf" => face = Face { bold: true, ..ROMAN },
                "boldsymbol" | "bm" => face.bold = true,
                "mathit" => face.italic = true,
                "mathsf" => {
                    face = Face {
                        family: "Arial",
                        ..ROMAN
                    }
                }
                "mathtt" => {
                    face = Face {
                        family: "Courier New",
                        ..ROMAN
                    }
                }
                "mathbb" => {
                    text = text
                        .chars()
                        .map(double)
                        .collect::<Option<_>>()
                        .ok_or("these letters have no such form")?;
                    face = ROMAN;
                }
                // There is no script or broken letter in the fonts that come with the application.
                _ => return Err(format!("\\{how} is not known")),
            }
            Part::Sign {
                text,
                face,
                class,
                size,
            }
        }
        Part::Scripts { base, up, down, limits } => Part::Scripts {
            base: Box::new(dressed(*base, how)?),
            up,
            down,
            limits,
        },
        p => p,
    })
}

/// Something laid out around its baseline at height 0; `up` and `down` are both positive.
#[derive(Debug, Clone, Default)]
struct Box_ {
    w: f64,
    up: f64,
    down: f64,
    ops: Vec<Op>,
}
impl Box_ {
    fn add(&mut self, b: Box_, x: f64, y: f64) {
        self.up = self.up.max(b.up - y);
        self.down = self.down.max(b.down + y);
        self.w = self.w.max(x + b.w);
        if !b.ops.is_empty() {
            self.ops.push(Op::moved(x, y, b.ops));
        }
    }
    fn join(&mut self, b: Box_, gap: f64) {
        let x = self.w + gap;
        self.add(b, x, 0.0);
    }
}
struct Pen<'a> {
    ink: &'a mut Ink,
    colour: [u8; 3],
    failed: bool,
}
/// Height of the line fractions stand on.
const AXIS: f64 = 0.25;
impl Pen<'_> {
    fn look(&self, face: Face, size: f64) -> Look {
        Look {
            family: face.family.into(),
            size,
            bold: face.bold,
            italic: face.italic,
            colour: self.colour,
            ..Default::default()
        }
    }
    fn stroke(&self, path: Vec<Seg>, width: f64) -> Op {
        Op::Path {
            path,
            fill: None,
            stroke: Some(Stroke {
                colour: self.colour,
                alpha: 1.0,
                width,
                dash: vec![],
                round: true,
            }),
        }
    }
    fn text(&mut self, t: &str, face: Face, size: f64) -> Box_ {
        let l = self.look(face, size);
        let mut b = Box_::default();
        match self.ink.put(t, &l, 0.0, 0.0, &mut b.ops) {
            Ok(w) => b.w = w,
            Err(_) => self.failed = true,
        }
        let tall = t
            .chars()
            .any(|c| c.is_uppercase() || c.is_ascii_digit() || "bdfhklitβδζθλξφψℝℤℕℚℂ|()[]{}/∑∏∫!?′".contains(c));
        let low = t.chars().any(|c| "gjpqyβγζημξρφχψς,;()[]{}|/∑∏∫".contains(c));
        (b.up, b.down) = (
            size * if tall { 0.69 } else { 0.47 },
            size * if low { 0.21 } else { 0.01 },
        );
        // Slanted letters lean over their right edge.
        if face.italic && tall {
            b.w += size * 0.04;
        }
        b
    }
    fn lay(&mut self, p: &Part, size: f64, display: bool) -> Box_ {
        match p {
            Part::Space(em) => Box_ {
                w: em * size,
                ..Default::default()
            },
            Part::Sign {
                text,
                face,
                class,
                size: k,
            } => {
                if *k > 1.0 {
                    let c = text.chars().next().unwrap_or('.');
                    return self.fence(c, size * k * 0.55, size * k * 0.55, size);
                }
                let mut b = if *class == Class::Big && display && text.chars().count() == 1 {
                    let big = size * 1.45;
                    let mut b = self.text(text, *face, big);
                    // Centred on the line fractions stand on.
                    let y = (b.up - b.down) / 2.0 - AXIS * size;
                    let ops = std::mem::take(&mut b.ops);
                    Box_ {
                        w: b.w,
                        up: b.up - y,
                        down: b.down + y,
                        ops: vec![Op::moved(0.0, y, ops)],
                    }
                } else {
                    self.text(text, *face, size)
                };
                if text.contains("⋮") || text.contains("⋱") {
                    b.up = b.up.max(size * 0.8);
                }
                b
            }
            Part::Row(v) => self.row(v, size, display),
            Part::Fraction {
                over,
                under,
                bar,
                size: k,
            } => {
                let inner = if display && *k >= 1.0 { size } else { size * 0.72 };
                let (o, u) = (self.lay(over, inner, false), self.lay(under, inner, false));
                let pad = size * 0.12;
                let w = o.w.max(u.w) + 2.0 * pad;
                let axis = -AXIS * size;
                let gap = size * if display { 0.2 } else { 0.12 };
                let mut b = Box_ {
                    w: w + pad,
                    ..Default::default()
                };
                let (ow, uw, od, uu) = (o.w, u.w, o.down, u.up);
                b.add(o, pad / 2.0 + (w - ow) / 2.0, axis - gap - od);
                b.add(u, pad / 2.0 + (w - uw) / 2.0, axis + gap + uu);
                if *bar {
                    b.ops
                        .push(self.stroke(vec![Seg::M(pad / 2.0, axis), Seg::L(pad / 2.0 + w, axis)], size * 0.05));
                }
                b
            }
            Part::Root { index, inside } => {
                let i = self.lay(inside, size, display);
                let (up, down) = (i.up.max(size * 0.5) + size * 0.16, i.down + size * 0.05);
                let mut b = Box_::default();
                let mut x = 0.0;
                if let Some(n) = index {
                    let n = self.lay(n, size * 0.5, false);
                    let w = n.w;
                    b.add(n, 0.0, -(up * 0.45).max(size * 0.4));
                    x = (w - size * 0.25).max(0.0);
                }
                let s = size * 0.55;
                let line = vec![
                    Seg::M(x, -size * 0.2),
                    Seg::L(x + s * 0.25, -size * 0.28),
                    Seg::L(x + s * 0.55, down),
                    Seg::L(x + s, -up),
                    Seg::L(x + s + i.w + size * 0.08, -up),
                ];
                let w = x + s + i.w + size * 0.1;
                b.add(i, x + s + size * 0.02, 0.0);
                b.ops.push(self.stroke(line, size * 0.05));
                (b.w, b.up, b.down) = (w, b.up.max(up + size * 0.05), b.down.max(down));
                b
            }
            Part::Scripts { base, up, down, limits } => {
                let small = (size * 0.7).max(size.min(5.0));
                let b = self.lay(base, size, display);
                let u = up.as_ref().map(|p| self.lay(p, small, false));
                let d = down.as_ref().map(|p| self.lay(p, small, false));
                // Limits of a sum stand above and below it where there is room.
                let named = matches!(&**base, Part::Sign { class: Class::Big, .. });
                if *limits && (display || !named) {
                    let w = [Some(&b), u.as_ref(), d.as_ref()]
                        .into_iter()
                        .flatten()
                        .map(|b| b.w)
                        .fold(0.0, f64::max);
                    let mut out = Box_ {
                        w,
                        ..Default::default()
                    };
                    let (bu, bd) = (b.up, b.down);
                    let gap = size * 0.12;
                    let bw = b.w;
                    out.add(b, (w - bw) / 2.0, 0.0);
                    if let Some(u) = u {
                        let (x, y) = ((w - u.w) / 2.0, -bu - gap - u.down);
                        out.add(u, x, y);
                    }
                    if let Some(d) = d {
                        let (x, y) = ((w - d.w) / 2.0, bd + gap + d.up);
                        out.add(d, x, y);
                    }
                    return out;
                }
                let (bu, bd, x) = (b.up, b.down, b.w + size * 0.03);
                let mut out = b;
                let mut high = -(bu - small * 0.35).max(size * 0.36);
                let mut low = (bd + small * 0.12).max(size * 0.16);
                if let (Some(u), Some(d)) = (&u, &d) {
                    let gap = low - d.up - (high + u.down);
                    if gap < size * 0.08 {
                        high -= (size * 0.08 - gap) / 2.0;
                        low += (size * 0.08 - gap) / 2.0;
                    }
                }
                if let Some(u) = u {
                    out.add(u, x, high);
                }
                if let Some(d) = d {
                    out.add(d, x, low);
                }
                out
            }
            Part::Between { left, right, inside } => {
                let i = self.lay(inside, size, display);
                let half = (i.up - AXIS * size).max(i.down + AXIS * size).max(size * 0.45) + size * 0.06;
                let mut b = self.fence(*left, half, half, size);
                b.join(i, 0.0);
                let r = self.fence(*right, half, half, size);
                b.join(r, 0.0);
                b
            }
            Part::Grid {
                rows,
                align,
                gap,
                small,
            } => {
                let size = if *small { size * 0.7 } else { size };
                let cells: Vec<Vec<Box_>> = rows
                    .iter()
                    .map(|r| r.iter().map(|c| self.lay(c, size, display && *gap == 0.0)).collect())
                    .collect();
                let count = cells.iter().map(Vec::len).max().unwrap_or(0);
                let width: Vec<f64> = (0..count)
                    .map(|c| cells.iter().filter_map(|r| r.get(c)).map(|b| b.w).fold(0.0, f64::max))
                    .collect();
                let heights: Vec<(f64, f64)> = cells
                    .iter()
                    .map(|r| {
                        r.iter()
                            .fold((size * 0.7, size * 0.22), |h, b| (h.0.max(b.up), h.1.max(b.down)))
                    })
                    .collect();
                let lead = size * if *gap == 0.0 { 0.45 } else { 0.28 };
                let tall = heights.iter().map(|h| h.0 + h.1).sum::<f64>() + lead * (rows.len().max(1) - 1) as f64;
                let mut out = Box_::default();
                let mut y = -tall / 2.0 - AXIS * size;
                for (r, h) in cells.into_iter().zip(&heights) {
                    y += h.0;
                    let mut x = 0.0;
                    for (c, b) in r.into_iter().enumerate() {
                        let a = align[c % align.len()];
                        let free = width[c] - b.w;
                        let dx = match a {
                            Align::End => free,
                            Align::Centre => free / 2.0,
                            _ => 0.0,
                        };
                        // Pairs of an aligned line stand apart from each other.
                        out.add(b, x + dx, y);
                        x += width[c]
                            + if *gap > 0.0 {
                                gap * size
                            } else if c % 2 == 1 {
                                size * 2.0
                            } else {
                                size * 0.28
                            };
                    }
                    y += h.1 + lead;
                }
                out.w = width.iter().sum::<f64>()
                    + (0..count.saturating_sub(1))
                        .map(|c| {
                            if *gap > 0.0 {
                                gap * size
                            } else if c % 2 == 1 {
                                size * 2.0
                            } else {
                                size * 0.28
                            }
                        })
                        .sum::<f64>();
                out
            }
            Part::Accent { sign, inside } => {
                let i = self.lay(inside, size, display);
                let (w, top) = (i.w, -i.up - size * 0.1);
                let mut b = Box_ {
                    w,
                    up: i.up + size * 0.28,
                    down: i.down,
                    ops: vec![],
                };
                let low = i.down + size * 0.12;
                b.add(i, 0.0, 0.0);
                let mid = w / 2.0 + size * 0.05;
                let half = (w / 2.0).min(size * 0.28).max(size * 0.12);
                let thin = size * 0.05;
                let dot = |x: f64| vec![Seg::M(x, top - size * 0.03), Seg::L(x + 0.01, top - size * 0.03)];
                match sign {
                    '^' => b.ops.push(self.stroke(
                        vec![
                            Seg::M(mid - half, top),
                            Seg::L(mid, top - size * 0.14),
                            Seg::L(mid + half, top),
                        ],
                        thin,
                    )),
                    '-' => b
                        .ops
                        .push(self.stroke(vec![Seg::M(mid - half, top), Seg::L(mid + half, top)], thin)),
                    '=' => b.ops.push(self.stroke(vec![Seg::M(0.0, top), Seg::L(w, top)], thin)),
                    '_' => {
                        b.ops.push(self.stroke(vec![Seg::M(0.0, low), Seg::L(w, low)], thin));
                        (b.up, b.down) = (b.up - size * 0.28, low + thin);
                    }
                    '>' => {
                        let (l, r) = if w > size { (0.0, w) } else { (mid - half, mid + half) };
                        let y = top - size * 0.05;
                        let a = size * 0.09;
                        b.ops.push(self.stroke(
                            vec![
                                Seg::M(l, y),
                                Seg::L(r, y),
                                Seg::M(r - a, y - a * 0.8),
                                Seg::L(r, y),
                                Seg::L(r - a, y + a * 0.8),
                            ],
                            thin,
                        ));
                    }
                    '.' => b.ops.push(self.stroke(dot(mid), size * 0.11)),
                    ':' => {
                        b.ops.push(self.stroke(dot(mid - size * 0.12), size * 0.11));
                        b.ops.push(self.stroke(dot(mid + size * 0.12), size * 0.11));
                    }
                    _ => {
                        let (h, y) = (size * 0.08, top - size * 0.03);
                        let wave = Seg::C(
                            mid - half * 0.3,
                            y - h * 2.2,
                            mid + half * 0.3,
                            y + h * 2.2,
                            mid + half,
                            y - h * 0.4,
                        );
                        b.ops
                            .push(self.stroke(vec![Seg::M(mid - half, y + h * 0.4), wave], thin));
                    }
                }
                b
            }
        }
    }
    fn row(&mut self, v: &[Part], size: f64, display: bool) -> Box_ {
        let class = |p: &Part| match p {
            Part::Sign { class, .. } => Some(*class),
            Part::Scripts { base, .. } => match **base {
                Part::Sign { class, .. } => Some(class),
                _ => Some(Class::Plain),
            },
            Part::Space(_) => None,
            _ => Some(Class::Plain),
        };
        let mut b = Box_::default();
        let mut last: Option<Class> = None;
        for (i, p) in v.iter().enumerate() {
            let mut c = class(p);
            // A minus at the start is a sign of the number, not a step between two.
            let next = v[i + 1..].iter().find_map(class);
            if c == Some(Class::Binary)
                && (matches!(
                    last,
                    None | Some(Class::Binary | Class::Relation | Class::Open | Class::Comma | Class::Big)
                ) || matches!(next, None | Some(Class::Relation | Class::Close | Class::Comma)))
            {
                c = Some(Class::Plain);
            }
            let gap = match (last, c) {
                (Some(Class::Relation), Some(Class::Relation)) => 0.0,
                (Some(Class::Open), _) | (_, Some(Class::Close | Class::Comma)) => 0.0,
                (Some(Class::Relation), Some(_)) | (Some(_), Some(Class::Relation)) => 0.278,
                (Some(Class::Binary), Some(_)) | (Some(_), Some(Class::Binary)) => 0.222,
                (Some(Class::Comma), Some(_)) => 0.167,
                (Some(Class::Big), Some(Class::Open)) => 0.0,
                (Some(Class::Big), Some(_)) | (Some(Class::Plain | Class::Close), Some(Class::Big)) => 0.167,
                _ => 0.0,
            };
            // Signs in small print stand close.
            let gap = if size < 8.0 && !display && gap > 0.2 {
                gap * 0.4
            } else {
                gap
            };
            let laid = self.lay(p, size, display);
            b.join(laid, gap * size);
            last = c.or(last);
        }
        b
    }
    /// A bracket that reaches so far above and below the middle.
    fn fence(&mut self, c: char, up: f64, down: f64, size: f64) -> Box_ {
        let axis = -AXIS * size;
        let (t, z) = (axis - up, axis + down);
        let h = z - t;
        if c == '.' {
            return Box_ {
                w: size * 0.08,
                ..Default::default()
            };
        }
        if h < size * 1.15 && !matches!(c, '|' | '‖') {
            return self.text(&c.to_string(), ROMAN, size);
        }
        let s = size * 0.055;
        let mut w = size * 0.36;
        let mid = (t + z) / 2.0;
        let (l, r) = (size * 0.09, w - size * 0.07);
        let path = match c {
            '(' => vec![
                Seg::M(r, t),
                Seg::C(l - size * 0.04, t + h * 0.3, l - size * 0.04, z - h * 0.3, r, z),
            ],
            ')' => vec![
                Seg::M(l, t),
                Seg::C(r + size * 0.04, t + h * 0.3, r + size * 0.04, z - h * 0.3, l, z),
            ],
            '[' => vec![Seg::M(r, t), Seg::L(l, t), Seg::L(l, z), Seg::L(r, z)],
            ']' => vec![Seg::M(l, t), Seg::L(r, t), Seg::L(r, z), Seg::L(l, z)],
            '⌊' => vec![Seg::M(l, t), Seg::L(l, z), Seg::L(r, z)],
            '⌋' => vec![Seg::M(r, t), Seg::L(r, z), Seg::L(l, z)],
            '⌈' => vec![Seg::M(r, t), Seg::L(l, t), Seg::L(l, z)],
            '⌉' => vec![Seg::M(l, t), Seg::L(r, t), Seg::L(r, z)],
            '⟨' => vec![Seg::M(r, t), Seg::L(l, mid), Seg::L(r, z)],
            '⟩' => vec![Seg::M(l, t), Seg::L(r, mid), Seg::L(l, z)],
            '/' => vec![Seg::M(r, t), Seg::L(l, z)],
            '{' | '}' => {
                let (a, b) = if c == '{' { (r, l) } else { (l, r) };
                let m = (a + b) / 2.0;
                let q = (size * 0.25).min(h / 4.0);
                vec![
                    Seg::M(a, t),
                    Seg::C(m, t, m, t, m, t + q),
                    Seg::L(m, mid - q),
                    Seg::C(m, mid, b, mid, b, mid),
                    Seg::C(b, mid, m, mid, m, mid + q),
                    Seg::L(m, z - q),
                    Seg::C(m, z, m, z, a, z),
                ]
            }
            '|' => {
                w = size * 0.24;
                vec![Seg::M(w / 2.0, t), Seg::L(w / 2.0, z)]
            }
            _ => {
                w = size * 0.36;
                vec![
                    Seg::M(w * 0.35, t),
                    Seg::L(w * 0.35, z),
                    Seg::M(w * 0.65, t),
                    Seg::L(w * 0.65, z),
                ]
            }
        };
        Box_ {
            w,
            up: -t + s,
            down: z.max(0.0) + s,
            ops: vec![self.stroke(path, s)],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(tex: &str) -> Result<Drawing, Trouble> {
        draw(&mut Ink::new(), tex, 11.0, true, [0; 3])
    }
    #[test]
    fn common_formulas_are_drawn() {
        for t in [
            "a^2+b^2=c^2",
            r"\frac{-b\pm\sqrt{b^2-4ac}}{2a}",
            r"\sum_{i=1}^{n} i = \frac{n(n+1)}{2}",
            r"\int_0^\infty e^{-x^2}\,dx = \frac{\sqrt\pi}{2}",
            r"\begin{pmatrix} a & b \\ c & d \end{pmatrix}",
            r"f(x)=\begin{cases} x & \text{if } x>0 \\ 0 & \text{otherwise}\end{cases}",
            "\\begin{aligned} a &= b+c \\\\ &= d \\end{aligned}",
            r"a &= b \\ c &= d",
            r"\lim_{x\to 0}\frac{\sin x}{x}=1 \tag{7}",
            r"\left(\frac12\right)^n \sqrt[3]{x'} \hat{x} \vec{AB} \mathbb{R}\mathbf{v} x_1^2 % why",
        ] {
            let d = at(t).unwrap_or_else(|e| panic!("{t}: {e:?}"));
            assert!(d.w > 5.0 && d.h > 5.0 && d.drop > 0.0 && d.drop < d.h, "{t}");
        }
        assert!(at(r"\frac{a}{b}").unwrap().h > at("a").unwrap().h * 1.5);
    }
    #[test]
    fn mistakes_have_a_place_and_nothing_is_guessed() {
        let e = |t: &str| at(t).map(|_| ()).unwrap_err();
        assert_eq!((e("a\n+ \\nope b").line, e("a\n+ \\nope b").column), (1, 2));
        assert!(e("a\n+ \\nope b").message.contains("nope"));
        for t in [
            "",
            "{a",
            "a}",
            r"\frac{a}",
            r"\left( a",
            r"a \right)",
            "a^",
            "a^b^c",
            r"\begin{matrix} a",
            r"\end{x}",
            r"\begin{tikz}\end{tikz}",
            "a & b $",
            r"\sqrt[3",
            r"\",
            r"\input{/etc/passwd}",
            r"\def\a{b}",
            r"\mathcal{L}",
        ] {
            e(t);
        }
        for t in [
            "{".repeat(5000),
            r"\frac".repeat(5000),
            "a_{".repeat(5000),
            r"\left(".repeat(5000),
            "a^".repeat(5000),
        ] {
            e(&t);
        }
        let long = "x+".repeat(30_000);
        e(&long);
    }
}
