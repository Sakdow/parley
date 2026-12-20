//! The list of the errors, by weight, under the state of the link.

use super::{
    FaultsPage,
    facts::{self, Entry, Group, Watch},
    link,
};
use crate::{
    client::Ask as _,
    go::{Target, go},
    words,
};
use accesskit::Role;
use gpui_kit::TestSupportExt as _;
use protocol::{Command, Fault, FaultId, FaultState};
use ui::prelude::*;

const ROW: f32 = 54.;
const DOT: f32 = 40.;
const COUNT: f32 = 76.;
const LAST: f32 = 112.;
const VERSION: f32 = 92.;
const STATE: f32 = 164.;
const ACTION: f32 = 100.;
/// Under this width the version leaves its place to the message.
const NARROW: f32 = 820.;

pub fn small(text: impl Into<SharedString>, cx: &App) -> Div {
    div().type_small().truncate().text_color(cx.colors().text_faint).child(text.into())
}

/// Orange waits for the user. Red stopped a part of the app.
pub fn mark(fault: &Fault) -> AnyElement {
    match fault.state {
        FaultState::Studying => Waves::new().into_any_element(),
        FaultState::Fixed => Dot::new(Tone::Good).into_any_element(),
        FaultState::Ignored => Dot::new(Tone::Plain).hollow().into_any_element(),
        _ if Group::of(fault) == Group::Cured => Dot::new(Tone::Signal).into_any_element(),
        _ if fault.last.crash => Dot::new(Tone::Bad).into_any_element(),
        _ => Dot::new(Tone::Plain).hollow().into_any_element(),
    }
}

fn is_wide(window: &Window) -> bool {
    f32::from(window.viewport_size().width) - size::SIDEBAR - 2. * size::PAGE_MARGIN >= NARROW
}

/// What Claude does for the errors, under the title of the page.
fn about(watch: Watch) -> String {
    match watch {
        Watch::Off => "Ce que l’app a raté sur cette machine. Rien ne sort d’ici.".into(),
        Watch::Paused => "En pause. Claude n’étudie plus les nouvelles erreurs.".into(),
        Watch::Opening => "L’app ouvre le dossier du code. Les études commencent ensuite.".into(),
        Watch::Full(count) => {
            format!(
                "Claude a fini ses {} de l’heure. Les autres erreurs attendent.",
                words::count(count as usize, "étude")
            )
        }
        Watch::On => {
            "Claude classe chaque erreur, puis propose une correction pour celles de l’app. Rien ne change sans ton accord."
                .into()
        }
    }
}

impl FaultsPage {
    pub(super) fn page(&mut self, window: &Window, cx: &mut Context<Self>) -> Div {
        let c = *cx.colors();
        let title = div()
            .child(div().type_page().child("Erreurs de l’app"))
            .child(div().mt(px(2.)).text_color(c.text_faint).child(about(self.watch)));
        div()
            .col()
            .size_full()
            .child(page_line(div().pt(px(30.)).pb(px(8.)).child(title).child(self.link(cx))).flex_none())
            .child(div().flex_1().min_h_0().child(self.body(window, cx)))
    }

    /// The session that reads the source, or the button that starts it.
    fn link(&self, cx: &mut Context<Self>) -> Div {
        let c = *cx.colors();
        let strip = div()
            .row()
            .gap(px(10.))
            .mt(px(16.))
            .min_h(px(44.))
            .pl(px(14.))
            .pr(px(8.))
            .rounded(px(size::RADIUS_CARD))
            .border_1()
            .border_color(c.line_strong);
        let Some(maintainer) = cx.replica().settings.maintainer.clone() else {
            return strip
                .py(px(10.))
                .pr(px(12.))
                .child(icon(Icon::Link).text_color(c.text_faint))
                .child(two_lines(
                    "Aucune session liée",
                    "Donne le dossier du code de l’app. Claude y cherche la cause de chaque erreur.",
                    cx,
                ))
                .child(Button::new("link", "Lier une session").primary().on_click(|_, _, cx| link::pick_source(cx)));
        };
        let resume = cx.listener(|this, _: &ClickEvent, _, cx| this.resume(cx));
        let session = maintainer.thread.filter(|thread| cx.replica().threads.contains_key(thread));
        strip
            .child(icon(Icon::Link).text_color(c.text_faint))
            .child(div().flex_none().child("Session liée"))
            .child(
                div()
                    .id("source")
                    .test_support()
                    .fill()
                    .truncate()
                    .text_color(c.text_faint)
                    .child(words::path(&maintainer.source)),
            )
            .when(self.watch == Watch::Paused, |el| {
                el.child(Button::new("resume", "Reprendre").small().on_click(resume))
            })
            .children(session.map(|thread| {
                Button::new("session", "Ouvrir la session").small().quiet().on_click(go(Target::Thread(thread)))
            }))
            .child(
                Button::new("unlink", "Délier")
                    .small()
                    .quiet()
                    .tip("La liste reste. Claude arrête d’étudier les erreurs.")
                    .on_click(|_, _, cx| cx.command(Command::UnlinkMaintainer)),
            )
    }

