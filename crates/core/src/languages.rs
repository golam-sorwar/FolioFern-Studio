//! The one list of recognition models, used by the page, the command line, recipes and batches.
//! A model covers a language, a writing system or a special task. Being listed says nothing about
//! being installed, and a model of a writing system does not say which language a page is in.
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;
use ts_rs::TS;

/// Where the listed files come from: project, revision and speed.
pub const SOURCES: [(Tier, &str, &str); 3] = [
    (Tier::Fast, "tessdata_fast", "87416418657359cb625c412a48b6e1d6d41c29bd"),
    (
        Tier::Accurate,
        "tessdata_best",
        "e12c65a915945e4c28e237a9b52bc4a8f39a0cec",
    ),
    (Tier::Standard, "tessdata", "ced78752cc61322fb554c280d13360b35b8684e4"),
];
pub const LICENCE: &str = "Apache-2.0";

/// Files of different kinds share their names, so each kind lives in a folder of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Tier {
    Fast,
    Accurate,
    /// Also holds what the older engine needs.
    Standard,
    /// Not one of the listed files.
    Own,
}
impl Tier {
    pub const ALL: [Tier; 4] = [Tier::Fast, Tier::Accurate, Tier::Standard, Tier::Own];
    pub fn folder(self) -> &'static str {
        match self {
            Self::Fast => "fast",
            Self::Accurate => "accurate",
            Self::Standard => "standard",
            Self::Own => "own",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ModelKind {
    Language,
    Script,
    /// Detects direction or layout. Never offered as a language.
    Helper,
}

/// One published file of a model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ModelFile {
    pub tier: Tier,
    #[ts(type = "number")]
    pub bytes: u64,
    pub sha256: String,
    /// The engines that can use it.
    pub neural: bool,
    pub older: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LanguageModel {
    pub id: String,
    pub kind: ModelKind,
    pub name: String,
    pub native: String,
    pub script: String,
    /// Language tags and other names people search for.
    pub tags: Vec<String>,
    pub rtl: bool,
    pub vertical: bool,
    pub files: Vec<ModelFile>,
}

/// A model found on this computer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct InstalledModel {
    pub id: String,
    pub tier: Tier,
    /// Added here, so it can be removed here. Others belong to the system.
    pub ours: bool,
    #[ts(type = "number")]
    pub bytes: u64,
    pub version: String,
    pub neural: bool,
    pub older: bool,
    /// Why it cannot be used; empty when it can.
    pub problem: String,
}

/// What became of one file somebody wanted to add.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AddedModel {
    /// The file's own name.
    pub file: String,
    pub id: Option<String>,
    pub tier: Option<Tier>,
    /// It is byte for byte the published file.
    pub published: bool,
    pub replaced: bool,
    pub error: Option<crate::FfError>,
}

/// Everything the page needs to choose and manage languages.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(default)]
#[ts(export)]
pub struct Languages {
    /// Version of the recognition engine; empty when there is none.
    pub engine: String,
    pub licence: String,
    pub models: Vec<LanguageModel>,
    pub installed: Vec<InstalledModel>,
}

/// Which files recognition may use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum OcrProfile {
    /// Whatever is installed, the quicker file first.
    #[default]
    Any,
    Fast,
    Accurate,
    Own,
}
impl OcrProfile {
    /// The kinds of file to look for, in order.
    pub fn tiers(self) -> &'static [Tier] {
        match self {
            Self::Any => &Tier::ALL,
            Self::Fast => &[Tier::Fast],
            Self::Accurate => &[Tier::Accurate],
            Self::Own => &[Tier::Own],
        }
    }
}

const LIST: &str = include_str!("../assets/languages.tsv");

fn row(line: &str) -> Option<LanguageModel> {
    let c: Vec<&str> = line.split('\t').collect();
    let [id, kind, name, native, script, tags, fast, best, standard] = c[..] else {
        return None;
    };
    let file = |tier, f: &str| {
        let mut p = f.split(':');
        let (bytes, engines, sha256) = (p.next()?.parse().ok()?, p.next()?, p.next()?.to_owned());
        Some(ModelFile {
            tier,
            bytes,
            sha256,
            neural: engines.contains('n'),
            older: engines.contains('l'),
        })
    };
    Some(LanguageModel {
        id: id.into(),
        kind: match kind {
            "language" => ModelKind::Language,
            "script" => ModelKind::Script,
            "helper" => ModelKind::Helper,
            _ => return None,
        },
        name: name.into(),
        native: native.into(),
        script: script.replace('_', " "),
        tags: tags.split(';').map(str::to_owned).collect(),
        rtl: matches!(script, "Arabic" | "Hebrew" | "Syriac" | "Thaana"),
        vertical: id.ends_with("_vert"),
        files: [(Tier::Fast, fast), (Tier::Accurate, best), (Tier::Standard, standard)]
            .into_iter()
            .filter_map(|(t, f)| file(t, f))
            .collect(),
    })
}

