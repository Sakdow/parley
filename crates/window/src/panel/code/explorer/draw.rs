use super::{
    super::{changes::Since, page::Used, waiting},
    Explorer, Key, Kind, Making, Node, Stop, Wish,
    entries::TAKES_BACK,
    find::{Found, Hit},
};
use crate::{
    client::Ask as _,
    go::{self, FindFile},
    keys,
    panel::{code::keys::files, diff::change_of},
    words,
};
use gpui_kit::component::input::{Escape, MoveDown, MoveUp};
use protocol::{FileStatus, RuleMark};
use std::ops::Range;
use ui::prelude::*;

/// The scopes of the list of changes, in the order of the switch. The first one needs a turn that changed files.
const SCOPES: [(Since, &str); 3] = [(Since::Turn, "Turn"), (Since::Commit, "Uncommitted"), (Since::Start, "All")];
/// More changed files than this scroll in their own area, so the tree stays on the screen.
const CHANGES: usize = 9;
const INDENT: f32 = 12.;
const GLYPH: f32 = 13.;
/// Between the parts of a row of the tree.
const GAP: f32 = 5.;

/// Where a row of the tree starts.
fn start(depth: usize) -> f32 {
    5. + INDENT * depth as f32
}

/// A changed file, without its lines.
struct Changed {
    key: Key,
    status: FileStatus,
    added: u32,
    removed: u32,
    by_claude: bool,
}

