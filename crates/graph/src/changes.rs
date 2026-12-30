use crate::cache::Cache;
use crate::code::{self, Code};
use crate::import::{self, Imports};
use crate::outline::{self, Outline};
use crate::part::{Lang, Part, by_name, part};
use crate::resolver::unit;
use crate::source::Source;
use crate::syntax;
use protocol::{Anchor, DiffSide, FileDiff, FileStatus};
use rayon::prelude::*;
use std::sync::Arc;

/// A file of the pull request with its content before and after.
pub struct Change<'a> {
    pub diff: &'a FileDiff,
    pub part: Part,
    pub before: Option<Read>,
    pub after: Option<Read>,
}

/// One version of a changed file.
pub struct Read {
    pub path: String,
    pub lang: Option<Lang>,
    pub text: Arc<str>,
    pub imports: Imports,
    pub outline: Outline,
    /// The functions and the calls. A test has them too.
    pub code: Code,
}

#[tracing::instrument(skip_all, fields(files = diffs.len()))]
pub fn read<'a>(before: &dyn Source, after: &dyn Source, diffs: &'a [FileDiff], cache: &Cache) -> Vec<Change<'a>> {
    diffs
        .par_iter()
        .filter(|diff| !diff.binary && part(&diff.path) != Part::Skipped)
        .map(|diff| {
            let old_path = diff.old_path.as_deref().unwrap_or(&diff.path);
            Change {
                diff,
                part: part(&diff.path),
                before: (diff.status != FileStatus::Added).then(|| Read::new(before, old_path, cache)).flatten(),
                after: (diff.status != FileStatus::Deleted).then(|| Read::new(after, &diff.path, cache)).flatten(),
            }
        })
        .collect()
}

impl Change<'_> {
    pub fn side(&self, side: DiffSide) -> Option<&Read> {
        if side == DiffSide::Old { self.before.as_ref() } else { self.after.as_ref() }
    }

    /// The line of a version of the file. The path is the one that the diff shows.
    pub fn anchor(&self, side: DiffSide, line: u32) -> Anchor {
        let text = self.side(side).map_or("", |read| line_of(&read.text, line));
        Anchor { path: self.diff.path.clone(), side, line, text: text.into() }
    }
}

impl Read {
    fn new(source: &dyn Source, path: &str, cache: &Cache) -> Option<Self> {
        let text = source.read(path)?;
        let mut read = Self {
            path: path.into(),
            lang: None,
            imports: Arc::default(),
            outline: Outline::default(),
            code: Code::default(),
            text: text.clone(),
        };
        match part(path) {
            Part::Source(lang) => {
                read.lang = Some(lang);
                if let Some(tree) = syntax::parse(lang, &text) {
                    let mut imports = import::read_tree(lang, tree.root_node(), &text);
                    if lang == Lang::Vue {
                        crate::node::external_scripts(&text, &mut imports);
                    }
                    read.imports = cache.store(lang, &text, imports);
                    read.outline = outline::read_tree(lang, tree.root_node(), &text);
                    read.code = code::read_tree(lang, tree.root_node(), &text);
                }
            }
            Part::Test => {
                if let Some(tree) = by_name(path).and_then(|lang| Some((lang, syntax::parse(lang, &text)?))) {
                    read.code = code::read_tree(tree.0, tree.1.root_node(), &text);
                    read.imports = Arc::new(import::read_tree(tree.0, tree.1.root_node(), &text));
                }
            }
            Part::Sql => read.outline = outline::read_sql(&text),
            _ => {}
        }
        Some(read)
    }

    /// The module of the file, in its own version.
    pub fn module(&self) -> Option<&str> {
        self.lang.map(|lang| unit(&self.path, lang))
    }

    pub fn lines(&self) -> u32 {
        count_lines(&self.text)
    }
}

pub fn count_lines(text: &str) -> u32 {
    text.lines().count() as u32
}

/// A line without its end, from 1.
pub fn line_of(text: &str, line: u32) -> &str {
    text.lines().nth((line as usize).saturating_sub(1)).unwrap_or_default()
}
