//! How a Markdown document is published: the design of its pages and the formats it can leave in.
//!
//! One set of options serves the window, saved settings, batches and the command line. The size of the paper and
//! its margin stand in the operation itself.
use crate::{FfError, MarkdownOptions, Result};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// The look of headings, tables and code. `MarkdownOptions::template` gives the other settings that suit it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum MdTemplate {
    #[default]
    Readme,
    Report,
    Technical,
    Academic,
    Minimal,
}
impl MdTemplate {
    pub const ALL: [Self; 5] = [
        Self::Readme,
        Self::Report,
        Self::Technical,
        Self::Academic,
        Self::Minimal,
    ];
}

/// Colours of code. None of them changes a letter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum MdCodeTheme {
    #[default]
    Colour,
    /// Darker colours that stand out more.
    Contrast,
    /// Shades of grey for black and white printers.
    Grey,
    Plain,
}

/// What happens to a table whose words don't fit beside each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum MdWide {
    /// Slightly smaller letters, then a page on its side, then groups of columns.
    #[default]
    Auto,
    /// Smaller letters down to the smallest allowed, then groups of columns.
    Shrink,
    /// A page on its side, then smaller letters, then groups of columns.
    Turn,
    /// Groups of columns, each with the first column again.
    Divide,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
#[ts(export, optional_fields)]
pub struct MdDesign {
    #[ts(as = "Option<_>")]
    pub template: MdTemplate,
    /// Name of a font on this computer. Empty for the one of the template.
    #[ts(as = "Option<_>")]
    pub font: String,
    /// Distance between lines as a multiple of the size. 0 for that of the template.
    #[ts(as = "Option<_>")]
    pub leading: f32,
    /// Lines end at the same place on the right.
    #[ts(as = "Option<_>")]
    pub justify: bool,
    /// Top, right, bottom and left in points, when they differ from the one margin.
    pub margins: Option<[f32; 4]>,
    /// A first page with title, author and date from the front matter.
    #[ts(as = "Option<_>")]
    pub cover: bool,
    /// How many levels of headings the contents list.
    #[ts(as = "Option<_>")]
    pub depth: u8,
    /// Left, middle and right part divided by `|`. `{page}`, `{pages}`, `{title}`, `{author}`, `{date}` and
    /// `{section}` are replaced. The date is that of the front matter.
    #[ts(as = "Option<_>")]
    pub header: String,
    #[ts(as = "Option<_>")]
    pub footer: String,
    /// No header and footer on the first page.
    #[ts(as = "Option<_>")]
    pub plain_first: bool,
    /// Headings down to this level start a page. 0 for none.
    #[ts(as = "Option<_>")]
    pub new_page: u8,
    /// Colours behind code, headings of tables and marked words.
    #[ts(as = "Option<_>")]
    pub backgrounds: bool,
    #[ts(as = "Option<_>")]
    pub code: MdCodeTheme,
    #[ts(as = "Option<_>")]
    pub wide: MdWide,
    /// Letters of a table are never made smaller than this, in points.
    #[ts(as = "Option<_>")]
    pub smallest: f32,
    /// Notes follow the text. Otherwise each stands at the foot of the page that mentions it.
    #[ts(as = "Option<_>")]
    pub notes_last: bool,
}
impl Default for MdDesign {
    fn default() -> Self {
        Self {
            template: MdTemplate::Readme,
            font: String::new(),
            leading: 0.0,
            justify: false,
            margins: None,
            cover: false,
            depth: 3,
            header: String::new(),
            footer: String::new(),
            plain_first: false,
            new_page: 0,
            backgrounds: true,
            code: MdCodeTheme::Colour,
            wide: MdWide::Auto,
            smallest: 7.0,
            notes_last: false,
        }
    }
}
impl MdDesign {
    pub fn check(&self) -> Result<()> {
        let bad = |what: &str| Err(FfError::invalid(what));
        let fits = |v: f32, a: f32, z: f32| (a..=z).contains(&v);
        if self.leading != 0.0 && !fits(self.leading, 0.9, 4.0) {
            return bad("choose a distance between lines from 0.9 to 4");
        }
        if self.margins.is_some_and(|m| m.iter().any(|m| !fits(*m, 0.0, 2000.0))) {
            return bad("the margins leave no room for text");
        }
        if !fits(self.smallest, 4.0, 32.0) {
            return bad("the smallest letters of tables can have 4 to 32 points");
        }
        if !(1..=6).contains(&self.depth) || self.new_page > 6 {
            return bad("headings have the levels 1 to 6");
        }
        let long = |t: &str| t.chars().count() > 300 || t.chars().any(char::is_control);
        if long(&self.header) || long(&self.footer) || long(&self.font) {
            return bad("use a shorter header or footer");
        }
        Ok(())
    }
}

