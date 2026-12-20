//! The card of the last turn that changed files: its files, its blocks, the blocks that the user took out, and the
//! remarks of the user on lines. The remarks leave together, in one message.

use super::{ThreadView, pieces::Piece};
use crate::{
    client::Ask as _,
    go::{self, Target},
    keys, words,
};
use gpui_kit::component::input::TextareaState;
use protocol::{replica::OpenThread, *};
use std::{collections::HashSet, time::Duration};
use ui::{
    code::{Line, LineKind},
    prelude::*,
};

/// Claude writes many files in a turn. One question is enough for all of them.
const PAUSE: Duration = Duration::from_millis(120);

/// A line of a block: its file, the first line of the block on the disk, and its place in the block.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct Spot {
    repo: RepoId,
    path: String,
    block: u32,
    line: usize,
}

struct Remark {
    spot: Spot,
    /// The number of the line, in the file before the change when `before`.
    number: u32,
    before: bool,
    text: String,
}

#[derive(Default)]
pub(super) struct Card {
    checkpoint: Option<CheckpointId>,
    repos: Vec<RepoChanges>,
    asking: Option<Task<()>>,
    /// The files that are not as they start: the first file opens, the others stay closed.
    toggled: HashSet<(RepoId, String)>,
    /// The long blocks that the user opened.
    unfolded: HashSet<(RepoId, String, u32)>,
    remarks: Vec<Remark>,
    writing: Option<(Spot, Entity<TextareaState>)>,
    restore: bool,
    /// The notes on the blocks of the turn. A new note means that a block left its file or came back.
    notes: usize,
}

fn notes_of(open: &OpenThread, checkpoint: &CheckpointId) -> usize {
    let note = |turn: &&Turn| matches!(&turn.origin, Origin::Restored { checkpoint: of, block: Some(_), .. } if of == checkpoint);
    open.turns.values().filter(note).count()
}

/// The blocks out of their files now, from the notes of the thread. The last note on a block wins.
fn taken_blocks(open: &OpenThread, checkpoint: &CheckpointId) -> Vec<RevertedBlock> {
    let mut seen = HashSet::new();
    let mut taken = Vec::new();
    for turn in open.turns.values().rev() {
        let Origin::Restored { checkpoint: of, block: Some(block), .. } = &turn.origin else { continue };
        if of == checkpoint && seen.insert((block.repo.clone(), block.path.clone(), block.line)) && !block.back {
            taken.push(block.clone());
        }
    }
    taken.reverse();
    taken
}

fn line_of(line: &DiffLine) -> Line {
    let kind = match (line.old, line.new) {
        (Some(_), None) => LineKind::Removed,
        (None, Some(_)) => LineKind::Added,
        _ => LineKind::Same,
    };
    Line {
        old: line.old,
        new: line.new.or(line.old),
        kind,
        text: line.text.clone().into(),
        runs: None,
        both: false,
        lit: false,
    }
}

/// The size of a block that stays closed.
fn block_size(hunk: &Hunk) -> String {
    let added = hunk.lines.iter().filter(|line| line.old.is_none()).count();
    let removed = hunk.lines.iter().filter(|line| line.new.is_none()).count();
    let done = |count: usize, word: &str| format!("{word}{}", if count > 1 { "s" } else { "" });
    match (added, removed) {
        (added, 0) => format!("{} {}", words::count(added, "ligne"), done(added, "ajoutée")),
        (0, removed) => format!("{} {}", words::count(removed, "ligne"), done(removed, "enlevée")),
        _ => format!(
            "{} {}, {removed} {}",
            words::count(added, "ligne"),
            done(added, "ajoutée"),
            done(removed, "enlevée")
        ),
    }
}

/// The message that carries the remarks, in the words of the user.
fn remarks_message(remarks: &[Remark]) -> String {
    let mut text = String::from("Mes remarques sur tes changements :\n");
    for remark in remarks {
        let place = if remark.before { " avant le changement" } else { "" };
        text.push_str(&format!("\n- `{}`, ligne {}{place} : {}", remark.spot.path, remark.number, remark.text));
    }
    text
}

