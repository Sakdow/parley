use super::{
    CodePanel, Wish,
    changes::Since,
    drawer::Tab,
    keys::{self, *},
    nav::Spot,
    tree::Key,
};
use crate::{client::Ask as _, go, keys::of as keys_of, words};
use protocol::DebugAction;
use ui::prelude::*;

const EXPLORER: f32 = 228.;
/// The files of the menu of the path.
const RECENT: usize = 10;

impl CodePanel {
    /// `+29 −2`, without the part that is zero.
    fn counts(added: u32, removed: u32, cx: &App) -> AnyElement {
        let c = cx.colors();
        let part = |sign: &str, count: u32, color: Hsla| {
            (count > 0).then(|| div().text_color(color).child(format!("{sign}{count}")))
        };
        let parts = [part("+", added, c.added), part("−", removed, c.removed)];
        div().row().flex_none().gap(px(4.)).type_small().children(parts.into_iter().flatten()).into_any_element()
    }

    fn switch(&self, selected: usize, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.weak_entity();
        let pick = move |index: usize, window: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.switch_to(index, window, cx));
        };
        Segmented::new("view", selected).option("Diff").option("Fichier").on_pick(pick).into_any_element()
    }

    fn switch_to(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let key = match &self.spot {
            Spot::File(key, _) => Some(key.clone()),
            _ => self.diff.read(cx).current(),
        };
        let wish = match (index, key) {
            (0, Some((repo, path))) => Wish::Diff { repo, path: Some(path) },
            (_, Some((repo, path))) => Wish::File { repo, path, at: None },
            _ => return,
        };
        self.wish(&wish, window, cx);
    }

    fn header(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let c = *cx.colors();
        let bar = div()
            .row()
            .flex_none()
            .h(px(size::TAB_BAR))
            .pl(px(12.))
            .pr(px(8.))
            .gap(px(10.))
            .border_b_1()
            .border_color(c.line);
        match self.spot.clone() {
            Spot::Folder(_) => None,
            Spot::Diff(_) => {
                let (files, added, removed) = self.changes.read(cx).size();
                let title = match (&self.scope.thread, self.changes.read(cx).since) {
                    (None, _) => "Les changements",
                    (Some(_), Since::Commit) => "Pas encore commité",
                    (Some(_), Since::Start) => "Tout ce que le fil a changé",
                };
                let counts = (files > 0).then(|| Self::counts(added, removed, cx));
                let switch = (files > 0).then(|| self.switch(0, cx));
                Some(
                    bar.child(div().fill().truncate().child(title))
                        .children(counts)
                        .children(switch)
                        .into_any_element(),
                )
            }
            Spot::File(key, _) => {
                let change = self.changes.read(cx).file(&key.0, &key.1).map(|file| (file.added, file.removed));
                let counts = change.map(|(added, removed)| Self::counts(added, removed, cx));
                let switch = change.map(|_| self.switch(1, cx));
                let path = self.path(&key, cx);
                let save = self.save_button(cx);
                Some(bar.child(path).children(save).children(counts).children(switch).into_any_element())
            }
        }
    }

    /// Where the file is. It opens the list of the files that the user had before.
    fn path(&self, (repo, path): &Key, cx: &mut Context<Self>) -> AnyElement {
        let c = *cx.colors();
        let name = cx.replica().repos.get(&repo.base()).map(|repo| repo.name.clone()).unwrap_or_default();
        let (folder, file) = path.rsplit_once('/').unwrap_or(("", path));
        let parents: Vec<&str> =
            std::iter::once(name.as_str()).chain(folder.split('/')).filter(|part| !part.is_empty()).collect();
        let toggle = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.recent = !this.recent;
            cx.notify();
        });
        let crumb = div()
            .id("path")
            .test_support()
            .role(accesskit::Role::Button)
            .aria_label(format!("{path}. Voir les fichiers récents"))
            .tab_index(0)
            .row()
            .min_w_0()
            .h(px(24.))
            .mx(px(-6.))
            .px(px(5.))
            .rounded(px(size::RADIUS))
            .border_1()
            .border_color(c.active.opacity(0.))
            .type_small()
            .text_color(c.text_faint)
            .cursor_pointer()
            .hover(move |s| s.bg(c.hover).text_color(c.text_soft))
            .focus_visible(move |s| s.border_color(c.link))
            .when(self.recent, |el| el.bg(c.active).text_color(c.text_soft))
            .on_click(toggle)
            .child(div().min_w_0().truncate().child(parents.join(" / ")))
            .child(div().flex_none().child(format!(" / {file}")));
        let menu = self.recent.then(|| {
            let this = cx.weak_entity();
            let close = move |_: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| {
                    this.recent = false;
                    cx.notify();
                });
            };
            floating(Place::Below, self.recent_menu(cx), close)
        });
        div().relative().row().fill().child(crumb).children(menu).into_any_element()
    }

    fn recent_menu(&self, cx: &mut Context<Self>) -> Menu {
        let mut menu = Menu::new("recent").width(300.).title("Fichiers récents");
        for key in self.nav.files().into_iter().take(RECENT) {
            let open = self.files.iter().find(|open| open.key == key);
            let dirty = open.is_some_and(|open| open.view.read(cx).is_dirty());
            let here = matches!(&self.spot, Spot::File(shown, _) if *shown == key);
            let folder = key.1.rsplit_once('/').map_or("", |(folder, _)| folder);
            let state = if dirty { "pas enregistré" } else { "" };
            let detail = words::join([folder.to_string(), state.to_string()]);
            let name = words::file_name(&key.1).to_string();
            let open = cx.listener(move |this, _: &ClickEvent, window, cx| {
                let (repo, path) = key.clone();
                this.wish(&Wish::File { repo, path, at: None }, window, cx);
            });
            menu = menu.item(name, open).checked(here);
            if !detail.is_empty() {
                menu = menu.detail(detail);
            }
        }
        menu
    }

    /// Only for a text that is not on the disk yet.
    fn save_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let file = self.file()?.read(cx);
        if !file.is_dirty() && !file.is_saving() {
            return None;
        }
        let save = cx.listener(|this, _: &ClickEvent, window, cx| {
            this.on_file(window, cx, |file, window, cx| file.save(window, cx));
        });
        let button = Button::new("save", "Enregistrer").small().key(keys_of::<Save>(cx)).disabled(file.is_stuck());
        Some(button.on_click(save).into_any_element())
    }

    fn content(&self) -> AnyView {
        match (&self.spot, self.file(), &self.folder) {
            (Spot::File(..), Some(file), _) => file.clone().into(),
            (Spot::Folder(_), _, Some((_, folder, _))) => folder.clone().into(),
            _ => self.diff.clone().into(),
        }
    }

    /// The keys of the panel. They act on the file that shows, wherever the keyboard is.
    fn with_keys(&self, root: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        macro_rules! file {
            ($root:expr, $($action:ident $method:ident),* $(,)?) => {
                $root$(.on_action(cx.listener(|this, _: &$action, window, cx| {
                    this.on_file(window, cx, |file, window, cx| file.$method(window, cx));
                })))*
            };
        }
        macro_rules! debug {
            ($root:expr, $($action:ident $step:ident),* $(,)?) => {
                $root$(.on_action(cx.listener(|this, _: &$action, _, cx| this.debug(DebugAction::$step, cx))))*
            };
        }
        let root = file![
            root,
            Save save,
            Definition definition,
            About about,
            References references,
            Rename rename,
            Fixes fixes,
            GoLine go_line,
            NextProblem next_problem,
            PreviousProblem previous_problem,
            Breakpoint toggle_breakpoint,
            RunTest run_here,
        ];
        let root = debug![
            root,
            DebugPause Pause,
            DebugOver StepOver,
            DebugIn StepIn,
            DebugOut StepOut,
            DebugStop Stop,
        ];
        root.on_action(cx.listener(|this, _: &DebugGo, window, cx| this.debug_go(window, cx)))
            .on_action(cx.listener(|this, _: &go::Close, window, cx| this.close(window, cx)))
            .on_action(cx.listener(|this, _: &go::Back, window, cx| {
                if !this.step(true, window, cx) {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|this, _: &Forward, window, cx| {
                this.step(false, window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleTerminal, window, cx| {
                this.drawer.update(cx, |drawer, cx| drawer.pick(Tab::Terminal, window, cx));
                if this.drawer.read(cx).open_tab().is_none() {
                    this.view_focus(cx).focus(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &go::AddSelection, window, cx| {
                this.on_file(window, cx, |file, window, cx| file.attach(window, cx));
            }))
    }
}

impl Render for CodePanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.code").entered();
        self.seen = true;
        let c = *cx.colors();
        let full = || StyleRefinement::default().size_full();
        let header = self.header(cx);
        let server = self.server_line(cx);
        let drawer = StyleRefinement::default().flex_none().w_full().h(px(self.drawer.read(cx).height()));
        let explorer = div()
            .flex_none()
            .w(px(EXPLORER))
            .h_full()
            .border_r_1()
            .border_color(c.line)
            .child(AnyView::from(self.explorer.clone()).cached(full()));
        let work = div()
            .col()
            .fill()
            .h_full()
            .children(header)
            .children(server)
            .child(div().flex_1().min_h_0().overflow_hidden().child(self.content().cached(full())));
        let root = div()
            .id("code")
            .key_context(keys::CONTEXT)
            .track_focus(&self.focus)
            .col()
            .size_full()
            .child(div().flex().flex_1().min_h_0().child(explorer).child(work))
            .child(AnyView::from(self.drawer.clone()).cached(drawer));
        self.with_keys(root, cx)
    }
}