pub fn catalogue() -> &'static [LanguageModel] {
    static ALL: LazyLock<Vec<LanguageModel>> =
        LazyLock::new(|| LIST.lines().filter(|l| !l.starts_with('#')).filter_map(row).collect());
    &ALL
}
pub fn find(id: &str) -> Option<&'static LanguageModel> {
    catalogue().iter().find(|m| m.id == id)
}
/// The English name, or the identifier of a model that is not listed.
pub fn name(id: &str) -> String {
    find(id).map_or_else(|| id.to_owned(), |m| m.name.clone())
}
/// An entry for a model somebody added that is not in the list.
pub fn unlisted(id: &str) -> LanguageModel {
    LanguageModel {
        id: id.into(),
        kind: if id.starts_with("script/") {
            ModelKind::Script
        } else {
            ModelKind::Language
        },
        name: id.into(),
        native: String::new(),
        script: String::new(),
        tags: vec![],
        rtl: false,
        vertical: id.ends_with("_vert"),
        files: vec![],
    }
}

/// Identifiers become file names and an argument of the engine, so only plain ones are accepted.
pub fn valid_id(id: &str) -> bool {
    let n = id.strip_prefix("script/").unwrap_or(id);
    (2..=40).contains(&n.len())
        && n.starts_with(|c: char| c.is_ascii_alphanumeric())
        && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Whether every word of a search is part of a name, a tag or the identifier.
pub fn matches(m: &LanguageModel, search: &str) -> bool {
    let all = format!(
        "{}\n{}\n{}\n{}\n{}",
        m.id,
        m.name,
        m.native,
        m.script,
        m.tags.join("\n")
    )
    .to_lowercase();
    search.to_lowercase().split_whitespace().all(|w| all.contains(w))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn the_list_is_complete_and_every_entry_is_labelled() {
        let all = catalogue();
        assert_eq!(all.len(), LIST.lines().count() - 1, "every line is readable");
        let count = |k| all.iter().filter(|m| m.kind == k).count();
        assert_eq!(
            (
                count(ModelKind::Language),
                count(ModelKind::Script),
                count(ModelKind::Helper)
            ),
            (128, 37, 2)
        );
        assert_eq!(all.iter().map(|m| &m.id).collect::<HashSet<_>>().len(), all.len());
        assert_eq!(all.iter().map(|m| &m.name).collect::<HashSet<_>>().len(), all.len());
        for m in all {
            assert!(valid_id(&m.id), "{}", m.id);
            assert!(
                !m.name.is_empty() && !m.native.is_empty() && !m.script.is_empty() && !m.tags.is_empty(),
                "{}",
                m.id
            );
            assert!(!m.files.is_empty(), "{} has no published file", m.id);
            for f in &m.files {
                assert!(
                    f.bytes > 1000 && f.sha256.len() == 64 && (f.neural || f.older),
                    "{}",
                    m.id
                );
            }
        }
        let tier = |t| all.iter().filter(|m| m.files.iter().any(|f| f.tier == t)).count();
        assert_eq!(
            (tier(Tier::Fast), tier(Tier::Accurate), tier(Tier::Standard)),
            (163, 162, 166)
        );
    }

    #[test]
    fn languages_are_found_by_any_of_their_names() {
        let first = |q: &str| {
            catalogue()
                .iter()
                .filter(|m| matches(m, q))
                .map(|m| m.id.as_str())
                .collect::<Vec<_>>()
        };
        for (q, id) in [
            ("বাংলা", "ben"),
            ("bangla", "ben"),
            ("pt-BR", "por"),
            ("farsi", "fas"),
            ("deutsch", "deu"),
            ("urd", "urd"),
            ("chinese vertical", "chi_sim_vert"),
        ] {
            assert!(first(q).contains(&id), "{q}: {:?}", first(q));
        }
        assert!(first("no such language").is_empty());
    }

    #[test]
    fn identifiers_cannot_leave_their_folder() {
        for bad in [
            "",
            "../eng",
            "script/../eng",
            "/etc",
            "a b",
            "eng+ben",
            "-l",
            "script/",
            "eng.x",
        ] {
            assert!(!valid_id(bad), "{bad}");
        }
        assert!(valid_id("script/HanS_vert") && valid_id("my-model"));
    }
}
