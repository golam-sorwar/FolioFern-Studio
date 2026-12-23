//! Versioned declarative recipes.
use crate::{
    ready::{Needs, NeedsPlan, Source},
    FfError, Kind, MdFormat, OcrFormat, Operation, Result, TranslationFormat,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum Conflict {
    #[default]
    Number,
    Skip,
    Ask,
    Replace,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct RecipeOutput {
    pub name: String,
    #[serde(default)]
    pub conflict: Conflict,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct Recipe {
    pub version: u32,
    pub input: Kind,
    pub steps: Vec<Operation>,
    pub output: RecipeOutput,
    /// Requirements the steps were made from. They are checked on every result.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub needs: Option<Needs>,
    /// Versioned non-sensitive parameters for repeatable desktop and CLI runs.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[ts(optional, type = "Record<string, unknown>")]
    pub params: BTreeMap<String, serde_json::Value>,
}

const TOKENS: [&str; 9] = ["stem", "ext", "n", "page", "width", "height", "part", "date", "time"];

/// Checks a `{stem}-{width}.{ext}` pattern without expanding it.
pub fn validate_pattern(p: &str) -> Result<()> {
    if p.trim().is_empty() || p.contains(['/', '\\', '\0']) || p.contains("..") {
        return Err(FfError::invalid("the name pattern must be a plain file name"));
    }
    let mut rest = p;
    while let Some(i) = rest.find(['{', '}']) {
        let tail = &rest[i..];
        let end = tail
            .find('}')
            .filter(|_| tail.starts_with('{'))
            .ok_or_else(|| FfError::invalid("the name pattern has an unmatched brace"))?;
        if !TOKENS.contains(&&tail[1..end]) {
            return Err(FfError::invalid(format!("unknown name token {}", &tail[..=end])));
        }
        rest = &tail[end + 1..];
    }
    Ok(())
}

/// Ordering and type rules shared by recipes and direct jobs.
pub fn validate_steps(input: Kind, steps: &[Operation]) -> Result<Kind> {
    if steps.is_empty() {
        return Err(FfError::invalid("there is nothing to do"));
    }
    let mut kind = input;
    for (i, s) in steps.iter().enumerate() {
        let (want, out) = s.kinds();
        // Assembly accepts images and PDFs alike.
        let ok = want == kind || matches!(s, Operation::Assemble { .. }) && kind == Kind::Image;
        if !ok {
            return Err(FfError::invalid(format!(
                "step {} ({}) cannot follow the previous step",
                i + 1,
                s.name()
            )));
        }
        if matches!(s, Operation::PickPage { .. }) && i > 0 {
            return Err(FfError::invalid("choosing a page must be the first step"));
        }
        if s.is_terminal() && i + 1 != steps.len() {
            return Err(FfError::invalid(format!("{} must be the last step", s.name())));
        }
        if matches!(s, Operation::Redact { .. })
            && steps[i + 1..]
                .iter()
                .any(|n| matches!(n, Operation::InsertFrom { .. } | Operation::AddImage { .. }))
        {
            return Err(FfError::invalid("content cannot be added after redaction"));
        }
        kind = out;
    }
    Ok(kind)
}

/// Ending of the results and whether there may be several from one file.
pub fn result_ending(name: &str, steps: &[Operation]) -> (String, bool) {
    use Operation::*;
    let own = name.rsplit_once('.').map_or("", |n| n.1).to_lowercase();
    let mut end = match own.as_str() {
        "jpeg" | "jfif" => "jpg".to_owned(),
        // These are read but not written.
        "heic" | "heif" | "svg" => "png".into(),
        _ => own,
    };
    let mut many = false;
    for s in steps {
        end = match s {
            Encode { format, .. } => format.ext().into(),
            RenderPages { format, pages, .. } => {
                many |= pages.trim().parse::<usize>().is_err();
                format.ext().into()
            }
            ExtractImages {} => {
                many = true;
                "…".into()
            }
            PdfToText {} => "txt".into(),
            PdfToMarkdown { .. } | KeySentences { .. } | FindPassages { .. } => "md".into(),
            Translate { format, .. } => match format {
                TranslationFormat::Text => "txt".into(),
                TranslationFormat::Markdown => "md".into(),
                TranslationFormat::Bilingual => "html".into(),
                TranslationFormat::BilingualDocx => "docx".into(),
            },
            PdfToHtml { .. } => "html".into(),
            PdfToDocx { .. } => "docx".into(),
            PdfToXlsx { .. } => "xlsx".into(),
            PdfToPptx { .. } => "pptx".into(),
            PdfToCsv { .. } => {
                many = true;
                "csv".into()
            }
            OcrData { format, .. } => match format {
                OcrFormat::Text => "txt".into(),
                OcrFormat::Hocr => "hocr".into(),
                OcrFormat::Tsv => "tsv".into(),
                OcrFormat::Json => "json".into(),
                OcrFormat::Markdown => "md".into(),
                OcrFormat::Html => "html".into(),
                OcrFormat::Docx => "docx".into(),
            },
            PublishMarkdown { format, .. } => match format {
                MdFormat::Docx => "docx".into(),
                MdFormat::Html => "html".into(),
                MdFormat::HtmlFiles => "zip".into(),
                // An archive when the document uses files, which is known only after it was read.
                MdFormat::Markdown => {
                    many = true;
                    "md".into()
                }
                MdFormat::Svg => {
                    many = true;
                    "svg".into()
                }
            },
            FormData { format } => format!("{format:?}").to_lowercase(),
            s => {
                many |= matches!(s, Split { .. } | FillFromData { .. });
                if s.kinds().1 == Kind::Pdf {
                    "pdf".into()
                } else {
                    end
                }
            }
        };
    }
    (end, many)
}

impl Recipe {
    pub fn parse(json: &str) -> Result<Self> {
        if json.len() > 1 << 20 {
            return Err(FfError::invalid("the recipe is too large"));
        }
        let r: Self = serde_json::from_str(json).map_err(|e| FfError::invalid(format!("recipe: {e}")))?;
        r.validate()?;
        Ok(r)
    }
    /// What to do with these files. Requirements lead to steps that suit the number and shape of the files.
    pub fn plan(&self, sources: &[Source]) -> Result<NeedsPlan> {
        match &self.needs {
            Some(n) => n.agreed(sources),
            None => Ok(NeedsPlan {
                clashes: vec![],
                steps: self.steps.clone(),
                exceptions: vec![],
                combine: false,
            }),
        }
    }
    pub fn validate(&self) -> Result<()> {
        if self.version != 1 {
            return Err(FfError::invalid(format!(
                "recipe version {} is not supported",
                self.version
            )));
        }
        if self.steps.iter().any(Operation::holds_secret) {
            return Err(FfError::invalid("recipes cannot store passwords"));
        }
        // Corrected words are the text of one document, so they never go into a file made to be shared.
        if self
            .steps
            .iter()
            .any(|o| matches!(o, Operation::Ocr { reviewed, .. } if !reviewed.is_empty()))
        {
            return Err(FfError::invalid("recipes cannot store the text of a document"));
        }
        validate_pattern(&self.output.name)?;
        if self.params.len() > 64 {
            return Err(FfError::invalid("the recipe has too many parameters"));
        }
        for (k, v) in &self.params {
            let low = k.to_ascii_lowercase();
            if [
                "password",
                "secret",
                "token",
                "passphrase",
                "credential",
                "apikey",
                "api_key",
            ]
            .iter()
            .any(|s| low.contains(s))
            {
                return Err(FfError::invalid("recipes cannot store credentials or secrets"));
            }
            if serde_json::to_string(v).is_ok_and(|s| s.len() > 4096) {
                return Err(FfError::invalid("a recipe parameter is too large"));
            }
        }
        if let Some(n) = &self.needs {
            n.agreed(&[])?;
        }
        validate_steps(self.input, &self.steps).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    pub const SPEC: &str = r##"{"version":1,"input":"image","steps":[
        {"op":"orient","mode":"auto"},
        {"op":"resize","width":600,"height":600,"mode":"cover","anchor":"centre"},
        {"op":"metadata","policy":"remove-personal","colour":"srgb"},
        {"op":"encode","format":"jpeg","maxBytes":199999,"minQuality":75,"allowResize":false,"background":"#ffffff"}],
        "output":{"name":"{stem}-600x600.{ext}","conflict":"number"}}"##;
    #[test]
    fn specification_example() {
        let r = Recipe::parse(SPEC).unwrap();
        assert_eq!(r.steps.len(), 4);
        assert_eq!(Recipe::parse(&serde_json::to_string(&r).unwrap()).unwrap(), r);
    }
    #[test]
    fn a_recipe_never_holds_the_words_of_a_document() {
        let with = |extra: &str| {
            Recipe::parse(&format!(
                r#"{{"version":1,"input":"pdf","steps":[{{"op":"ocr","languages":["eng"],"mode":"missing"{extra}}}],
                "output":{{"name":"{{stem}}.pdf","conflict":"number"}}}}"#
            ))
        };
        // As written before profiles, directions and page lists existed.
        assert!(with("").is_ok());
        assert!(with(r#","profile":"fast","detect":true,"pages":[{"pages":"2","languages":["ben"]}]"#).is_ok());
        assert!(with(r#","reviewed":[{"page":0,"words":[]}]"#).is_err());
    }
    #[test]
    fn rejects_unsafe() {
        let cases = [
            SPEC.replace("\"version\":1", "\"version\":9"),
            SPEC.replace("\"orient\"", "\"shell\""),
            SPEC.replace("{stem}-600", "../{stem}"),
            SPEC.replace("{stem}-600", "/etc/{stem}"),
            SPEC.replace("{stem}", "{user}"),
            SPEC.replace("\"allowResize\"", "\"url\""),
            SPEC.replace("\"image\"", "\"pdf\""),
            r#"{"version":1,"input":"pdf","steps":[{"op":"protect","user":"a","owner":"b"}],"output":{"name":"{stem}.pdf"}}"#.into(),
            r#"{"version":1,"input":"pdf","steps":[{"op":"pdf-to-text"},{"op":"unlock"}],"output":{"name":"{stem}.pdf"}}"#.into(),
        ];
        for c in cases {
            assert!(Recipe::parse(&c).is_err(), "{c}");
        }
    }
    #[test]
    fn secrets_are_masked() {
        let op = Operation::Protect {
            user: crate::Secret("hunter2".into()),
            owner: Default::default(),
            allow: Default::default(),
        };
        assert!(!format!("{op:?}").contains("hunter2"));
    }
}