    fn body(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        if !self.entries.is_empty() {
            let wide = is_wide(window);
            let item = cx.processor(move |this: &mut Self, at: usize, _, cx| this.entry(at, wide, cx));
            return div()
                .id("fault-list")
                .test_support()
                .role(Role::List)
                .aria_label("Les erreurs, de la plus grave à la moins grave")
                .size_full()
                .child(list(self.list.clone(), item).size_full().pb(px(32.)))
                .into_any_element();
        }
        if !self.settled {
            return div().into_any_element();
        }
        let detail = match self.watch {
            Watch::Off => "La fenêtre, le moteur et le lien avec Claude vont bien. La prochaine erreur arrive ici.",
            _ => {
                "La fenêtre, le moteur et le lien avec Claude vont bien. Claude étudie la prochaine erreur dès qu’elle arrive."
            }
        };
        div()
            .id("no-fault")
            .test_support()
            .size_full()
            .child(Empty::new(Icon::Check, "Aucune erreur", detail))
            .into_any_element()
    }

    fn entry(&mut self, at: usize, wide: bool, cx: &mut Context<Self>) -> AnyElement {
        match self.entries.get(at).cloned() {
            Some(Entry::Group { group, count, is_first }) => self.head(group, count, is_first, wide, cx),
            Some(Entry::Fault { id, is_last }) => self.row(&id, is_last, wide, cx),
            None => div().into_any_element(),
        }
    }

    fn head(&self, group: Group, count: usize, is_first: bool, wide: bool, cx: &mut Context<Self>) -> AnyElement {
        let c = *cx.colors();
        let column = |width: f32, name: &'static str| div().w(px(width)).flex_none().type_small().child(name);
        let title = div()
            .row()
            .gap(px(6.))
            .child(div().strong().text_color(c.text).child(group.name()))
            .child(div().when(group == Group::Cured, |el| el.text_color(c.signal_text)).child(count.to_string()));
        let unfolded = self.unfolded.contains(&group);
        let title = if group.folds() {
            let toggle = cx.listener(move |this, _: &ClickEvent, _, cx| {
                if unfolded {
                    this.unfolded.retain(|open| *open != group);
                } else {
                    this.unfolded.push(group);
                }
                this.refresh(cx);
            });
            let chevron = if unfolded { Icon::ChevronDown } else { Icon::ChevronRight };
            title
                .id(if group == Group::Fixed { "fixed-group" } else { "ignored" })
                .test_support()
                .role(Role::Button)
                .aria_label(format!("{}, {count}", group.name()))
                .aria_expanded(unfolded)
                .tab_index(0)
                .cursor_pointer()
                .border_b_1()
                .border_color(c.line.opacity(0.))
                .focus_visible(move |s| s.border_color(c.link))
                .child(icon(chevron).size(px(12.)))
                .on_click(toggle)
                .into_any_element()
        } else {
            title.into_any_element()
        };
        let head = div()
            .flex()
            .items_end()
            .h(px(if is_first { 38. } else { 60. }))
            .pb(px(7.))
            .when(!group.folds() || unfolded, |el| el.border_b_1())
            .border_color(c.line)
            .text_color(c.text_faint)
            .child(div().w(px(DOT)).flex_none())
            .child(div().fill().flex().child(title))
            .when(is_first, |el| {
                el.child(column(COUNT, "Nombre"))
                    .child(column(LAST, "Dernière fois"))
                    .when(wide, |el| el.child(column(VERSION, "Version")))
                    .child(column(STATE, "État"))
                    .child(div().w(px(ACTION)).flex_none())
            });
        page_line(head).into_any_element()
    }