impl MarkdownOptions {
    /// The settings a template starts with. Every one of them can be changed afterwards.
    pub fn template(t: MdTemplate) -> Self {
        let plain = Self::default();
        let numbered = MdDesign {
            template: t,
            footer: "||{page} / {pages}".into(),
            ..Default::default()
        };
        match t {
            MdTemplate::Readme => plain,
            MdTemplate::Report => Self {
                contents: true,
                design: MdDesign {
                    cover: true,
                    header: "{title}||{section}".into(),
                    plain_first: true,
                    ..numbered
                },
                ..plain
            },
            MdTemplate::Technical => Self {
                contents: true,
                line_numbers: true,
                size: 10.0,
                design: MdDesign {
                    header: "{title}||{section}".into(),
                    new_page: 1,
                    ..numbered
                },
                ..plain
            },
            MdTemplate::Academic => Self {
                design: MdDesign {
                    justify: true,
                    footer: "|{page}|".into(),
                    code: MdCodeTheme::Grey,
                    backgrounds: false,
                    ..numbered
                },
                ..plain
            },
            MdTemplate::Minimal => Self {
                design: MdDesign {
                    footer: String::new(),
                    code: MdCodeTheme::Plain,
                    backgrounds: false,
                    ..numbered
                },
                ..plain
            },
        }
    }
}

/// What a Markdown document can become besides a PDF.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum MdFormat {
    Docx,
    /// One web page with everything inside.
    Html,
    /// The web page beside a folder of its pictures, in an archive.
    HtmlFiles,
    /// The document with the files it uses, in an archive when there are any.
    Markdown,
    /// Every drawing as a file of its own.
    Svg,
}
impl MdFormat {
    pub const ALL: [Self; 5] = [Self::Docx, Self::Html, Self::HtmlFiles, Self::Markdown, Self::Svg];

    /// What is lost in this format whatever the document holds, as codes the page has words for. They are known
    /// before anything is made; what a document adds to them is told with its result, before it is saved.
    pub fn losses(self) -> &'static [&'static str] {
        match self {
            Self::Docx => &["docx-pages-differ", "docx-look-simple"],
            Self::Html | Self::HtmlFiles => &["html-no-pages"],
            Self::Markdown => &["markdown-no-look"],
            Self::Svg => &["svg-drawings-only"],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Operation;
    #[test]
    fn old_settings_are_read_and_unknown_ones_refused() {
        let old = r#"{"op":"markup-to-pdf","width":595,"height":842,"margin":56,"markdown":{"contents":true}}"#;
        let Ok(Operation::MarkupToPdf { markdown, .. }) = serde_json::from_str(old) else {
            panic!("old settings are not read");
        };
        assert!(markdown.contents && markdown.design == MdDesign::default());
        assert!(serde_json::from_str::<MdDesign>(r#"{"script":"x"}"#).is_err());
    }
    #[test]
    fn every_template_is_within_its_own_limits() {
        for t in MdTemplate::ALL {
            let o = MarkdownOptions::template(t);
            o.design.check().unwrap();
            assert_eq!(o.design.template, t);
            let there = serde_json::to_string(&o).unwrap();
            assert_eq!(serde_json::from_str::<MarkdownOptions>(&there).unwrap(), o);
        }
        for d in [
            MdDesign {
                depth: 0,
                ..Default::default()
            },
            MdDesign {
                leading: f32::NAN,
                ..Default::default()
            },
            MdDesign {
                margins: Some([-1.0, 0.0, 0.0, 0.0]),
                ..Default::default()
            },
            MdDesign {
                header: "x".repeat(301),
                ..Default::default()
            },
        ] {
            assert!(d.check().is_err());
        }
    }
}
