//! Under the drawing: the list of the points, and the proof of the one that is picked.

use super::{Line, MapEvent, MapView, say, spot_of};
use crate::{
    client::Ask as _,
    go::{Target, go},
    panel::pull::{Load, lines},
    thread::message_tone,
    words,
};
use gpui_kit::accesskit::Role;
use protocol::{Anchor, Command, DiffSide, PointKind, Reader};
use ui::prelude::*;

const HEIGHT: f32 = 262.;
/// The readers of one name that the panel shows.
const MOST_READERS: usize = 30;

impl MapView {
    pub(super) fn view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let c = *cx.colors();
        match &self.load {
            Load::Started => return div().into_any_element(),
            Load::Slow => {
                return div()
                    .row()
                    .gap(px(8.))
                    .p(px(14.))
                    .text_color(c.text_faint)
                    .child(Waves::new())
                    .child("Calcul de la carte")
                    .into_any_element();
            }
            Load::Failed(reason) => {
                return Empty::new(Icon::Warning, "La carte n’est pas arrivée", reason.clone())
                    .child(
                        Button::new("map-again", "Réessayer")
                            .before(Icon::Refresh)
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.ask(cx))),
                    )
                    .into_any_element();
            }
            Load::Ready => {}
        }
        if self.plan.nodes.is_empty() && self.lines.is_empty() {
            let detail = "Aucun module ne change. Le diff montre le reste.";
            return Empty::new(Icon::Layers, "Rien à montrer sur la carte", detail).into_any_element();
        }
        div()
            .col()
            .size_full()
            .when(!self.plan.nodes.is_empty(), |el| {
                el.child(div().flex_1().min_h(px(160.)).w_full().child(self.drawing(window, cx)))
            })
            .when(!self.lines.is_empty(), |el| el.child(self.below(window, cx)))
            .into_any_element()
    }

    fn below(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let c = *cx.colors();
        let item = cx.processor(|this: &mut Self, index: usize, _, cx| this.row(index, cx));
        let points = div()
            .id("map-points")
            .test_support()
            .role(Role::List)
            .aria_label("Ce qui change entre modules")
            .track_focus(&self.focus)
            .tab_index(0)
            .on_key_down(cx.listener(Self::key_down))
            .h_full()
            .border_1()
            .border_color(c.line.opacity(0.))
            .focus_visible(move |s| s.border_color(c.link))
            .child(list(self.list.clone(), item).size_full().py(px(5.)));
        div()
            .flex()
            .flex_none()
            .w_full()
            .h(px(HEIGHT))
            .max_h(relative(0.6))
            .border_t_1()
            .border_color(c.line)
            .child(points.flex_1().min_w_0())
            .children(self.detail(window, cx).map(|detail| {
                div()
                    .id("map-detail")
                    .flex_basis(px(0.))
                    .flex_grow(1.45)
                    .min_w_0()
                    .h_full()
                    .overflow_y_scroll()
                    .border_l_1()
                    .border_color(c.line)
                    .child(detail)
            }))
    }

    fn row(&mut self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let c = *cx.colors();
        let Some(line) = self.lines.get(index) else { return div().into_any_element() };
        let content = match line {
            Line::Title(title) => div()
                .px(px(8.))
                .pt(px(if index == 0 { 3. } else { 12. }))
                .pb(px(5.))
                .type_small()
                .text_color(c.text_faint)
                .child(*title)
                .into_any_element(),
            Line::Note(text) => {
                div().px(px(8.)).pt(px(8.)).type_small().text_color(c.text_faint).child(text.clone()).into_any_element()
            }
            Line::Point(at) => self.point(*at, cx),
            Line::Module(at) => {
                let Some(module) = self.map.modules.get(*at) else { return div().into_any_element() };
                let (id, name) = (module.id.clone(), name_of(&module.id, &module.label));
                Row::new(("rest", *at))
                    .name(name.clone())
                    .min_h(px(size::TREE_ROW))
                    .child(div().truncate().text_color(c.text_soft).child(name))
                    .end(lines(module.added, module.removed, cx))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.open_module(&id, cx)))
                    .into_any_element()
            }
        };
        div().w_full().px(px(7.)).child(content).into_any_element()
    }

    fn point(&self, at: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(point) = self.map.points.get(at) else { return div().into_any_element() };
        let message = self.message_of(point, cx);
        let dot = match message {
            Some(message) => Dot::new(message_tone(message.kind)),
            None if point.risk >= say::HIGH => Dot::new(Tone::Signal),
            None => Dot::new(Tone::Faint),
        };
        let title = say::title(point);
        Row::new(("point", at))
            .name(title.clone())
            .selected(self.picked == Some(at))
            .min_h(px(48.))
            .start(dot)
            .child(two_lines(title, say::state(&self.map, point, message), cx))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.focus.focus(window, cx);
                this.pick(at, cx);
            }))
            .into_any_element()
    }

    fn detail(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let c = *cx.colors();
        let point = self.map.points.get(self.picked?)?.clone();
        let message = self.message_of(&point, cx);
        // The card of the message shows its proof.
        let proof = message.and_then(|message| message.proof.as_ref()).map(|proof| (proof.path.clone(), proof.line));
        let message = message.map(|message| SharedString::from(message.id.as_str().to_string()));
        let removed = match &point.kind {
            PointKind::StillRead { name, .. } => self.map.removed.iter().find(|one| one.name == *name).cloned(),
            _ => None,
        };
        let readers = removed.as_ref().map_or(&[][..], |one| &one.readers);
        let is_proof = |reader: &&Reader| proof.as_ref() == Some(&(reader.path.clone(), reader.line));
        let shown = readers.iter().filter(|reader| !is_proof(reader)).take(MOST_READERS).enumerate();
        let readers: Vec<_> = shown.map(|(index, reader)| self.reader(index, reader, cx)).collect();
        let code = div()
            .flex_none()
            .border_1()
            .border_color(c.line)
            .rounded(px(8.))
            .overflow_hidden()
            .bg(c.pane)
            .children(point.anchor.as_ref().map(|anchor| self.anchor(anchor, cx).test_support()))
            .children(readers);
        let spot = point.anchor.as_ref().map(spot_of);
        let write = |spot| {
            Button::new("map-write", "Écrire un message")
                .small()
                .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(MapEvent::Write(Clone::clone(&spot)))))
        };
        let write = spot.filter(|_| message.is_none()).map(write);
        let ignore = removed.map(|one| {
            let (pull, name) = (self.pull.clone(), one.name.clone());
            Button::new("ignore-name", "Ignorer ce nom")
                .quiet()
                .small()
                .tip("La carte ne montre plus ce nom pour cette PR")
                .on_click(move |_, _, cx| cx.command(Command::IgnoreName { pull: pull.clone(), name: name.clone() }))
        });
        let card = message.map(|key| (self.draw)(&key, window, cx));
        let detail = div()
            .col()
            .gap(px(8.))
            .p(px(10.))
            .px(px(16.))
            .when(point.anchor.is_some(), |el| el.child(code))
            .children(card)
            .when(write.is_some() || ignore.is_some(), |el| {
                el.child(div().row().flex_none().gap(px(4.)).children(write).children(ignore))
            });
        Some(detail.into_any_element())
    }

    /// The line of the pull request. A click shows it in the diff.
    fn anchor(&self, anchor: &Anchor, cx: &mut Context<Self>) -> Stateful<Div> {
        let c = *cx.colors();
        let (sign, back) = if anchor.side == DiffSide::Old { ("−", c.removed_back) } else { ("+", c.added_back) };
        let (path, line) = (anchor.path.clone(), anchor.line);
        let open = cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(MapEvent::Line { path: path.clone(), line }));
        let place = format!("{}, ligne {}", words::file_name(&anchor.path), anchor.line);
        code_line("map-line".into(), &place, &format!("{sign} {}", anchor.text.trim()), cx)
            .bg(back)
            .role(Role::Link)
            .aria_label(format!("Voir {place} dans le diff"))
            .tab_index(0)
            .cursor_pointer()
            .hover(move |s| s.bg(c.hover))
            .focus_visible(move |s| s.bg(c.hover))
            .tooltip(tip("Voir dans le diff"))
            .on_click(open)
    }

    fn reader(&self, index: usize, reader: &Reader, cx: &mut Context<Self>) -> Stateful<Div> {
        let c = *cx.colors();
        let place = format!("{}, {}, ligne {}", reader.repo, words::file_name(&reader.path), reader.line);
        let repo = cx.replica().repos.values().find(|repo| repo.name == reader.repo).map(|repo| repo.id.clone());
        let element = code_line(("reader", index).into(), &place, reader.text.trim(), cx)
            .border_t_1()
            .border_color(c.line)
            .tooltip(tip(format!("{}/{}", reader.repo, reader.path)));
        let Some(repo) = repo else { return element };
        element
            .role(Role::Link)
            .aria_label(format!("Ouvrir {place}"))
            .tab_index(0)
            .cursor_pointer()
            .hover(move |s| s.bg(c.hover))
            .focus_visible(move |s| s.bg(c.hover))
            .on_click(go(Target::File { repo, path: reader.path.clone(), line: Some(reader.line) }))
    }
}

fn code_line(id: ElementId, place: &str, code: &str, cx: &App) -> Stateful<Div> {
    let c = cx.colors();
    div()
        .id(id)
        .px(px(12.))
        .py(px(5.))
        .child(div().type_small().text_color(c.text_faint).truncate().child(place.to_string()))
        .child(div().type_code().truncate().child(code.to_string()))
}

/// The tests and the documents are in one module each. They have no path to show.
fn name_of(id: &str, label: &str) -> SharedString {
    match id {
        "@tests" => "Tests".into(),
        "@docs" => "Doc".into(),
        id if id.contains('/') => id.to_string().into(),
        _ => label.to_string().into(),
    }
}
