//! What the shell does with the actions of the views.

use super::{Grip, PANEL_MIN, Page, SIDEBAR_MAX, SIDEBAR_MIN, Shell, THREAD_MIN};
use crate::{
    agents::{Place, Shown, Who},
    client::Ask as _,
    go::*,
    overlays::{self, AskView, Scope},
    sidebar::Sidebar,
    thread::{ThreadView, work},
};
use protocol::{Member, ThreadId};
use std::path::{Path, PathBuf};
use ui::{OpenPath, prelude::*};

impl Shell {
    pub(super) fn go(&mut self, Go(target): &Go, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(target, Target::Workspace(Some(_))) {
            self.land(window, cx);
        }
        match target.clone() {
            Target::Thread(thread) => {
                let workspace = cx.replica().threads.get(&thread).map(|thread| thread.workspace.clone());
                if workspace.is_some() && workspace != self.workspace {
                    return self.set_workspace(workspace, Page::Thread(thread), window, cx);
                }
                self.show(Page::Thread(thread), window, cx);
            }
            Target::Work => self.show(Page::Work, window, cx),
            Target::Tickets => self.show(Page::Tickets, window, cx),
            Target::Ticket(ticket) => self.show(Page::Ticket(ticket), window, cx),
            Target::Step(ticket, step) => {
                self.show(Page::Ticket(ticket), window, cx);
                if let Some(page) = &self.ticket {
                    page.update(cx, |page, cx| page.show_step(step, window, cx));
                }
            }
            Target::Questions => self.show(Page::Questions, window, cx),
            Target::Question(decision) => {
                self.show(Page::Questions, window, cx);
                if let Some(page) = &self.questions {
                    page.update(cx, |page, cx| page.open(&decision, window, cx));
                }
            }
            Target::Agents => self.show(Page::Agents, window, cx),
            Target::Todo(todo) => {
                self.show(Page::Todo, window, cx);
                if let Some(page) = &self.todo {
                    page.update(cx, |page, cx| match todo {
                        Some(todo) => page.select(&todo, window, cx),
                        None => page.start(window, cx),
                    });
                }
            }
            Target::Profile(id) => self.show_crew(Shown::Profile(id), window, cx),
            Target::StepModel(id) => self.show_crew(Shown::Step(id), window, cx),
            Target::StepList(id) => self.show_crew(Shown::List(id), window, cx),
            Target::Reviews => self.show(Page::Reviews, window, cx),
            Target::Review(pull) => self.show(Page::Review(pull), window, cx),
            Target::Launch(pull) => {
                self.show(Page::Review(pull), window, cx);
                if let Some(page) = self.review() {
                    page.update(cx, |page, cx| page.launch(false, window, cx));
                }
            }
            Target::New => drop(self.ask(window, cx)),
            Target::Ask(text) => {
                if let Some(ask) = self.ask(window, cx) {
                    ask.update(cx, |ask, cx| ask.write(&text, window, cx));
                }
            }
            Target::Files => self.show(Page::Files, window, cx),
            Target::Settings(section) => self.show(Page::Settings(section), window, cx),
            Target::Faults(fault) => {
                self.show(Page::Faults, window, cx);
                if let Some(page) = &self.faults {
                    page.update(cx, |page, cx| page.select(fault, cx));
                }
            }
            Target::Workspace(None) => self.show(Page::Welcome, window, cx),
            Target::Workspace(Some(workspace)) => self.enter(workspace, window, cx),
            target => self.show_in_panel(target, true, window, cx),
        }
    }

    fn show_crew(&mut self, shown: Shown, window: &mut Window, cx: &mut Context<Self>) {
        self.show(Page::Agents, window, cx);
        if let Some(page) = &self.agents {
            page.update(cx, |page, cx| page.show(shown, window, cx));
        }
    }

