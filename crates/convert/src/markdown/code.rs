//! Colours for code: comments, words of the language, text and numbers. A line is never changed, only marked.

/// What a stretch of code is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hue {
    Plain,
    Comment,
    Word,
    Text,
    Number,
}
struct Rules {
    line: &'static [&'static str],
    block: Option<(&'static str, &'static str)>,
    quotes: &'static str,
    words: &'static str,
    /// Capital letters do not matter.
    any_case: bool,
}
const C_LIKE: Rules = Rules {
    line: &["//"],
    block: Some(("/*", "*/")),
    quotes: "\"'",
    words: "",
    any_case: false,
};
const HASH: Rules = Rules {
    line: &["#"],
    block: None,
    quotes: "\"'",
    words: "",
    any_case: false,
};

fn rules(language: &str) -> Option<Rules> {
    let l = language.to_ascii_lowercase();
    Some(match l.as_str() {
        "rust" | "rs" => Rules { quotes: "\"", words: "as async await break const continue crate dyn else enum extern false fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait true type unsafe use where while", ..C_LIKE },
        "js" | "javascript" | "ts" | "typescript" | "jsx" | "tsx" | "mjs" => Rules { quotes: "\"'`", words: "any as async await boolean break case catch class const continue default delete do else enum export extends false finally for from function if implements import in instanceof interface let new null number of private public readonly return static string super switch this throw true try type typeof undefined var void while yield", ..C_LIKE },
        "c" | "h" | "cpp" | "c++" | "cc" | "hpp" | "arduino" => Rules { words: "auto bool break case catch char class const constexpr continue default delete do double else enum explicit extern false float for friend goto if include define inline int long namespace new nullptr operator private protected public return short signed sizeof static struct switch template this throw true try typedef typename union unsigned using virtual void volatile while", ..C_LIKE },
        "java" | "kotlin" | "kt" | "scala" => Rules { words: "abstract boolean break byte case catch char class const continue data default do double else enum extends false final finally float for fun if implements import in instanceof int interface is long native new null object override package private protected public return short static super switch synchronized this throw throws true try val var void volatile when while", ..C_LIKE },
        "cs" | "csharp" | "c#" => Rules { words: "abstract as async await base bool break case catch char class const continue decimal default do double else enum event false finally float for foreach get if in int interface internal is long namespace new null object operator out override private protected public readonly ref return sealed set static string struct switch this throw true try typeof uint using var virtual void while", ..C_LIKE },
        "go" | "golang" => Rules { quotes: "\"'`", words: "break case chan const continue default defer else fallthrough false for func go goto if import interface map nil package range return select struct switch true type var", ..C_LIKE },
        "swift" => Rules { quotes: "\"", words: "as break case catch class continue default defer do else enum extension false fileprivate for func guard if import in init inout is let nil private protocol public return self static struct super switch throw throws true try var where while", ..C_LIKE },
        "php" => Rules { line: &["//", "#"], words: "array as break case catch class const continue default do echo else elseif extends false final for foreach function global if implements include interface namespace new null private protected public require return static switch this throw true try use var while", ..C_LIKE },
        "css" | "scss" | "less" => Rules { line: if l == "css" { &[] } else { &["//"] }, words: "important media import supports font-face keyframes", ..C_LIKE },
        "python" | "py" | "python3" => Rules { words: "and as assert async await break class continue def del elif else except False finally for from global if import in is lambda None nonlocal not or pass raise return self True try while with yield", ..HASH },
        "ruby" | "rb" => Rules { words: "alias and begin break case class def do else elsif end ensure false for if in module next nil not or redo rescue retry return self super then true undef unless until when while yield require", ..HASH },
        "sh" | "bash" | "shell" | "zsh" | "console" => Rules { words: "case cd do done echo elif else esac exit export fi for function if in local return set then unset until while", ..HASH },
        "powershell" | "ps1" => Rules { block: Some(("<#", "#>")), words: "begin break catch continue do else elseif end exit filter finally for foreach function if in param process return switch throw try until while", any_case: true, ..HASH },
        "yaml" | "yml" => Rules { words: "true false null yes no on off", ..HASH },
        "toml" | "ini" | "conf" | "properties" => Rules { line: &["#", ";"], words: "true false", ..HASH },
        "r" => Rules { words: "break else FALSE for function if in Inf NA NaN next NULL repeat return TRUE while library", ..HASH },
        "dockerfile" | "docker" | "make" | "makefile" => Rules { words: "FROM RUN CMD COPY ADD ENV EXPOSE ENTRYPOINT WORKDIR ARG LABEL USER VOLUME ifeq ifdef else endif include define endef", ..HASH },
        "json" | "json5" | "jsonc" => Rules { quotes: "\"", words: "true false null", ..C_LIKE },
        "sql" | "sqlite" | "postgres" | "mysql" => Rules { line: &["--"], block: Some(("/*", "*/")), quotes: "'", any_case: true, words: "add all alter and as asc begin between by case check column commit constraint count create default delete desc distinct drop else end exists false foreign from full group having in index inner insert into is join key left like limit not null on or order outer primary references right rollback select set sum table then true union unique update values view when where with" },
        "lua" => Rules { line: &["--"], block: Some(("--[[", "]]")), quotes: "\"'", any_case: false, words: "and break do else elseif end false for function goto if in local nil not or repeat return then true until while" },
        "haskell" | "hs" => Rules { line: &["--"], block: Some(("{-", "-}")), quotes: "\"", any_case: false, words: "case class data deriving do else if import in infix infixl infixr instance let module newtype of then type where" },
        "html" | "xml" | "svg" | "vue" => Rules { line: &[], block: Some(("<!--", "-->")), quotes: "\"", any_case: false, words: "" },
        _ => return None,
    })
}
/// Each line of the code as stretches of one colour. Joined, they are the code.
pub fn paint(language: &str, lines: &[String]) -> Vec<Vec<(Hue, String)>> {
    let Some(r) = rules(language) else {
        return lines.iter().map(|l| vec![(Hue::Plain, l.clone())]).collect();
    };
    let words: std::collections::HashSet<&str> = r.words.split(' ').collect();
    let mut open = false;
    let mut out = vec![];
    for l in lines {
        let mut line: Vec<(Hue, String)> = vec![];
        let mut put = |h: Hue, s: &str| match line.last_mut() {
            Some(p) if p.0 == h => p.1 += s,
            _ if s.is_empty() => {}
            _ => line.push((h, s.to_owned())),
        };
        let mut i = 0;
        let mut before = ' ';
        while i < l.len() {
            let rest = &l[i..];
            let c = rest.chars().next().unwrap_or(' ');
            let (h, n) = if let (true, Some((_, z))) = (open, r.block) {
                let e = rest.find(z).map(|e| e + z.len());
                open = e.is_none();
                (Hue::Comment, e.unwrap_or(rest.len()))
            } else if let Some((a, _)) = r.block.filter(|b| rest.starts_with(b.0)) {
                open = true;
                (Hue::Comment, a.len())
            } else if r.line.iter().any(|s| rest.starts_with(s)) && (r.line[0] != "#" || before.is_whitespace()) {
                (Hue::Comment, rest.len())
            } else if r.quotes.contains(c) {
                let mut skip = false;
                let e = rest.char_indices().skip(1).find(|(_, x)| {
                    let end = !skip && *x == c;
                    skip = !skip && *x == '\\';
                    end
                });
                // An apostrophe without a partner is one.
                match e {
                    Some((e, _)) => (Hue::Text, e + 1),
                    None => (Hue::Plain, 1),
                }
            } else if c.is_alphabetic() || c == '_' {
                let n = rest
                    .find(|x: char| !(x.is_alphanumeric() || x == '_'))
                    .unwrap_or(rest.len());
                let w = &rest[..n];
                let own = if r.any_case {
                    words.contains(w.to_lowercase().as_str())
                } else {
                    words.contains(w)
                };
                (if own { Hue::Word } else { Hue::Plain }, n)
            } else if c.is_ascii_digit() && !before.is_alphanumeric() {
                let n = rest
                    .find(|x: char| !(x.is_ascii_alphanumeric() || matches!(x, '.' | '_')))
                    .unwrap_or(rest.len());
                (Hue::Number, n)
            } else {
                (Hue::Plain, c.len_utf8())
            };
            put(h, &rest[..n]);
            before = rest[..n].chars().next_back().unwrap_or(' ');
            i += n;
        }
        out.push(line);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_keeps_every_letter_and_gets_its_colours() {
        let code = "fn a() { // why\n  let x = \"s\\\"t\"; /* long\n  still */ 0x1F + it's é漢\n}";
        let lines: Vec<String> = code.split('\n').map(str::to_owned).collect();
        for l in ["rust", "python", "sql", "html", "lua", "json", "nothing", "sh", "css"] {
            let p = paint(l, &lines);
            let back: Vec<String> = p.iter().map(|l| l.iter().map(|s| s.1.as_str()).collect()).collect();
            assert_eq!(back, lines, "{l}");
        }
        let p = paint("rust", &lines);
        let has = |h: Hue, t: &str| p.iter().flatten().any(|s| s.0 == h && s.1.contains(t));
        assert!(has(Hue::Word, "fn") && has(Hue::Comment, "// why") && has(Hue::Text, "\"s\\\"t\""));
        assert!(has(Hue::Comment, "still") && has(Hue::Number, "0x1F") && has(Hue::Plain, "漢"));
    }
}
