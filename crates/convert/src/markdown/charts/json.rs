//! JSON with places: which line a value stands in is only looked up when something is wrong with it.
use crate::markdown::board::{trouble, Made};
use serde_json::Value;

pub fn read(source: &str) -> Made<Value> {
    serde_json::from_str(source).map_err(|e| {
        let line = e.line().saturating_sub(1);
        // The reader counts bytes.
        let text = source.lines().nth(line).unwrap_or("");
        let end = e.column().saturating_sub(1);
        let col = text.char_indices().take_while(|c| c.0 < end).count();
        let said = e.to_string();
        let said = said.split(" at line ").next().unwrap_or("").to_owned();
        trouble(line, col, format!("this is no valid JSON: {said}"))
    })
}
/// Line and column of a value, by the names and numbers that lead to it. A value that is not there gives
/// the place of the one it would belong to.
pub fn place(source: &str, path: &[&str]) -> (usize, usize) {
    let b = source.as_bytes();
    let mut i = blank(b, 0);
    'path: for step in path {
        let open = b.get(i).copied();
        if !matches!(open, Some(b'{' | b'[')) {
            break;
        }
        let mut at = blank(b, i + 1);
        let mut n = 0usize;
        while at < b.len() && !matches!(b[at], b'}' | b']') {
            let own = at;
            let mine = if open == Some(b'{') {
                let end = skip(b, at);
                let key = source.get(at..end).unwrap_or("").trim_matches('"');
                at = blank(b, end);
                if b.get(at) == Some(&b':') {
                    at = blank(b, at + 1);
                }
                key == *step
            } else {
                n += 1;
                step.parse() == Ok(n - 1)
            };
            if mine {
                // The name itself is what a person looks for.
                i = if path.last() == Some(step) && open == Some(b'{') {
                    own
                } else {
                    at
                };
                if i == own && open == Some(b'{') {
                    break 'path;
                }
                continue 'path;
            }
            let next = skip(b, at);
            at = blank(b, next.max(at + 1));
            if b.get(at) == Some(&b',') {
                at = blank(b, at + 1);
            }
        }
        break;
    }
    let before = source.get(..i).unwrap_or("");
    let line = before.matches('\n').count();
    let col = before.rsplit('\n').next().unwrap_or("").chars().count();
    (line, col)
}
fn blank(b: &[u8], mut i: usize) -> usize {
    while b.get(i).is_some_and(u8::is_ascii_whitespace) {
        i += 1;
    }
    i
}
/// The end of the value that begins here.
fn skip(b: &[u8], mut i: usize) -> usize {
    let mut depth = 0usize;
    while i < b.len() {
        match b[i] {
            b'"' => {
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
            }
            b'{' | b'[' => depth += 1,
            b'}' | b']' if depth == 0 => return i,
            b'}' | b']' => depth -= 1,
            b',' | b':' if depth == 0 => return i,
            c if c.is_ascii_whitespace() && depth == 0 => return i,
            _ => {}
        }
        i += 1;
        if depth == 0 && matches!(b.get(i - 1), Some(b'"' | b'}' | b']')) {
            return i.min(b.len());
        }
    }
    b.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn values_are_found_again_in_their_source() {
        let s = "{\n  \"a\": [1, {\"b\": \"x,}\"},\n    {\"c\": null}],\n \"d\": {}\n}";
        assert_eq!(place(s, &["a", "2", "c"]), (2, 5));
        assert_eq!(place(s, &["a", "1"]), (1, 11));
        assert_eq!(place(s, &["d"]), (3, 1));
        assert_eq!(place(s, &["d", "none"]), (3, 6));
        assert_eq!(read("{\n \"a\": ,}").unwrap_err().line, 1);
        for i in 0..s.len() {
            place(&s[..i], &["a", "2", "c"]);
        }
    }
}