impl ThreadView {
    /// The card moves to the last turn that changed files. Its remarks stay with their turn.
    pub(super) fn follow_changes(&mut self, cx: &mut Context<Self>) {
        let open = cx.replica().open.get(&self.id);
        let turn = open.and_then(|open| open.turns.get(&super::pieces::changes_turn(open)?));
        let wanted = turn.and_then(|turn| turn.checkpoint.clone());
        let notes = open.zip(wanted.as_ref()).map_or(0, |(open, checkpoint)| notes_of(open, checkpoint));
        if wanted != self.card.checkpoint {
            self.card = Card { checkpoint: wanted, notes, ..Card::default() };
            self.load_changes(Duration::ZERO, cx);
        } else if notes != self.card.notes {
            self.card.notes = notes;
            self.load_changes(Duration::ZERO, cx);
        }
    }

    /// Files of the thread changed on the disk.
    pub(super) fn files_changed(&mut self, repo: &RepoId, cx: &mut Context<Self>) {
        let ours = self.card.repos.iter().any(|changes| changes.repo.base() == repo.base());
        let threads = cx.replica().threads.get(&self.id).is_some_and(|thread| thread.repos().any(|r| r == repo));
        if self.card.checkpoint.is_some() && (ours || threads) {
            self.load_changes(PAUSE, cx);
        }
    }

    fn load_changes(&mut self, wait: Duration, cx: &mut Context<Self>) {
        let Some(checkpoint) = self.card.checkpoint.clone() else { return };
        self.card.asking = Some(cx.spawn(async move |this, cx| {
            if !wait.is_zero() {
                cx.background_executor().timer(wait).await;
            }
            let Ok(answer) = this.update(cx, |_, cx| cx.ask(Query::ChangesSince { checkpoint })) else { return };
            let Ok(Reply::Changes(repos)) = answer.await else { return };
            let _ = this.update(cx, |this, cx| {
                if this.card.repos != repos {
                    this.card.repos = repos;
                    this.measure_card(cx);
                }
            });
        }));
    }

    fn measure_card(&mut self, cx: &mut Context<Self>) {
        if let Some(index) = self.pieces.iter().position(|piece| matches!(piece, Piece::Changes { .. })) {
            self.list.remeasure_items(index..index + 1);
        }
        cx.notify();
    }

    /// A click changed the height of the card. The list stops to follow its end, so the click does not move.
    fn grow_card(&mut self, cx: &mut Context<Self>) {
        self.list.pause_following_tail();
        self.measure_card(cx);
    }

