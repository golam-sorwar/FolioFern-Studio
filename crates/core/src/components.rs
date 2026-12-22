//! The one list of optional local models other than recognition languages: translation and pictures.
//! Being listed says nothing about being installed. Files are known by their digest, whatever they are called.
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ComponentKind {
    /// One direction between two languages. Its identifier is both codes, such as `en-de`.
    Translate,
    Restore,
    Background,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ComponentFile {
    pub name: String,
    #[ts(type = "number")]
    pub bytes: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Component {
    pub id: String,
    pub kind: ComponentKind,
    pub name: String,
    pub licence: String,
    /// Who published it, and which variant this is.
    pub source: String,
    /// Memory it needs beside the document, in MiB.
    pub memory: u32,
    /// The first file is the model; the others are of use only beside it.
    pub files: Vec<ComponentFile>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct InstalledComponent {
    pub id: String,
    /// Added here, so it can be removed here. Others came with the application.
    pub ours: bool,
    /// Why it cannot be used: `incomplete`, `changed` or `unusable`; empty when it can.
    pub problem: String,
}

/// Everything the page needs to show and manage components.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(default)]
#[ts(export)]
pub struct Components {
    pub known: Vec<Component>,
    pub installed: Vec<InstalledComponent>,
}

const LIST: &str = include_str!("../assets/components.tsv");
/// Terms of the listed models, which go with them wherever they are copied.
pub const LICENCES: &str = include_str!("../assets/component-licences.txt");

fn row(line: &str) -> Option<Component> {
    let mut c = line.split('\t');
    let mut next = || c.next().map(str::to_owned);
    let (id, kind, name, licence, source, memory) = (next()?, next()?, next()?, next()?, next()?, next()?);
    let files = c
        .map(|f| {
            let mut p = f.split(':');
            Some(ComponentFile {
                name: p.next()?.into(),
                bytes: p.next()?.parse().ok()?,
                sha256: p.next()?.into(),
            })
        })
        .collect::<Option<Vec<_>>>()?;
    Some(Component {
        id,
        kind: match kind.as_str() {
            "translate" => ComponentKind::Translate,
            "restore" => ComponentKind::Restore,
            "background" => ComponentKind::Background,
            _ => return None,
        },
        name,
        licence,
        source,
        memory: memory.parse().ok()?,
        files,
    })
}
pub fn catalogue() -> &'static [Component] {
    static ALL: LazyLock<Vec<Component>> =
        LazyLock::new(|| LIST.lines().filter(|l| !l.starts_with('#')).filter_map(row).collect());
    &ALL
}
pub fn find(id: &str) -> Option<&'static Component> {
    catalogue().iter().find(|c| c.id == id)
}
/// Language codes of a direction.
pub fn direction(id: &str) -> Option<(&str, &str)> {
    find(id).filter(|c| c.kind == ComponentKind::Translate)?;
    id.split_once('-')
}
/// The models that lead from one language to another: one, or two by way of English.
pub fn route(from: &str, to: &str) -> Option<Vec<&'static Component>> {
    let one = |a: &str, b: &str| find(&format!("{a}-{b}")).filter(|c| c.kind == ComponentKind::Translate);
    one(from, to)
        .map(|c| vec![c])
        .or_else(|| Some(vec![one(from, "en")?, one("en", to)?]))
        .filter(|_| from != to)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn the_list_is_complete_and_every_entry_is_labelled() {
        let all = catalogue();
        assert_eq!(all.len(), LIST.lines().count() - 1, "every line is readable");
        assert_eq!(all.iter().map(|c| &c.id).collect::<HashSet<_>>().len(), all.len());
        for c in all {
            assert!(!c.name.is_empty() && !c.source.is_empty() && c.memory > 0, "{}", c.id);
            assert!(LICENCES.contains(&c.licence), "the terms of {} are included", c.licence);
            assert!(!c.files.is_empty());
            for f in &c.files {
                assert!(f.bytes > 100_000 && f.sha256.len() == 64, "{}", c.id);
                assert!(f.name.bytes().all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b)));
            }
        }
        // The model decides which component a file belongs to; vocabularies are often shared.
        let models: HashSet<_> = all.iter().map(|c| &c.files[0].sha256).collect();
        assert_eq!(models.len(), all.len());
    }
    #[test]
    fn languages_without_a_model_of_their_own_go_through_english() {
        let ids = |a, b| route(a, b).map(|r| r.iter().map(|c| c.id.as_str()).collect::<Vec<_>>());
        assert_eq!(ids("en", "de"), Some(vec!["en-de"]));
        assert_eq!(ids("de", "bn"), Some(vec!["de-en", "en-bn"]));
        assert_eq!(ids("en", "zh_hant"), Some(vec!["en-zh_hant"]));
        for (a, b) in [("en", "en"), ("xx", "de"), ("../en", "de"), ("restore", "gentle")] {
            assert_eq!(ids(a, b), None);
        }
    }
}
