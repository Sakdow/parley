//! What Claude reads in a folder: the rules in their order, the one that it proposes, the line that is wrong.

mod draft;
mod draw;

use super::{Scope, Wish, tree::Key};
use crate::client::{Ask as _, Client, News};
use draft::Draft;
use protocol::{
    Answer, Command, Decision, DecisionId, FolderContext, LayerKind, Live, Outgoing, Query, Refusal, RefusalCode,
    Reply, SendWhen, TurnId,
};
use std::rc::Rc;
use ui::prelude::*;

pub struct FolderView {
    scope: Rc<Scope>,
    key: Key,
    context: Option<FolderContext>,
    refusal: Option<Refusal>,
    /// The texts that wait for an answer, in the order of the rules.
    drafts: Vec<Draft>,
    /// The decisions of the last answer.
    known: Vec<DecisionId>,
    /// The user asked Claude for a rule.
    asked: bool,
    asking: Task<()>,
    writing: Task<()>,
    focus: FocusHandle,
    _news: Subscription,
}

impl EventEmitter<Wish> for FolderView {}

impl FolderView {
    pub fn new(scope: Rc<Scope>, key: Key, window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let client = cx.client();
            let mut this = Self {
                scope,
                key,
                context: None,
                refusal: None,
                drafts: Vec::new(),
                known: Vec::new(),
                asked: false,
                asking: Task::ready(()),
                writing: Task::ready(()),
                focus: cx.focus_handle(),
                _news: cx.subscribe_in(&client, window, Self::hear),
            };
            this.load(window, cx);
            this
        })
    }

    fn hear(&mut self, _: &Entity<Client>, news: &News, window: &mut Window, cx: &mut Context<Self>) {
        let changed = match news {
            News::Loaded => true,
            News::Live(live) => matches!(&**live, Live::FilesChanged { repo, paths }
                if *repo == self.key.0 && paths.iter().any(|path| is_rule(path))),
            News::Touch(_) => self.waiting(cx) != self.known,
            _ => false,
        };
        if changed {
            self.load(window, cx);
        }
    }

    /// The proposals and the wrong lines of this repository that have no answer.
    fn waiting(&self, cx: &App) -> Vec<DecisionId> {
        let base = self.key.0.base();
        let here = |decision: &&Decision| {
            decision.is_open() && draft::repo_of(&decision.kind).is_some_and(|repo| repo.base() == base)
        };
        cx.replica().decisions.values().filter(here).map(|decision| decision.id.clone()).collect()
    }

    fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (repo, folder) = self.key.clone();
        self.known = self.waiting(cx);
        let answer = cx.ask(Query::FolderContext { repo, folder });
        self.asking = cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await;
            let _ = this.update_in(cx, |this, window, cx| {
                match answer {
                    Ok(Reply::FolderContext(context)) => this.take(context, window, cx),
                    Ok(_) => {}
                    Err(refusal) => this.refusal = Some(refusal),
                }
                cx.notify();
            });
        });
    }

    /// A text that the user already changed stays.
    fn take(&mut self, context: FolderContext, window: &mut Window, cx: &mut Context<Self>) {
        self.refusal = None;
        let open = |id: &&DecisionId| cx.replica().decisions.get(*id).is_some_and(|decision| decision.is_open());
        let ids: Vec<DecisionId> =
            context.layers.iter().filter_map(|layer| layer.decision.as_ref()).filter(open).cloned().collect();
        let mut old = std::mem::take(&mut self.drafts);
        for id in ids {
            let kept = old.iter().position(|draft| draft.decision == id).map(|index| old.remove(index));
            self.drafts.extend(kept.or_else(|| Draft::new(id, window, cx)));
        }
        self.asked &= self.drafts.is_empty();
        self.context = Some(context);
    }

    fn answer(&mut self, decision: DecisionId, answer: Answer, cx: &mut Context<Self>) {
        self.mark_sent(&decision, true);
        let done = cx.command_result(Command::Decide { decision: decision.clone(), answer });
        self.writing = cx.spawn(async move |this, cx| {
            if done.await.is_err() {
                let _ = this.update(cx, |this, cx| {
                    this.mark_sent(&decision, false);
                    cx.notify();
                });
            }
        });
        cx.notify();
    }

    fn mark_sent(&mut self, decision: &DecisionId, sent: bool) {
        if let Some(draft) = self.drafts.iter_mut().find(|draft| draft.decision == *decision) {
            draft.sent = sent;
        }
    }

    /// The folder as people name it. The root has the name of its repository.
    fn name(&self, cx: &App) -> String {
        if self.key.1.is_empty() { self.repo_name(cx) } else { self.key.1.clone() }
    }

    fn repo_name(&self, cx: &App) -> String {
        cx.replica().repos.get(&self.key.0.base()).map(|repo| repo.name.clone()).unwrap_or_default()
    }

    /// True if a rule is for this folder and not for the whole repository.
    fn has_own_rule(&self) -> bool {
        let own = |kind: &LayerKind| match kind {
            LayerKind::Personal => false,
            LayerKind::Repo => self.key.1.is_empty(),
            LayerKind::Folder | LayerKind::Pattern { .. } | LayerKind::Proposed => true,
        };
        self.context.iter().flat_map(|context| &context.layers).any(|layer| own(&layer.kind))
    }

    fn ask_claude(&mut self, cx: &mut Context<Self>) {
        let Some(thread) = self.scope.thread.clone() else { return };
        let text = format!("Read the code of `{}`, then propose a rule for this folder.", self.name(cx));
        let when = SendWhen::AfterTurn;
        cx.command(Command::Send(Outgoing { thread, turn: TurnId::new(), text, attachments: Vec::new(), when }));
        self.asked = true;
        cx.notify();
    }

    /// Makes the file of the rule, then opens it. If the file exists, the engine refuses and the file opens.
    fn write_rule(&mut self, cx: &mut Context<Self>) {
        let repo = self.key.0.clone();
        let (path, text) = new_rule(&self.key.1);
        let lines = text.lines().count() as u32;
        let write = Command::WriteFile { repo: repo.clone(), path: path.clone(), text, base: String::new() };
        let done = cx.command_result(write);
        self.writing = cx.spawn(async move |this, cx| {
            let at = match done.await {
                Ok(()) => Some((lines, 3)),
                Err(refusal) if refusal.code == RefusalCode::Changed => None,
                Err(_) => return,
            };
            let _ = this.update(cx, |_, cx| cx.emit(Wish::File { repo, path, at }));
        });
    }
}

fn is_rule(path: &str) -> bool {
    path.starts_with(".claude/") || path.ends_with("CLAUDE.md") || path.ends_with("CLAUDE.local.md")
}

/// The path and the first text of a rule that the user writes himself.
fn new_rule(folder: &str) -> (String, String) {
    if folder.is_empty() {
        return ("CLAUDE.md".into(), "- \n".into());
    }
    let name = folder.trim_start_matches('.').replace(['/', ' '], "-").to_lowercase();
    (format!(".claude/rules/{name}.md"), format!("---\npaths:\n  - \"{folder}/**\"\n---\n\n- \n"))
}

impl Focusable for FolderView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_rule_is_only_for_its_folder() {
        let (path, text) = new_rule("src/Search");
        assert_eq!(path, ".claude/rules/src-search.md");
        assert_eq!(text.lines().nth(2), Some("  - \"src/Search/**\""));
        assert_eq!(new_rule("").0, "CLAUDE.md");
    }

    #[test]
    fn the_files_of_the_rules_are_known() {
        assert!(is_rule("CLAUDE.md") && is_rule("a/CLAUDE.md") && is_rule(".claude/rules/a.md"));
        assert!(!is_rule("src/claude.ts"));
    }
}