    fn write_remark(&mut self, spot: Spot, window: &mut Window, cx: &mut Context<Self>) {
        if self.card.writing.as_ref().is_some_and(|(writing, _)| *writing == spot) {
            return;
        }
        let input =
            cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 8).placeholder("Ta remarque sur cette ligne"));
        cx.observe(&input, |_, _, cx| cx.notify()).detach();
        input.focus_handle(cx).focus(window, cx);
        self.card.writing = Some((spot, input));
        self.grow_card(cx);
    }

    fn add_remark(&mut self, cx: &mut Context<Self>) {
        let Some((spot, input)) = self.card.writing.take() else { return };
        let text = input.read(cx).value().trim().to_string();
        if !text.is_empty() {
            let line = self.card.repos.iter().filter(|changes| changes.repo == spot.repo).find_map(|changes| {
                let file = changes.files.iter().find(|file| file.path == spot.path)?;
                file.hunks.iter().find(|hunk| hunk.new_start == spot.block)?.lines.get(spot.line).cloned()
            });
            let (number, before) = match line.as_ref().map(|line| (line.new, line.old)) {
                Some((Some(new), _)) => (new, false),
                Some((None, Some(old))) => (old, true),
                _ => (spot.block, false),
            };
            self.card.remarks.retain(|remark| remark.spot != spot);
            self.card.remarks.push(Remark { spot, number, before, text });
        }
        self.grow_card(cx);
    }

    fn send_remarks(&mut self, cx: &mut Context<Self>) {
        if self.card.remarks.is_empty() {
            return;
        }
        let text = remarks_message(&self.card.remarks);
        self.card.remarks.clear();
        self.card.writing = None;
        self.say(text, Vec::new(), SendWhen::Now, cx);
        self.measure_card(cx);
    }

    fn remark_keys(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let empty = self.card.writing.as_ref().is_none_or(|(_, input)| input.read(cx).value().trim().is_empty());
        match event.keystroke.key.as_str() {
            "enter" if event.keystroke.modifiers.secondary(cx) => self.add_remark(cx),
            "escape" if empty => {
                self.card.writing = None;
                self.grow_card(cx);
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    pub(super) fn changes(&mut self, at: u32, cx: &mut Context<Self>) -> AnyElement {
        let Some(turn) = self.turn(at, cx).cloned() else { return div().into_any_element() };
        let Some(checkpoint) = turn.checkpoint.clone() else { return div().into_any_element() };
        let replica = cx.replica();
        let Some(open) = replica.open.get(&self.id) else { return div().into_any_element() };
        let running = open.turns.values().any(|turn| turn.state.is_open() && turn.state != TurnState::Queued);
        let taken = taken_blocks(open, &checkpoint);
        let limit = replica.settings.block_lines as usize;
        let loaded = self.card.checkpoint.as_ref() == Some(&checkpoint) && !self.card.repos.is_empty();
        let (files, added, removed) = if loaded {
            let files = self.card.repos.iter().flat_map(|changes| &changes.files);
            files.fold((0, 0, 0), |(n, a, r), file| (n + 1, a + file.added, r + file.removed))
        } else {
            turn.changed.iter().fold((0, 0, 0), |(n, a, r), file| (n + 1, a + file.added, r + file.removed))
        };
        let mut rows = Vec::new();
        let repos: Vec<RepoChanges> = if loaded { self.card.repos.clone() } else { Vec::new() };
        let mut first = true;
        for changes in &repos {
            for file in &changes.files {
                let key = (changes.repo.clone(), file.path.clone());
                let opened = first != self.card.toggled.contains(&key);
                first = false;
                let detail = match (file.binary, file.cut) {
                    (true, _) => "fichier binaire".to_string(),
                    (_, true) => "trop long pour le fil".to_string(),
                    _ => words::count(file.hunks.len(), "bloc"),
                };
                let toggle = cx.listener(move |this, _: &ClickEvent, _, cx| {
                    if !this.card.toggled.remove(&key) {
                        this.card.toggled.insert(key.clone());
                    }
                    this.grow_card(cx);
                });
                let row = ChangedFile::new(("changed", rows.len()), &file.path, file.added, file.removed);
                rows.push(row.detail(detail).open(opened).on_click(toggle).into_any_element());
                if !opened {
                    continue;
                }
                for hunk in &file.hunks {
                    let block = self.block(rows.len(), &checkpoint, &changes.repo, file, hunk, (limit, running), cx);
                    rows.push(block.into_any_element());
                }
                for block in taken.iter().filter(|block| block.repo == changes.repo && block.path == file.path) {
                    let row = self.taken_block(rows.len(), &checkpoint, block, running, cx);
                    rows.push(row);
                }
            }
        }
        // A file that lost all its blocks is not in the diff any more.
        let gone = taken.iter().filter(|block| {
            !repos
                .iter()
                .any(|changes| changes.repo == block.repo && changes.files.iter().any(|f| f.path == block.path))
        });
        for block in gone {
            rows.push(ChangedFile::new(("changed", rows.len()), &block.path, 0, 0).open(true).into_any_element());
            rows.push(self.taken_block(rows.len(), &checkpoint, block, running, cx));
        }
        self.card_frame(at, checkpoint, (files, added, removed), rows, !taken.is_empty(), cx)
    }

    #[expect(clippy::too_many_arguments, reason = "the place of a block in its card")]
    fn block(
        &self,
        id: usize,
        checkpoint: &CheckpointId,
        repo: &RepoId,
        file: &FileDiff,
        hunk: &Hunk,
        (limit, running): (usize, bool),
        cx: &mut Context<Self>,
    ) -> ChangeBlock {
        let c = *cx.colors();
        let block = RevertedBlock {
            repo: repo.clone(),
            path: file.path.clone(),
            line: hunk.new_start,
            context: hunk.context.clone(),
            back: false,
        };
        let revert = Command::RevertBlock {
            checkpoint: checkpoint.clone(),
            block: block.clone(),
            old_path: file.old_path.clone(),
        };
        let action = Button::new(("revert", id), "Annuler ce bloc")
            .small()
            .quiet()
            .disabled(running)
            .when(running, |button| button.tip("Claude travaille encore sur les fichiers"))
            .on_click(move |_, _, cx| cx.command(revert.clone()));
        let key = (repo.clone(), file.path.clone(), hunk.new_start);
        let around = hunk.context.trim().to_string();
        let mut view = ChangeBlock::new(("block", id), around, format!("ligne {}", hunk.new_start)).action(action);
        if hunk.lines.len() > limit && !self.card.unfolded.contains(&key) {
            return view.folded(
                block_size(hunk),
                cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.card.unfolded.insert(key.clone());
                    this.grow_card(cx);
                }),
            );
        }
        let spot = |line: usize| Spot { repo: repo.clone(), path: file.path.clone(), block: hunk.new_start, line };
        view = view.lines(hunk.lines.iter().map(line_of));
        let this = cx.weak_entity();
        let at = spot(0);
        view = view.on_line(move |line, window, cx| {
            let spot = Spot { line, ..at.clone() };
            let _ = this.update(cx, |this, cx| this.write_remark(spot, window, cx));
        });
        for (number, remark) in self.card.remarks.iter().enumerate() {
            if remark.spot.repo == block.repo && remark.spot.path == block.path && remark.spot.block == block.line {
                view = view.under(remark.spot.line, self.remark(number, remark, c, cx));
            }
        }
        if let Some((writing, input)) = &self.card.writing
            && writing.repo == block.repo
            && writing.path == block.path
            && writing.block == block.line
        {
            let line = writing.line;
            view = view.under(line, self.remark_writer(input, cx));
        }
        view
    }

    fn taken_block(
        &self,
        id: usize,
        checkpoint: &CheckpointId,
        block: &RevertedBlock,
        running: bool,
        _: &mut Context<Self>,
    ) -> AnyElement {
        let around = block.context.trim();
        let back = Command::RevertBlock {
            checkpoint: checkpoint.clone(),
            block: RevertedBlock { back: true, ..block.clone() },
            old_path: None,
        };
        let action = Button::new(("back", id), "Rétablir")
            .small()
            .quiet()
            .disabled(running)
            .on_click(move |_, _, cx| cx.command(back.clone()));
        ChangeBlock::new(("taken", id), around.to_string(), format!("ligne {}", block.line))
            .taken("Bloc annulé")
            .action(action)
            .into_any_element()
    }

    fn remark(&self, number: usize, remark: &Remark, c: ui::Palette, cx: &mut Context<Self>) -> AnyElement {
        let spot = remark.spot.clone();
        let drop = cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.card.remarks.retain(|remark| remark.spot != spot);
            this.grow_card(cx);
        });
        div()
            .id(("remark", number))
            .test_support()
            .row()
            .items_start()
            .gap(px(8.))
            .p(px(8.))
            .rounded(px(size::RADIUS))
            .bg(c.raised)
            .child(icon(Icon::Message).mt(px(2.)).size(px(size::ICON_SMALL)).text_color(c.text_faint))
            .child(div().fill().type_small().text_color(c.text).child(remark.text.clone()))
            .child(Button::icon(("drop-remark", number), Icon::Close, "Retirer la remarque").small().on_click(drop))
            .into_any_element()
    }

    fn remark_writer(&self, input: &Entity<TextareaState>, cx: &mut Context<Self>) -> AnyElement {
        let c = *cx.colors();
        let empty = input.read(cx).value().trim().is_empty();
        let cancel = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.card.writing = None;
            this.grow_card(cx);
        });
        let add = cx.listener(|this, _: &ClickEvent, _, cx| this.add_remark(cx));
        div()
            .id("remark-writer")
            .test_support()
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| this.remark_keys(event, cx)))
            .col()
            .border_1()
            .border_color(c.line_strong)
            .rounded(px(size::RADIUS_CARD))
            .bg(c.raised)
            .child(div().px(px(10.)).pt(px(8.)).pb(px(4.)).child(text_area(input, "Remarque sur cette ligne")))
            .child(
                div()
                    .row()
                    .justify_end()
                    .gap(px(4.))
                    .px(px(6.))
                    .pb(px(6.))
                    .child(Button::new("drop-writer", "Annuler").small().quiet().on_click(cancel))
                    .child(
                        Button::new("add-remark", "Ajouter")
                            .small()
                            .disabled(empty)
                            .key(keys::fixed("secondary-enter", cx))
                            .on_click(add),
                    ),
            )
            .into_any_element()
    }

    fn card_frame(
        &mut self,
        at: u32,
        checkpoint: CheckpointId,
        (files, added, removed): (usize, u32, u32),
        rows: Vec<AnyElement>,
        taken: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let remarks = self.card.remarks.len();
        let remarked: HashSet<&str> = self.card.remarks.iter().map(|remark| remark.spot.path.as_str()).collect();
        let repo = self.card.repos.first().map(|changes| changes.repo.clone());
        let panel = repo.map(|repo| {
            Button::new("changes-panel", "Ouvrir dans le panneau")
                .small()
                .quiet()
                .before(Icon::Panel)
                .on_click(go::go(Target::Changes { repo, path: None }))
        });
        let toggle = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.card.restore = !this.card.restore;
            cx.notify();
        });
        let close = |this: &mut Self, cx: &mut Context<Self>| {
            this.card.restore = false;
            cx.notify();
        };
        let undo_all = div()
            .relative()
            .child(Button::new("undo-turn", "Tout annuler").small().quiet().on_click(toggle))
            .when(self.card.restore, |el| el.child(self.restore_menu(checkpoint, close, cx)));
        let send = (remarks > 0).then(|| {
            Button::new("send-remarks", "Envoyer les remarques")
                .small()
                .primary()
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.send_remarks(cx)))
        });
        let note = if remarks == 1 {
            Some("1 remarque prête. Les suivantes partent avec elle, en un seul message.".to_string())
        } else if remarks > 1 {
            Some(format!(
                "{remarks} remarques prêtes, sur {}. Elles partent ensemble, en un seul message.",
                words::count(remarked.len(), "fichier"),
            ))
        } else {
            taken.then(|| "Claude apprend à ton prochain message les blocs que tu as annulés.".to_string())
        };
        let note = note.unwrap_or_else(|| "Un clic sur une ligne y ajoute une remarque pour Claude.".into());
        // The button that undoes the whole turn stays away from the others, and away while remarks wait.
        let undo_all = (remarks == 0 && self.card.writing.is_none()).then(|| undo_all.into_any_element());
        let actions = send
            .map(IntoElement::into_any_element)
            .into_iter()
            .chain(panel.map(IntoElement::into_any_element))
            .chain(undo_all.map(|undo_all| [div().fill().into_any_element(), undo_all]).into_iter().flatten());
        StepCard::new(("changes", at as usize), Icon::Changes, Tone::Plain, "Changements du tour")
            .detail(words::count(files, "fichier"))
            .end(line_counts(added, removed, cx))
            .rows(rows)
            .actions(actions)
            .note(note)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(old: Option<u32>, new: Option<u32>) -> DiffLine {
        DiffLine { old, new, text: String::new() }
    }

    #[test]
    fn a_long_block_says_what_it_holds() {
        let hunk = |lines| Hunk { old_start: 1, new_start: 1, context: String::new(), lines };
        assert_eq!(block_size(&hunk(vec![line(None, Some(1)), line(None, Some(2))])), "2 lignes ajoutées");
        assert_eq!(block_size(&hunk(vec![line(Some(1), None)])), "1 ligne enlevée");
        assert_eq!(block_size(&hunk(vec![line(Some(1), Some(1)), line(None, Some(2))])), "1 ligne ajoutée");
        assert_eq!(
            block_size(&hunk(vec![line(Some(1), None), line(Some(2), None), line(None, Some(1))])),
            "1 ligne ajoutée, 2 enlevées"
        );
    }

    #[test]
    fn the_remarks_leave_in_one_message_with_their_place() {
        let spot = |path: &str| Spot { repo: "repo".into(), path: path.into(), block: 1, line: 0 };
        let remarks = [
            Remark { spot: spot("a.rs"), number: 213, before: false, text: "Pourquoi une table ?".into() },
            Remark { spot: spot("b.rs"), number: 14, before: true, text: "Garde cette ligne.".into() },
        ];
        assert_eq!(
            remarks_message(&remarks),
            "Mes remarques sur tes changements :\n\n- `a.rs`, ligne 213 : Pourquoi une table ?\n\
             - `b.rs`, ligne 14 avant le changement : Garde cette ligne."
        );
    }
}