    /// Shows a target in the panel of the open page. Without a panel, the page that fits opens first. The panel
    /// takes the keyboard when the user opens it, and not when Claude shows something.
    pub(super) fn show_in_panel(&mut self, target: Target, focus: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.close_overlay(window, cx);
        if let Some(steps) = self.steps(cx) {
            return steps.update(cx, |steps, cx| steps.show(target, window, cx));
        }
        if let Some(thread) = self.led(cx)
            && !matches!(target, Target::Pull { .. })
        {
            return self.show_from_agents(&thread, target, focus, window, cx);
        }
        // An agent shows with its thread, and this page has none.
        let is_of_a_thread = matches!(target, Target::Team | Target::Agent(_) | Target::Answer(_));
        if is_of_a_thread && !matches!(self.page, Page::Thread(_) | Page::Review(_)) {
            return;
        }
        if !self.has_panel() && self.page != Page::Files && self.review().is_none() {
            let page = match &target {
                Target::Pull { pull, .. } => Page::Review(pull.clone()),
                _ => Page::Files,
            };
            self.show(page, window, cx);
        }
        if let Some(review) = self.review() {
            return review.update(cx, |review, cx| review.show(target, focus, window, cx));
        }
        let pane = self.pane(window, cx);
        let shown = pane.open;
        pane.open = true;
        let panel = pane.panel.clone();
        panel.update(cx, |panel, cx| panel.show(target, shown, window, cx));
        if focus {
            panel.focus_handle(cx).focus(window, cx);
        }
        cx.notify();
    }

    /// The page of the agents has no panel. An agent shows on the page, and the rest shows beside the conversation.
    fn show_from_agents(
        &mut self,
        thread: &ThreadId,
        target: Target,
        focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let replica = cx.replica();
        let call = match &target {
            Target::Team => return,
            Target::Agent(call) => Some(call.clone()),
            Target::Answer(post) => {
                let from = replica.open.get(thread).and_then(|open| open.posts.get(post)).map(|post| &post.from);
                from.and_then(|from| if let Member::Agent(call) = from { Some(call.clone()) } else { None })
            }
            _ => None,
        };
        if call.is_some() {
            return self.show_crew(Shown::Agent(Who { thread: thread.clone(), call }), window, cx);
        }
        let Some(place) = replica.threads.get(thread).map(|thread| Place::of(thread, cx).target) else { return };
        self.go(&Go(place), window, cx);
        if self.page != Page::Agents {
            self.show_in_panel(target, focus, window, cx);
        }
    }

    /// A link of a text names a file, or a folder with a `/` at its end. A file that the system opens can be outside the
    /// repositories, such as a page that Claude wrote in a temporary folder.
    pub(super) fn open_path(&mut self, link: &OpenPath, window: &mut Window, cx: &mut Context<Self>) {
        let place = match self.thread(cx).or_else(|| self.led(cx)) {
            Some(thread) => work::place_of(&thread, &link.path, cx),
            None => work::repo_of(&link.path, cx),
        };
        if opens_with_system(&link.path, &cx.replica().settings.code.open_with_system) {
            let file = place.and_then(|(repo, path)| Some(work::folder_of(&repo, cx)?.join(path)));
            let file = file.or_else(|| Path::new(&*link.path).is_absolute().then(|| PathBuf::from(&*link.path)));
            if let Some(file) = file {
                cx.open_with_system(&file);
            }
            return;
        }
        let Some((repo, path)) = place else { return };
        let target = match path.strip_suffix('/') {
            Some(folder) => Target::Folder { repo, folder: folder.into() },
            None => Target::File { repo, path, line: link.line },
        };
        self.show_in_panel(target, true, window, cx);
    }

