//! A message that did not leave because the folder of its repository is gone. The card proposes the new folder.

use super::ThreadView;
use crate::{client::Ask as _, words};
use protocol::*;
use std::path::PathBuf;
use ui::prelude::*;

impl ThreadView {
    /// `None` while the engine has not said that the folder is gone: the card of the failure then shows alone.
    pub(super) fn moved_card(&mut self, at: u32, refusal: &Refusal, cx: &mut Context<Self>) -> Option<AnyElement> {
        if refusal.code != RefusalCode::NotFound {
            return None;
        }
        let repo = self.thread(cx)?.repos().next().and_then(|id| cx.replica().repos.get(id)).cloned()?;
        let Some(known) = self.moved.get(&repo.id) else {
            self.look_for(repo.id.clone(), cx);
            return None;
        };
        let moved = known.as_ref().filter(|moved| moved.missing)?.clone();
        let threads = cx
            .replica()
            .threads
            .values()
            .filter(|thread| !thread.archived && thread.cwd.as_ref().is_some_and(|cwd| cwd.starts_with(&repo.path)))
            .count();
        let candidates = moved.candidates.iter().enumerate().map(|(index, found)| {
            let path = found.path.clone();
            let use_it =
                Button::new(("moved-use", index), "Utiliser ce dossier").primary().small().on_click(cx.listener({
                    let repo = repo.id.clone();
                    move |this, _, _, cx| this.move_repo(repo.clone(), path.clone(), cx)
                }));
            div()
                .row()
                .gap(px(10.))
                .p(px(8.))
                .rounded(px(size::RADIUS))
                .bg(cx.colors().hover)
                .child(icon(Icon::Folder).text_color(cx.colors().text_soft))
                .child(two_lines(words::path(&found.path), "Même historique Git", cx))
                .child(use_it)
        });
        let candidates: Vec<_> = candidates.collect();
        let choose = Button::new(("moved-choose", at as usize), "Choisir le dossier").on_click(cx.listener({
            let repo = repo.id.clone();
            move |this, _, _, cx| this.choose_folder(repo.clone(), cx)
        }));
        let choose = if candidates.is_empty() { choose.primary() } else { choose };
        let remove = Button::new(("moved-remove", at as usize), "Retirer de l’espace").quiet().on_click(cx.listener({
            let repo = repo.id.clone();
            move |this, _, _, cx| {
                let Some(thread) = this.thread(cx) else { return };
                let workspace = thread.workspace.clone();
                cx.command(Command::RemoveRepo { workspace, repo: repo.clone() });
            }
        }));
        let detail = format!("Le dossier du dépôt « {} » n’existe plus : {}", repo.name, words::path(&repo.path));
        let note = format!(
            "Le message repart dès que le dépôt a son dossier. {} et le maintainer suivent.",
            if threads > 1 { format!("Ses {threads} fils") } else { "Son fil".into() }
        );
        let mut card = StepCard::new(("moved", at as usize), Icon::Warning, Tone::Bad, "Le message n’est pas parti")
            .detail(detail)
            .actions([choose, remove])
            .note(note);
        if !candidates.is_empty() {
            card = card.body(div().col().gap(px(6.)).children(candidates));
        }
        Some(card.into_any_element())
    }

    fn look_for(&mut self, repo: RepoId, cx: &mut Context<Self>) {
        self.moved.insert(repo.clone(), None);
        let answer = cx.ask(Query::MovedRepo { repo: repo.clone() });
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            let _ = this.update(cx, |this, cx| {
                match answer {
                    Ok(Reply::Moved(moved)) => drop(this.moved.insert(repo, Some(moved))),
                    // The engine is away. The card asks again at its next draw.
                    _ => drop(this.moved.remove(&repo)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn choose_folder(&mut self, repo: RepoId, cx: &mut Context<Self>) {
        let options = PathPromptOptions { files: false, directories: true, multiple: false, prompt: None };
        let paths = cx.prompt_for_paths(options);
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let _ = this.update(cx, |this, cx| this.move_repo(repo, path, cx));
        })
        .detach();
    }

    fn move_repo(&mut self, repo: RepoId, path: PathBuf, cx: &mut Context<Self>) {
        self.moved.remove(&repo);
        cx.command(Command::MoveRepo { repo, path });
        cx.notify();
    }
}