    /// What the user can do from the list. The page has one main action: the first correction.
    fn action(&self, fault: &Fault, cx: &mut Context<Self>) -> Option<Button> {
        let id = fault.id.clone();
        let key = SharedString::from(format!("act-{id}"));
        Some(match Group::of(fault) {
            Group::Cured => {
                let first = self.ids().first() == Some(&id) && self.watch != Watch::Off;
                let read = cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    this.select(Some(id.clone()), cx);
                });
                let button = Button::new(key, "Relire").small().tip("Lire la correction avant de l’accepter");
                (if first { button.primary() } else { button }).on_click(read)
            }
            Group::App if fault.state == FaultState::Fixing => {
                let thread = fault.thread.clone().filter(|thread| cx.replica().threads.contains_key(thread))?;
                let open = go(Target::Thread(thread));
                Button::new(key, "Ouvrir le fil").small().on_click(move |event, window, cx| {
                    cx.stop_propagation();
                    open(event, window, cx);
                })
            }
            Group::App | Group::Unsorted if fault.state != FaultState::Studying && self.watch.can_study() => {
                let study = cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    this.study(&id, cx);
                });
                Button::new(key, "Étudier").small().tip("Claude lit le code et cherche la cause").on_click(study)
            }
            _ => return None,
        })
    }

    fn row(&self, id: &FaultId, is_last: bool, wide: bool, cx: &mut Context<Self>) -> AnyElement {
        let c = *cx.colors();
        let Some(fault) = cx.replica().faults.get(id).cloned() else { return div().into_any_element() };
        let last = &fault.last;
        let (title, _) = facts::headline(&last.message);
        let (state, waits) = (facts::state(&fault), Group::of(&fault) == Group::Cured);
        let on = self.picked.as_ref() == Some(id);
        let ago = words::ago(cx.now(), last.at, cx.zone());
        let (version, commit) = facts::build(&last.build);
        let name = words::join([title.into(), facts::times(fault.count), ago.clone(), state.to_string()]);
        let about = words::join([last.code.clone(), facts::process(last.process).into(), facts::place(last)]);
        let open = {
            let id = id.clone();
            cx.listener(move |this, _: &ClickEvent, _, cx| this.select(Some(id.clone()), cx))
        };
        let row = div()
            .id(SharedString::from(format!("fault-{id}")))
            .test_support()
            .role(Role::ListItem)
            .aria_label(name)
            .aria_selected(on)
            .row()
            .h(px(ROW))
            .border_b_1()
            .border_color(if is_last { c.line.opacity(0.) } else { c.line })
            .when(on, |el| el.bg(c.active))
            .when(!on, |el| el.hover(move |s| s.bg(c.hover.opacity(0.5))))
            .when(!fault.state.is_open(), |el| el.text_color(c.text_soft))
            .cursor_pointer()
            .child(div().w(px(DOT)).flex_none().pl(px(14.)).child(mark(&fault)))
            .child(
                div()
                    .fill()
                    .pr(px(16.))
                    .child(
                        div()
                            .row()
                            .gap(px(8.))
                            .child(div().min_w_0().truncate().child(SharedString::from(title.to_string())))
                            .when(fault.is_new() && fault.state.is_open(), |el| el.child(new_tag())),
                    )
                    .child(small(about, cx)),
            )
            .child(div().w(px(COUNT)).flex_none().child(facts::times(fault.count)))
            .child(div().w(px(LAST)).flex_none().text_color(c.text_soft).child(ago))
            .when(wide, |el| {
                el.child(
                    div()
                        .w(px(VERSION))
                        .flex_none()
                        .pr(px(12.))
                        .child(div().truncate().text_color(c.text_soft).child(SharedString::from(version.to_string())))
                        .children(commit.map(|commit| small(commit.to_string(), cx))),
                )
            })
            .child(
                div()
                    .w(px(STATE))
                    .flex_none()
                    .pr(px(12.))
                    .text_color(if waits { c.text } else { c.text_soft })
                    .truncate()
                    .child(state),
            )
            .child(div().w(px(ACTION)).flex_none().row().justify_end().pr(px(12.)).children(self.action(&fault, cx)))
            .on_click(open);
        page_line(row).into_any_element()
    }
}

/// No build before the last one showed this error, so the last change of the code made it.
fn new_tag() -> impl IntoElement {
    div().flex_none().child(Tag::new("Nouvelle").tone(Tone::Signal))
}