impl Explorer {
    /// What all the rows share: the click, the menu and the marks of the cursor.
    fn frame(&self, id: ElementId, stop: Stop, height: f32, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let c = *cx.colors();
        let key = stop.key();
        let at = self.cursor.as_ref() == Some(&stop);
        let here = match stop {
            Stop::Node(_) => self.shown.as_ref() == Some(key),
            Stop::Found(_) | Stop::Name(..) | Stop::Line(..) | Stop::More(_) => at,
            Stop::Change(_) => self.changed.as_ref() == Some(key),
        };
        let ring = at && self.focus.is_focused(window);
        let menu = {
            let stop = stop.clone();
            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                // The tree takes the keyboard on a mouse button. The menu keeps it.
                window.prevent_default();
                this.open_menu(stop.clone(), Some(event.position), window, cx);
            })
        };
        let held = self.held(&stop, cx);
        let pick = cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.cursor = Some(stop.clone());
            this.enter(window, cx);
            cx.notify();
        });
        div()
            .id(id)
            .role(accesskit::Role::TreeItem)
            .aria_selected(here)
            .group("file")
            .row()
            .w_full()
            .h(px(height))
            .flex_none()
            .rounded(px(size::RADIUS))
            .border_1()
            .border_color(if ring { c.text_strong } else { c.line.opacity(0.) })
            .cursor_pointer()
            .when_else(here, |el| el.bg(c.active), |el| el.hover(move |s| s.bg(c.hover)))
            .on_click(pick)
            .on_mouse_down(MouseButton::Right, menu)
            .when_some(held, |el, held| el.relative().child(held))
    }

    fn change(&self, index: usize, file: &Changed, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let c = *cx.colors();
        let path = &file.key.1;
        let gone = file.status == FileStatus::Deleted;
        let size = line_counts(file.added, file.removed, cx);
        let who = if file.by_claude { ", changed by Claude" } else { "" };
        self.frame(("change", index).into(), Stop::Change(file.key.clone()), size::TREE_ROW, window, cx)
            .aria_label(format!("{path}, +{} −{}{who}", file.added, file.removed))
            .gap(px(6.))
            .px(px(7.))
            .tooltip(tip(format!("{path}{who}")))
            .child(file_icon(FileIcon::of(path), gone))
            .child(
                div()
                    .fill()
                    .truncate()
                    .text_color(c.text_strong)
                    .when(gone, |el| el.line_through().text_color(c.text_faint))
                    .child(words::file_name(path).to_string()),
            )
            .child(size)
            .child(ChangeLetter::new(change_of(file.status)))
            .test_support()
            .into_any_element()
    }

    /// The changed files, with a switch for how far back they go. In the page of the code, the work of the folder is
    /// under them.
    fn changes(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let c = *cx.colors();
        let changes = self.changes.read(cx);
        let (count, added, removed) = changes.size();
        let since = changes.since;
        let nothing = self.scope.is_page()
            && count == 0
            && (since == Since::Start || self.copy.as_ref().is_none_or(|copy| copy.files == 0 && copy.dirty == 0));
        if !self.scope.can_ask() || !changes.loaded || nothing {
            return None;
        }
        let scopes: Vec<Since> = SCOPES
            .iter()
            .map(|(scope, _)| *scope)
            .filter(|scope| *scope != Since::Turn || changes.turn.is_some())
            .collect();
        let rows = cx.processor(|this: &mut Self, range: Range<usize>, window, cx| {
            let changes = this.changes.read(cx);
            let files = changes.files().skip(range.start).take(range.len()).map(|(repo, file)| Changed {
                key: (repo.clone(), file.path.clone()),
                status: file.status,
                added: file.added,
                removed: file.removed,
                by_claude: changes.by_claude(repo, &file.path),
            });
            let files: Vec<Changed> = files.collect();
            files.iter().zip(range).map(|(file, index)| this.change(index, file, window, cx)).collect::<Vec<_>>()
        });
        let current = scopes.iter().position(|scope| *scope == since).unwrap_or(0);
        let model = self.changes.clone();
        let names = SCOPES.iter().filter(|(scope, _)| scopes.contains(scope)).map(|(_, name)| *name);
        let switch = names.fold(Segmented::new("changes-since", current).slim(), |all, name| all.option(name));
        let switch = switch.on_pick(move |index, _, cx| {
            if let Some(scope) = scopes.get(index).copied() {
                model.update(cx, |changes, cx| changes.set_since(scope, cx));
            }
        });
        let head = div()
            .row()
            .flex_wrap()
            .justify_between()
            .gap(px(4.))
            .px(px(4.))
            .child(switch)
            .when(count > 0, |el| el.child(line_counts(added, removed, cx)));
        let empty = match since {
            Since::Commit => "Everything is in a commit.",
            Since::Turn | Since::Start | Since::Point => "Nothing changed here.",
        };
        let work = self.copy.as_ref().and_then(|copy| Used::of(copy, cx));
        let work = work.map(|used| CopyWork::new("copy-work", used.mark, used.name, used.works, go::go(used.target)));
        let column = div().col().flex_none().gap(px(6.)).px(px(6.)).py(px(8.)).border_b_1().border_color(c.line);
        let column = column.child(head);
        let column = match count {
            0 => column.child(file_say(empty, cx).px(px(8.)).pb(px(2.))),
            _ => column.child(
                uniform_list("changed", count, rows)
                    .track_scroll(&self.changes_scroll)
                    .h(px(size::TREE_ROW * count.min(CHANGES) as f32)),
            ),
        };
        Some(column.children(work).into_any_element())
    }

    /// The line of a folder that has nothing to list.
    fn note(node: &Node, index: usize, cx: &App) -> Option<AnyElement> {
        let text = match node.kind {
            Kind::Empty => "Empty folder",
            Kind::Failed => "Can’t open folder",
            Kind::Waiting => "Reading…",
            Kind::Folder { .. } | Kind::File => return None,
        };
        let line = div()
            .row()
            .h(px(size::TREE_ROW))
            .pl(px(start(node.depth) + GLYPH + GAP + size::ICON + GAP))
            .type_small()
            .text_color(cx.colors().text_faint)
            .child(text);
        Some(if node.kind == Kind::Waiting { waiting(("node", index), line, cx) } else { line.into_any_element() })
    }

    fn rule(node: &Node, index: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let c = *cx.colors();
        let waits = node.rule == Some(RuleMark::Waiting);
        let name = format!("Claude’s context in {}", node.name);
        let key = node.key.clone();
        let open = cx.listener(move |_, _: &ClickEvent, _, cx| {
            cx.stop_propagation();
            cx.emit(Wish::Folder { repo: key.0.clone(), folder: key.1.clone() });
        });
        div()
            .id(("rule", index))
            .test_support()
            .role(accesskit::Role::Button)
            .aria_label(name.clone())
            .tooltip(tip(name))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(22.))
            .rounded(px(size::RADIUS_SMALL))
            .when(node.rule.is_none() && !node.key.1.is_empty(), |el| {
                el.invisible().group_hover("file", |s| s.visible())
            })
            .text_color(if waits { c.signal } else { c.text_faint })
            .hover(move |s| s.bg(c.active).text_color(if waits { c.signal } else { c.text }))
            .on_click(open)
            .child(icon(Icon::Rule).size(px(size::ICON_SMALL)))
    }

    fn node(&self, index: usize, node: &Node, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        if let Some(note) = Self::note(node, index, cx) {
            return note;
        }
        let c = *cx.colors();
        let path = &node.key.1;
        let root = path.is_empty();
        let folder = match node.kind {
            Kind::Folder { open } => Some(open),
            _ => None,
        };
        let chevron = folder.map(|open| if open { Icon::ChevronDown } else { Icon::ChevronRight });
        let chevron = chevron.map(|glyph| icon(glyph).size(px(GLYPH)).text_color(c.text_faint));
        // A file keeps the place of the chevron, so its icon is under the one of its folder.
        let place = if folder.is_some() { 0. } else { GLYPH + GAP };
        let change = self.changes.read(cx).file(&node.key.0, path).filter(|_| folder.is_none());
        let change = change.map(|file| (hue_of(file.status, cx), "Changed"));
        let change = change
            .or_else(|| (node.changed && folder.is_none()).then_some((c.hues.amber, "Changed since last commit")));
        let inside = (node.changed && folder == Some(false) && !root).then_some((c.line_strong, "Has changed files"));
        let color = match () {
            () if node.ignored => c.text_faint,
            () if root || change.is_some() || self.shown.as_ref() == Some(&node.key) => c.text_strong,
            () => c.text_soft,
        };
        let read = || (folder.is_none() && self.read.1.contains(path)).then_some((c.line_strong, "Read by Claude"));
        let mark = change.or(inside).or_else(read);
        let mark = mark.map(|(color, name)| {
            let dot = div().id(("mark", index)).size(px(6.)).mx(px(5.)).flex_none().rounded_full().bg(color);
            dot.tooltip(tip(name))
        });
        let rule = folder.is_some().then(|| Self::rule(node, index, cx));
        self.frame(("node", index).into(), Stop::Node(node.key.clone()), size::TREE_ROW, window, cx)
            .aria_label(if root { node.name.clone() } else { path.clone() })
            .aria_level(node.depth + 1)
            .when_some(folder, |el, open| el.aria_expanded(open))
            .gap(px(GAP))
            .pl(px(start(node.depth) + place))
            .pr(px(3.))
            .children(chevron)
            .child(file_icon(node.icon, node.ignored))
            .child(div().fill().truncate().text_color(color).child(node.name.clone()))
            .children(mark)
            .children(rule)
            .test_support()
            .into_any_element()
    }

    fn found(&self, index: usize, found: &Found, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let c = *cx.colors();
        let (file, glyph) = match found.rows.get(index)? {
            Hit::Title(title, count) => return Some(found_title(title.clone(), *count, cx).into_any_element()),
            Hit::File(at) => found.files.get(*at)?,
            Hit::Line(at) => {
                let line = found.lines.get(*at)?;
                let stop = Stop::Line((line.repo.clone(), line.path.clone()), line.line, line.column);
                let row = self.frame(("found", index).into(), stop, size::TREE_ROW, window, cx).px(px(7.));
                let row = row.aria_label(format!("{}, line {}", line.path, line.line)).test_support();
                return Some(row.child(found_line(line.text.trim().to_string(), line.line, cx)).into_any_element());
            }
            Hit::Name(at) => {
                let (name, glyph) = found.names.get(*at)?;
                let stop = Stop::Name((found.of.clone()?, name.path.clone()), name.line);
                let row = self.frame(("found", index).into(), stop, size::TREE_ROW, window, cx).gap(px(6.)).px(px(7.));
                let row = row.aria_label(format!("{}, {}, line {}", name.name, name.path, name.line));
                let row = row.tooltip(tip(format!("{}:{}", name.path, name.line))).child(file_icon(*glyph, false));
                let file = words::file_name(&name.path).to_string();
                let row = row.child(found_name(name.name.clone(), file, name.line, cx));
                return Some(row.test_support().into_any_element());
            }
            Hit::More(key, count) => {
                let stop = Stop::More(key.clone());
                let row = self.frame(("found", index).into(), stop, size::TREE_ROW, window, cx).px(px(9.));
                let row = row.aria_label(format!("{count} more in {}", key.1)).text_color(c.text_faint);
                return Some(row.child(format!("{count} more")).into_any_element());
            }
        };
        let (folder, name) = file.path.rsplit_once('/').unwrap_or(("", &file.path));
        let start = file.path.len() - name.len();
        let lit =
            HighlightStyle { color: Some(c.text_strong), font_weight: Some(FontWeight::MEDIUM), ..Default::default() };
        let hits = file.hits.iter().filter_map(|(from, to)| {
            let range = (*from as usize).max(start) - start..(*to as usize).clamp(start, file.path.len()) - start;
            let fits = name.is_char_boundary(range.start) && name.is_char_boundary(range.end);
            (range.start < range.end && fits).then_some((range, lit))
        });
        let name = StyledText::new(name.to_string()).with_highlights(hits.collect::<Vec<_>>());
        let stop = Stop::Found((file.repo.clone(), file.path.clone()));
        let row = self
            .frame(("found", index).into(), stop, size::TREE_ROW, window, cx)
            .aria_label(file.path.clone())
            .tooltip(tip(file.path.clone()))
            .gap(px(6.))
            .px(px(7.))
            .child(file_icon(*glyph, false))
            .child(div().flex_none().max_w(px(150.)).truncate().text_color(c.text).child(name))
            .child(file_say(folder.to_string(), cx))
            .test_support();
        Some(row.into_any_element())
    }

    fn list(&self, cx: &mut Context<Self>) -> AnyElement {
        let count = self.found.as_ref().map_or(self.nodes.len(), |found| found.rows.len());
        let rows = cx.processor(|this: &mut Self, range: Range<usize>, window, cx| {
            let this = &*this;
            let rows = range.filter_map(|index| match &this.found {
                Some(found) => this.found(index, found, window, cx),
                None => Some(this.node(index, this.nodes.get(index)?, window, cx)),
            });
            rows.collect::<Vec<_>>()
        });
        let list = uniform_list("files", count, rows).track_scroll(&self.scroll);
        list.flex_1().min_h_0().px(px(6.)).py(px(8.)).into_any_element()
    }

    /// The menu or the field that a row holds.
    fn held(&self, stop: &Stop, cx: &mut Context<Self>) -> Option<AnyElement> {
        if let Some(menu) = self.menu.as_ref().filter(|menu| menu.at.is_none() && menu.stop == *stop) {
            let items = self.menu_of(menu, cx);
            return Some(floating(Place::Below, items, Self::on_close(cx)).into_any_element());
        }
        let naming = self.naming.as_ref().filter(|naming| naming.stop == *stop)?;
        let c = *cx.colors();
        let root = cx.replica().repos.get(&stop.key().0.base()).map(|repo| repo.name.clone()).unwrap_or_default();
        let (is_wrong, note) = naming.note(&root);
        let note = div()
            .id("entry-note")
            .test_support()
            .aria_label(note.clone())
            .when(is_wrong, |el| el.role(accesskit::Role::Alert))
            .row()
            .gap(px(6.))
            .type_small()
            .px(px(6.))
            .pb(px(2.))
            .text_color(if is_wrong { c.removed } else { c.text_faint })
            .when(naming.is_running(), |el| el.child(Waves::new()))
            .child(div().min_w_0().truncate().child(note));
        let card = div()
            .id("entry-name")
            .test_support()
            .floating(cx)
            .rounded(px(size::RADIUS_CARD))
            .occlude()
            .type_body()
            .col()
            .gap(px(4.))
            .w(px(260.))
            .p(px(6.))
            .child(Field::new(&naming.field, "Name").code())
            .child(note);
        let at = deferred(anchored().snap_to_window_with_margin(px(8.)).child(card)).with_priority(1);
        Some(div().absolute().left(px(8.)).bottom_0().child(div().absolute().top(px(2.)).child(at)).into_any_element())
    }

    fn on_close(cx: &Context<Self>) -> impl Fn(&mut Window, &mut App) + 'static {
        let this = cx.weak_entity();
        move |window, cx| drop(this.update(cx, |this, cx| this.close_menu(window, cx)))
    }

    fn notice(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (c, text) = (*cx.colors(), self.notice.as_ref()?.text.clone());
        let undo = TAKES_BACK.then(|| {
            let undo = cx.listener(|this, _: &ClickEvent, _, cx| this.take_back(cx));
            Button::new("entry-undo", "Undo").small().quiet().on_click(undo)
        });
        let line = div()
            .id("entry-notice")
            .test_support()
            .role(accesskit::Role::Status)
            .aria_label(text.clone())
            .row()
            .flex_none()
            .gap(px(8.))
            .h(px(size::TAB_BAR))
            .pl(px(12.))
            .pr(px(6.))
            .border_t_1()
            .border_color(c.line)
            .type_small()
            .text_color(c.text_soft)
            .child(icon(Icon::Trash).size(px(size::ICON_SMALL)).text_color(c.text_faint))
            .child(div().fill().truncate().child(text))
            .children(undo);
        Some(line.into_any_element())
    }
}

