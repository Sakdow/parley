//! What the shell does with the actions of the views.

use super::{Grip, PANEL_MIN, Page, Pane, SIDEBAR_MAX, SIDEBAR_MIN, Shell, THREAD_MIN};
use crate::{
    client::Ask as _,
    go::*,
    overlays::{self, Scope},
    thread::work,
};
use std::path::{Path, PathBuf};
use ui::{OpenPath, prelude::*};

impl Shell {
    pub(super) fn go(&mut self, Go(target): &Go, window: &mut Window, cx: &mut Context<Self>) {
        match target.clone() {
            Target::Thread(thread) => {
                let workspace = cx.replica().threads.get(&thread).map(|thread| thread.workspace.clone());
                if workspace.is_some() && workspace != self.workspace {
                    return self.set_workspace(workspace, Page::Thread(thread), window, cx);
                }
                self.show(Page::Thread(thread), window, cx);
            }
            Target::Reviews => self.show(Page::Reviews, window, cx),
            Target::Review(pull) => self.show(Page::Review(pull), window, cx),
            Target::New => self.show(Page::New, window, cx),
            Target::Files => self.show(Page::Files, window, cx),
            Target::Settings(section) => self.show(Page::Settings(section), window, cx),
            Target::Setup => self.show(Page::Setup, window, cx),
            Target::Faults(fault) => {
                self.show(Page::Faults, window, cx);
                if let Some(page) = &self.faults {
                    page.update(cx, |page, cx| page.select(fault, cx));
                }
            }
            Target::Workspace(None) => self.show(Page::Welcome, window, cx),
            Target::Workspace(workspace) => {
                self.workspace.clone_from(&workspace);
                let page = self.first_page(cx);
                self.set_workspace(workspace, page, window, cx);
            }
            target => self.show_in_panel(target, true, window, cx),
        }
    }

    /// Shows a target in the panel of the open page. Without a panel, the page that fits opens first. The panel
    /// takes the keyboard when the user opens it, and not when Claude shows something.
    pub(super) fn show_in_panel(&mut self, target: Target, focus: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.close_overlay(window, cx);
        if !self.has_panel() && self.page != Page::Files {
            let page = match &target {
                Target::Pull { pull, .. } => Page::Review(pull.clone()),
                _ => Page::Files,
            };
            self.show(page, window, cx);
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

    /// A link of a text names a file, or a folder with a `/` at its end. A file that the system opens can be outside the
    /// repositories, such as a page that Claude wrote in a temporary folder.
    pub(super) fn open_path(&mut self, link: &OpenPath, window: &mut Window, cx: &mut Context<Self>) {
        let place = match self.thread(cx) {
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
        let focus = match (&pane.thread, &pane.overview) {
            (Some(thread), _) => Some(thread.focus_handle(cx)),
            (None, Some(overview)) => Some(overview.focus_handle(cx)),
            (None, None) => None,
        };
        if let Some(focus) = focus {
            focus.focus(window, cx);
        }
    }

    pub(super) fn open(&mut self, Open(overlay): &Open, window: &mut Window, cx: &mut Context<Self>) {
        let opened = self.close_overlay(window, cx);
        if opened.as_ref() == Some(overlay) {
            return;
        }
        if let Overlay::Launch(pull) = overlay
            && self.pull(cx).as_ref() != Some(pull)
        {
            self.show(Page::Review(pull.clone()), window, cx);
        }
        let scope = Scope { workspace: self.workspace.clone(), thread: self.thread(cx) };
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
        if self.close_overlay(window, cx).is_none() {
            cx.propagate();
        }
    }

    pub(super) fn go_back(&mut self, _: &Back, window: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.back.pop() else { return };
        let here = self.page.clone();
        self.show(page, window, cx);
        self.back.pop_if(|page| *page == here);
    }

    pub(super) fn launch_review(&mut self, _: &LaunchReview, window: &mut Window, cx: &mut Context<Self>) {
        match self.pull(cx) {
            Some(pull) => self.open(&Open(Overlay::Launch(pull)), window, cx),
            None => self.show(Page::Reviews, window, cx),
        }
    }

    /// The oldest question of the workspace that is not on the screen.
    pub(super) fn next_decision(&mut self, _: &NextDecision, window: &mut Window, cx: &mut Context<Self>) {
        let here = self.thread(cx);
        let replica = cx.replica();
        let open = replica.decisions.values().filter(|d| d.is_open() && d.thread.is_some() && d.thread != here);
        let next = open.min_by_key(|d| d.created_at).and_then(|d| d.thread.clone());
        match next {
            Some(thread) => self.go(&Go(Target::Thread(thread)), window, cx),
            None => self.focus_message(&FocusMessage, window, cx),
        }
    }

    pub(super) fn next_detail(&mut self, _: &NextDetail, _: &mut Window, cx: &mut Context<Self>) {
        use protocol::{Command, Detail};
        let mut settings = cx.replica().settings.clone();
        settings.detail = match settings.detail {
            Detail::Normal => Detail::Detailed,
            Detail::Detailed => Detail::Full,
            Detail::Full => Detail::Normal,
        };
        cx.command(Command::UpdateSettings(settings.into()));
    }

    pub(super) fn focus_message(&mut self, _: &FocusMessage, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Pane { thread: Some(thread), .. }) = self.panes.last().filter(|pane| pane.page == self.page) {
            thread.focus_handle(cx).focus(window, cx);
        }
    }

    pub(super) fn attach(&mut self, Attach(attachment): &Attach, window: &mut Window, cx: &mut Context<Self>) {
        let attachment = attachment.clone();
        if let Some(Pane { thread: Some(thread), .. }) = self.panes.last().filter(|pane| pane.page == self.page) {
            let composer = thread.read(cx).composer.clone();
            composer.update(cx, |composer, cx| composer.attach(attachment, cx));
            return composer.focus_handle(cx).focus(window, cx);
        }
        self.show(Page::New, window, cx);
        if let Some(new) = &self.new {
            new.update(cx, |new, cx| new.attach(attachment, cx));
        }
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