    pub(super) fn toggle_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(steps) = self.steps(cx) {
            return steps.update(cx, |steps, cx| steps.toggle_panel(window, cx));
        }
        if let Some(review) = self.review() {
            return review.update(cx, |review, cx| review.toggle_talk(window, cx));
        }
        if !self.has_panel() {
            return;
        }
        let pane = self.pane(window, cx);
        pane.open = !pane.open;
        let panel = pane.panel.clone();
        if pane.open {
            panel.focus_handle(cx).focus(window, cx);
        } else {
            self.fold(false, window, cx);
            self.focus_left(window, cx);
        }
        cx.notify();
    }

    /// Gives the width to the panel, or brings the left part back. A hidden panel opens.
    pub(super) fn toggle_thread(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(review) = self.review() {
            return review.update(cx, |review, cx| review.toggle_wide(window, cx));
        }
        if !self.has_panel() {
            return;
        }
        let folded = match self.panel_state() {
            Some(folded) => !folded,
            None => {
                self.toggle_panel(window, cx);
                true
            }
        };
        self.fold(folded, window, cx);
        let panel = self.pane(window, cx).panel.clone();
        match folded {
            true => panel.focus_handle(cx).focus(window, cx),
            false => self.focus_left(window, cx),
        }
        cx.notify();
    }

    fn fold(&mut self, folded: bool, window: &mut Window, cx: &mut Context<Self>) {
        let pane = self.pane(window, cx);
        pane.folded = folded;
        let panel = pane.panel.clone();
        panel.update(cx, |panel, cx| panel.set_folded(folded, cx));
    }

    /// The keys go through the focus. What leaves the screen gives it to what stays.
    fn focus_left(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pane = self.pane(window, cx);
        if let Some(thread) = &pane.thread {
            thread.focus_handle(cx).focus(window, cx);
        }
    }

    /// The keyboard was in a part that left the screen. A part that is not on the screen hears no key, so the keyboard
    /// goes to the first one that is.
    pub(super) fn catch_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let overlay = self.overlay.as_ref().map(|opened| opened.focus.clone());
        let pane = self.panes.iter().find(|pane| pane.page == self.page && pane.open);
        let panel = pane.map(|pane| pane.panel.focus_handle(cx));
        let all = overlay.into_iter().chain([self.page_focus.clone()]).chain(panel);
        let shown = all.into_iter().find(|focus| focus.is_rendered(window));
        shown.unwrap_or_else(|| self.focus.clone()).focus(window, cx);
    }

    pub(super) fn open(&mut self, Open(overlay): &Open, window: &mut Window, cx: &mut Context<Self>) {
        self.land(window, cx);
        let opened = self.close_overlay(window, cx);
        if opened.as_ref() == Some(overlay) {
            return;
        }
        let thread = match self.page {
            Page::Files => self.pane(window, cx).panel.clone().read(cx).copy_thread(cx),
            _ => self.thread(cx).or_else(|| self.led(cx)),
        };
        if *overlay == Overlay::Ask
            && let (None, Some(workspace)) = (&self.ask, &self.workspace)
        {
            self.ask = Some(AskView::new(workspace.clone(), window, cx));
        }
        let scope = Scope { workspace: self.workspace.clone(), thread, ask: self.ask.clone() };
        if let Some(opened) = overlays::open(overlay.clone(), scope, window, cx) {
            self.overlay = Some(opened);
            cx.notify();
        }
    }

    /// Gives the keyboard back to what had it.
    pub(crate) fn close_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Overlay> {
        let opened = self.overlay.take()?;
        if let Some(previous) = opened.previous {
            previous.focus(window, cx);
        }
        cx.notify();
        Some(opened.overlay)
    }

    pub(super) fn close(&mut self, _: &Close, window: &mut Window, cx: &mut Context<Self>) {
        if self.close_overlay(window, cx).is_none() && !self.sidebar.update(cx, Sidebar::close) {
            cx.propagate();
        }
    }

    pub(super) fn go_back(&mut self, _: &Back, window: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.back.pop() else { return };
        self.ahead.push(self.page.clone());
        self.turn_to(page, window, cx);
    }

    pub(super) fn go_forward(&mut self, _: &Forward, window: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.ahead.pop() else { return };
        self.back.push(self.page.clone());
        self.turn_to(page, window, cx);
    }

    pub(super) fn launch_review(&mut self, _: &LaunchReview, window: &mut Window, cx: &mut Context<Self>) {
        match self.pull(cx) {
            Some(pull) => self.go(&Go(Target::Launch(pull)), window, cx),
            None => self.show(Page::Reviews, window, cx),
        }
    }

    /// The oldest question of the workspace that is not on the screen.
    pub(super) fn next_decision(&mut self, _: &NextDecision, window: &mut Window, cx: &mut Context<Self>) {
        let here = self.thread(cx);
        let replica = cx.replica();
        let open = replica.decisions.values().filter(|one| one.is_open()).cloned().chain(replica.agent_questions());
        let open = open.filter(|one| self.workspace.as_ref().is_none_or(|here| *here == one.workspace));
        let next = open.filter(|one| one.thread.is_some() && one.thread != here).min_by_key(|one| one.created_at);
        let next = next.and_then(|one| cx.replica().threads.get(&one.thread?).cloned());
        let Some(thread) = next else { return self.focus_message(&FocusMessage, window, cx) };
        let target = Place::of(&thread, cx).target;
        let is_review = matches!(target, Target::Review(_));
        self.go(&Go(target), window, cx);
        // The question of a review is in its conversation.
        if is_review {
            self.focus_message(&FocusMessage, window, cx);
        }
    }

    pub(super) fn next_detail(&mut self, _: &NextDetail, _: &mut Window, cx: &mut Context<Self>) {
        use protocol::{Command, Detail};
        let mut settings = cx.settings().clone();
        settings.detail = match settings.detail {
            Detail::Normal => Detail::Detailed,
            Detail::Detailed => Detail::Full,
            Detail::Full => Detail::Normal,
        };
        cx.command(Command::UpdateSettings(settings.into()));
    }

    /// The thread on the screen, with its message box.
    fn messages(&self, cx: &App) -> Option<Entity<ThreadView>> {
        match self.steps(cx) {
            Some(steps) => Some(steps.read(cx).thread().clone()),
            None if self.review().is_some() => self.review()?.read(cx).talk().cloned(),
            None => self.panes.last().filter(|pane| pane.page == self.page)?.thread.clone(),
        }
    }

    pub(super) fn focus_message(&mut self, _: &FocusMessage, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(thread) = self.messages(cx) {
            return thread.focus_handle(cx).focus(window, cx);
        }
        if let Some(review) = self.review() {
            review.update(cx, |review, cx| review.ask(None, window, cx));
        }
    }

    pub(super) fn find_reviews(
        &mut self,
        FindReviews(text): &FindReviews,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show(Page::Reviews, window, cx);
        if let Some(page) = &self.reviews {
            page.update(cx, |page, cx| page.find(text, window, cx));
        }
    }

    pub(super) fn attach(&mut self, Attach(attachment): &Attach, window: &mut Window, cx: &mut Context<Self>) {
        let attachment = attachment.clone();
        if let Some(thread) = self.messages(cx) {
            let composer = thread.read(cx).composer.clone();
            composer.update(cx, |composer, cx| composer.attach(attachment, cx));
            return composer.focus_handle(cx).focus(window, cx);
        }
        if let Some(review) = self.review() {
            return review.update(cx, |review, cx| review.ask(Some(attachment), window, cx));
        }
        if let Some(ask) = self.ask(window, cx) {
            ask.update(cx, |ask, cx| ask.attach(attachment, cx));
        }
    }

    /// The window that starts a thread. It opens if it is closed.
    fn ask(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Entity<AskView>> {
        if self.overlay.as_ref().is_none_or(|opened| opened.overlay != Overlay::Ask) {
            self.open(&Open(Overlay::Ask), window, cx);
        }
        self.ask.clone()
    }

    pub(super) fn resize(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(grip) = self.resizing else { return };
        if !event.dragging() {
            self.resizing = None;
            return cx.notify();
        }
        if grip == Grip::Sidebar {
            self.sidebar_px = f32::from(event.position.x).clamp(SIDEBAR_MIN, SIDEBAR_MAX);
            return cx.notify();
        }
        let left = self.sidebar_width();
        let width = f32::from(window.viewport_size().width) - left;
        let wanted = f32::from(event.position.x) - left;
        self.split = wanted.clamp(THREAD_MIN, (width - PANEL_MIN).max(THREAD_MIN)) / width;
        cx.notify();
    }
}

/// A file, not a folder, with one of `extensions`, with or without its dot, in any case.
fn opens_with_system(path: &str, extensions: &[String]) -> bool {
    let extension = Path::new(path).extension().and_then(|extension| extension.to_str());
    let known =
        |extension: &str| extensions.iter().any(|known| known.trim_start_matches('.').eq_ignore_ascii_case(extension));
    !path.ends_with('/') && extension.is_some_and(known)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_opens_with_the_system() {
        let extensions = ["html".to_string(), ".PDF".to_string()];
        for path in ["target/mockups/atelier.html", "/tmp/a.HTML", "docs/guide.pdf"] {
            assert!(opens_with_system(path, &extensions), "{path}");
        }
        for path in ["src/main.rs", "html", "site.html/", "notes.htm"] {
            assert!(!opens_with_system(path, &extensions), "{path}");
        }
        assert!(!opens_with_system("a.html", &[]), "an empty list opens all in the panel");
    }
}