impl Explorer {
    /// The field that finds a file. The page of the code has it in its bar.
    pub fn field(&self, cx: &mut Context<Self>) -> Div {
        div()
            .row()
            .w_full()
            .capture_action(cx.listener(|this, _: &MoveUp, _, cx| this.step(-1, cx)))
            .capture_action(cx.listener(|this, _: &MoveDown, _, cx| this.step(1, cx)))
            .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                this.clear(window, cx);
                this.focus.focus(window, cx);
                cx.stop_propagation();
            }))
            .child(Field::new(&self.filter, "Go to file").icon(Icon::Search).key(keys::of::<FindFile>(cx)).bare())
    }
}

fn hue_of(status: FileStatus, cx: &App) -> Hsla {
    let c = cx.colors();
    match status {
        FileStatus::Added => c.added,
        FileStatus::Modified => c.hues.amber,
        FileStatus::Deleted => c.removed,
        FileStatus::Renamed => c.hues.blue,
    }
}

impl Render for Explorer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.explorer").entered();
        let c = *cx.colors();
        let quiet = |text: String| div().p(px(12.)).text_color(c.text_faint).child(text).into_any_element();
        let body = match &self.found {
            Some(Found { rows, text, waits, .. }) if rows.is_empty() => match (self.scope.is_page(), waits) {
                (true, true) => quiet("Searching…".into()),
                (true, false) => quiet("Nothing has this text.".into()),
                (false, _) => quiet(format!("No files match “{text}”")),
            },
            _ if self.scope.repos.is_empty() => quiet("No repo here".into()),
            _ => self.list(cx),
        };
        let field = (!self.scope.is_page())
            .then(|| self.field(cx).flex_none().h(px(size::TAB_BAR)).px(px(12.)).border_b_1().border_color(c.line));
        let changes = self.found.is_none().then(|| self.changes(cx)).flatten();
        let tree = div()
            .id("explorer")
            .test_support()
            .key_context(files::CONTEXT)
            .role(accesskit::Role::Tree)
            .aria_label("Files")
            .track_focus(&self.focus)
            .tab_index(0)
            .on_key_down(cx.listener(Self::press))
            .on_action(cx.listener(|this, _: &files::NewFile, window, cx| this.make(Making::File, window, cx)))
            .on_action(cx.listener(|this, _: &files::NewFolder, window, cx| this.make(Making::Folder, window, cx)))
            .on_action(cx.listener(|this, _: &files::Rename, window, cx| this.make(Making::Name, window, cx)))
            .on_action(cx.listener(|this, _: &files::Remove, window, cx| {
                this.on_row(window, cx, |this, stop, window, cx| this.remove(&stop, window, cx));
            }))
            .on_action(cx.listener(|this, _: &files::OpenMenu, window, cx| {
                this.on_row(window, cx, |this, stop, window, cx| this.open_menu(stop, None, window, cx));
            }))
            .col()
            .flex_1()
            .min_h_0()
            .children(changes)
            .child(body);
        let menu = self.menu.as_ref().and_then(|menu| Some((menu.at?, self.menu_of(menu, cx))));
        div()
            .col()
            .size_full()
            .on_action(cx.listener(Self::close))
            .children(field)
            .child(tree)
            .children(self.notice(cx))
            .children(menu.map(|(at, menu)| floating_at(at, menu, Self::on_close(cx))))
    }
}
