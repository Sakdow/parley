//! The grammars that wait for a text. The queries of one grammar take up to 100 ms to compile, so the app compiles them
//! on the background pool and gives the same grammar to one text after the other.

use super::folds;
use gpui_kit::{
    App, HighlightStyle, Priority, SharedString,
    component::{
        highlighter::{GrammarConfig, LanguageRegistry, SyntaxHighlighter},
        input::{FoldRange, HighlightStyleResolver, InputEdit, Rope},
    },
};
use std::{
    ops::Range,
    sync::{Mutex, MutexGuard, PoisonError},
};

/// The grammars of one language that stay ready without a text. One more costs memory and the second text in a row
/// rarely comes.
const READY: usize = 2;

static IDLE: Mutex<Vec<Grammar>> = Mutex::new(Vec::new());

fn idle() -> MutexGuard<'static, Vec<Grammar>> {
    IDLE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A change with the text after it. `None` is a text that has nothing of the one before.
#[derive(Clone)]
pub struct Change {
    pub edit: Option<InputEdit>,
    pub text: Rope,
}

/// One language with the text that it reads now.
pub struct Grammar {
    language: SharedString,
    parser: SyntaxHighlighter,
}

impl Grammar {
    /// Takes one that is ready or compiles it. Only the background pool calls this.
    pub fn take(language: &str) -> Self {
        Self::take_ready(language).unwrap_or_else(|| Self::compile(language))
    }

    pub fn take_ready(language: &str) -> Option<Self> {
        let mut idle = idle();
        let index = idle.iter().position(|grammar| grammar.language == language)?;
        Some(idle.swap_remove(index))
    }

    #[tracing::instrument(name = "grammar")]
    fn compile(language: &str) -> Self {
        Self { language: language.to_string().into(), parser: SyntaxHighlighter::new(language) }
    }

    /// Ends the work on a text. The tree of a long text takes some milliseconds to free.
    pub fn give_back(mut self) {
        self.parser.update(None, &Rope::new(), None);
        let mut idle = idle();
        if idle.iter().filter(|grammar| grammar.language == self.language).count() < READY {
            idle.push(self);
        }
    }

    /// The name of a language that has a grammar. `ts` and `typescript` are the same one.
    pub fn name(language: &str) -> Option<SharedString> {
        LanguageRegistry::singleton().language(language).filter(GrammarConfig::has_grammar).map(|config| config.name)
    }

    fn is_ready(language: &str) -> bool {
        idle().iter().any(|grammar| grammar.language == language)
    }

    /// Reads a whole text, whatever the last one was.
    pub fn read(&mut self, text: &Rope) {
        self.parser.update(None, text, None);
    }

    /// Follows the changes in their order, and parses one time.
    pub fn follow(&mut self, changes: &[Change]) {
        let Some((last, before)) = changes.split_last() else { return };
        for Change { edit, text } in before {
            match edit {
                Some(edit) => self.parser.edit_tree(Some(folds::edit(edit)), text),
                None => self.read(text),
            }
        }
        self.parser.update(last.edit.as_ref().map(folds::edit), &last.text, None);
    }

    pub fn styles(
        &self,
        range: &Range<usize>,
        theme: &dyn HighlightStyleResolver,
    ) -> Vec<(Range<usize>, HighlightStyle)> {
        self.parser.styles(range, theme)
    }

    pub fn folds(&self) -> Vec<FoldRange> {
        self.parser.tree().map(|tree| folds::folds(tree, self.parser.text())).unwrap_or_default()
    }
}

/// Compiles the grammars that the user will need soon. It does nothing for the ones that are ready.
pub fn warm(languages: impl IntoIterator<Item = impl AsRef<str>>, cx: &App) {
    let names = languages.into_iter().filter_map(|language| Grammar::name(language.as_ref()));
    let missing: Vec<SharedString> = names.filter(|name| !Grammar::is_ready(name)).collect();
    if missing.is_empty() {
        return;
    }
    let work = async move {
        for name in missing {
            // Another part of the app can finish the same one before this task starts.
            if !Grammar::is_ready(&name) {
                Grammar::compile(&name).give_back();
            }
        }
    };
    cx.background_executor().spawn_with_priority(Priority::Low, work).detach();
}
