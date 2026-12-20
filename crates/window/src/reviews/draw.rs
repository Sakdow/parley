use super::{Line, Pasted, ReviewsPage, Step, say};
use crate::{
    client::Ask as _,
    go::{Section, Target, go},
    panel::pull::lines,
    words,
};
use gpui_kit::accesskit::Role;
use protocol::{Pull, PullId, replica::PullGroup};
use ui::prelude::*;

const ROW: f32 = 54.;
const DOT: f32 = 40.;
const SIZE: f32 = 132.;
const AGE: f32 = 100.;
const STATE: f32 = 200.;
const ACTION: f32 = 90.;
/// Under this width the age leaves its place to the title.
const NARROW: f32 = 820.;
/// With more repositories, or longer names, a menu takes the place of the segments.
const SEGMENTS: usize = 6;
const SEGMENTS_TEXT: usize = 72;

fn name(group: PullGroup) -> &'static str {
    match group {
        PullGroup::ToRead => "Messages à relire",
        PullGroup::NotReviewed => "Pas encore relues",
        PullGroup::Mine => "Tes PR",
        PullGroup::Sent => "Envoyées",
    }
}

fn action(group: PullGroup) -> (&'static str, &'static str) {
    match group {
        PullGroup::ToRead => ("Relire", "Lire les messages de Claude, puis les envoyer"),
        PullGroup::NotReviewed => ("Lancer", "Choisir ce que Claude doit prouver"),
        PullGroup::Mine => ("Traiter", "Ouvrir un fil où Claude traite les remarques et le conflit"),
        PullGroup::Sent => ("Ouvrir", "Revoir la PR et sa review"),
    }
}

impl ReviewsPage {
    pub(super) fn page(&mut self, cx: &mut Context<Self>) -> Stateful<Div> {
        let c = *cx.colors();
        let has_token = cx.replica().settings.forge.has_token;
        let title = div().fill().child(div().type_page().child("Reviews")).child(
            div()
                .mt(px(2.))
                .truncate()
                .text_color(c.text_faint)
                .child("Les PR à relire et les tiennes, dans tous tes repos"),
        );
        let search = Field::new(&self.search, "Chercher une PR ou coller un lien Gitea").icon(Icon::Search);
        div()
            .id("reviews")
            .role(Role::Main)
            .aria_label("Reviews")
            .capture_key_down(cx.listener(Self::key_down))
            .col()
            .size_full()
            .child(
                page_column()
                    .flex_none()
                    .pt(px(30.))
                    .child(
                        div()
                            .flex()
                            .items_end()
                            .gap(px(16.))
                            .child(title)
                            .child(div().w(px(320.)).flex_none().child(search)),
                    )
                    .children((self.repos.len() > 1).then(|| div().mt(px(16.)).child(self.repo_filter(cx))))
                    .when(self.settled && !has_token, |el| el.child(no_token(cx))),
            )
            .child(div().flex_1().min_h_0().child(self.body(has_token, cx)))
    }

    fn body(&mut self, has_token: bool, cx: &mut Context<Self>) -> AnyElement {
        if let Some(pasted) = self.pasted.clone() {
            return page_column().pt(px(20.)).child(self.pasted_row(&pasted, cx)).into_any_element();
        }
        if !self.lines.is_empty() {
            let item = cx.processor(|this: &mut Self, index: usize, window, cx| this.line(index, window, cx));
            return div()
                .id("pulls")
                .test_support()
                .role(Role::List)
                .aria_label("Les PR")
                .size_full()
                .child(list(self.list.clone(), item).size_full().pb(px(32.)))
                .into_any_element();
        }
        if !self.settled {
            return div().into_any_element();
        }
        let text = self.search.read(cx).value();
        if text.trim().is_empty() && self.repo.is_none() {
            if !has_token {
                return div().into_any_element();
            }
            let detail = "Une PR arrive ici quand on te demande une review, ou quand tu l’ouvres. Tu peux aussi coller son lien.";
            return Empty::new(Icon::Pull, "Aucune PR pour l’instant", detail).into_any_element();
        }
        let clear = cx.listener(|this, _: &ClickEvent, window, cx| {
            this.search.update(cx, |search, cx| search.set_value("", window, cx));
            this.filter(None, cx);
            this.search.focus_handle(cx).focus(window, cx);
        });
        let detail = match &self.repo {
            Some(repo) => format!("Rien ne correspond à « {} » dans {}.", text.trim(), say::repo_name(repo)),
            None => format!("Rien ne correspond à « {} ».", text.trim()),
        };
        Empty::new(Icon::Search, "Aucune PR trouvée", detail)
            .child(Button::new("show-all", "Tout montrer").on_click(clear))
            .into_any_element()
    }

    fn repo_filter(&self, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.weak_entity();
        let filter = move |repo: Option<String>, cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.filter(repo, cx));
        };
        let text: usize = self.repos.iter().map(|(slug, _)| say::repo_name(slug).len() + 2).sum();
        if self.repos.len() <= SEGMENTS && text <= SEGMENTS_TEXT {
            let slugs: Vec<_> = self.repos.iter().map(|(slug, _)| slug.clone()).collect();
            let current = slugs.iter().position(|slug| Some(slug) == self.repo.as_ref()).map_or(0, |at| at + 1);
            let all = Segmented::new("repo", current).option("Tous");
            let choice = slugs.iter().fold(all, |all, slug| all.option(say::repo_name(slug).to_string()));
            let pick = move |index: usize, _: &mut Window, cx: &mut App| {
                filter(index.checked_sub(1).and_then(|at| slugs.get(at).cloned()), cx);
            };
            return div().flex().child(choice.on_pick(pick)).into_any_element();
        }
        let label = self.repo.as_ref().map_or("Tous les repos".to_string(), |slug| say::repo_name(slug).to_string());
        let toggle = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.choosing = !this.choosing;
            cx.notify();
        });
        let menu = self.choosing.then(|| {
            let pick = |repo: Option<String>| {
                let filter = filter.clone();
                move |_: &ClickEvent, _: &mut Window, cx: &mut App| filter(repo.clone(), cx)
            };
            let menu = Menu::new("repos").width(280.).item("Tous les repos", pick(None)).checked(self.repo.is_none());
            let menu = self.repos.iter().fold(menu, |menu, (slug, count)| {
                menu.item(say::repo_name(slug).to_string(), pick(Some(slug.clone())))
                    .detail(format!("{count} PR"))
                    .checked(self.repo.as_ref() == Some(slug))
            });
            let this = cx.weak_entity();
            floating(Place::Below, menu, move |_, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.choosing = false;
                    cx.notify();
                });
            })
        });
        let button =
            Button::new("choose-repo", label).after(Icon::ChevronDown).selected(self.choosing).on_click(toggle);
        div().flex().child(div().relative().child(button).children(menu)).into_any_element()
    }

    /// The pull request of a link that is not in the list.
    fn pasted_row(&self, pasted: &Pasted, cx: &mut Context<Self>) -> AnyElement {
        let c = *cx.colors();
        let (number, repo) = (pasted.number, say::repo_name(&pasted.slug));
        let (title, detail) = match &pasted.step {
            Step::Offered => (
                format!("La PR #{number} de {repo} n’est pas dans ta liste"),
                "Elle y entre, puis s’ouvre. Aucune review ne part toute seule.".to_string(),
            ),
            Step::Asked => (format!("Recherche de la PR #{number} de {repo}"), pasted.slug.clone()),
            Step::Failed(reason) => (format!("La PR #{number} de {repo} n’est pas arrivée"), reason.clone()),
        };
        let is_asked = pasted.step == Step::Asked;
        let label = if matches!(pasted.step, Step::Failed(_)) { "Réessayer" } else { "Suivre" };
        div()
            .id("pasted")
            .test_support()
            .role(Role::Status)
            .aria_label(format!("{title}. {detail}"))
            .row()
            .gap(px(12.))
            .min_h(px(64.))
            .pl(px(14.))
            .pr(px(12.))
            .border_1()
            .border_color(c.line_strong)
            .rounded(px(size::RADIUS_CARD))
            .bg(c.raised)
            .child(if is_asked {
                Waves::new().into_any_element()
            } else {
                icon(Icon::Pull).text_color(c.text_faint).into_any_element()
            })
            .child(two_lines(title, detail, cx))
            .when(!is_asked, |el| {
                let follow = cx.listener(|this, _: &ClickEvent, _, cx| this.follow(cx));
                el.child(Button::new("watch", label).primary().key("Entrée").on_click(follow))
            })
            .into_any_element()
    }

    fn line(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match self.lines.get(index).cloned() {
            Some(Line::Group { group, count, is_first }) => group_head(group, count, is_first, is_wide(window), cx),
            Some(Line::Pull { pull, group, is_last }) => self.pull(&pull, group, is_last, window, cx),
            None => div().into_any_element(),
        }
    }

    fn pull(
        &self,
        id: &PullId,
        group: PullGroup,
        is_last: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let c = *cx.colors();
        let replica = cx.replica();
        let Some(pull) = replica.pulls.get(id) else { return div().into_any_element() };
        let state = say::state(pull, Self::ready(id, cx), cx.now());
        let joined = pull.review.joined.as_ref().and_then(|thread| replica.threads.get(thread));
        let joined = joined.map(|thread| format!("jointe à « {} »", thread.title));
        // The page has one main action: the first review that waits.
        let is_main = group == PullGroup::ToRead && self.pulls().next() == Some(id);
        let on = self.picked.as_ref() == Some(id);
        let about = format!("{}, {} #{}, {}", pull.title, say::repo_name(&pull.slug), pull.number, state.text);
        let (label, help) = action(group);
        let button = {
            let pull = id.clone();
            let button = Button::new(SharedString::from(format!("act-{id}")), label)
                .small()
                .tip(help)
                .on_click(move |_, window, cx| Self::act(&pull, group, window, cx));
            if is_main { button.primary() } else { button }
        };
        let mark = match (state.runs, state.waits) {
            (true, _) => Waves::new().into_any_element(),
            (false, true) => Dot::new(Tone::Signal).into_any_element(),
            (false, false) => Dot::new(Tone::Plain).hollow().into_any_element(),
        };
        let age = is_wide(window).then(|| say::age(cx.now(), pull.created_at));
        let row = div()
            .id(SharedString::from(format!("pull-{id}")))
            .test_support()
            .role(Role::ListItem)
            .aria_label(about)
            .aria_selected(on)
            .row()
            .h(px(ROW))
            .border_b_1()
            .border_color(if is_last { c.line.opacity(0.) } else { c.line })
            .when(on, |el| el.bg(c.active))
            .when(!on, |el| el.hover(move |s| s.bg(c.hover.opacity(0.5))))
            .cursor_pointer()
            .child(div().w(px(DOT)).flex_none().pl(px(14.)).child(mark))
            .child(two_lines(pull.title.clone(), where_from(pull), cx).pr(px(16.)))
            .child(
                div()
                    .w(px(SIZE))
                    .flex_none()
                    .child(lines(pull.added, pull.removed, cx).type_body())
                    .child(small(words::count(pull.files as usize, "fichier"), cx)),
            )
            .children(age.map(|age| div().w(px(AGE)).flex_none().text_color(c.text_soft).child(age)))
            .child(
                div()
                    .w(px(STATE))
                    .flex_none()
                    .pr(px(12.))
                    .text_color(if state.waits { c.text } else { c.text_soft })
                    .child(div().truncate().child(state.text))
                    .children(joined.map(|joined| small(joined, cx))),
            )
            .child(div().w(px(ACTION)).flex_none().row().justify_end().pr(px(12.)).child(button))
            .on_click(go(Target::Review(id.clone())));
        page_line(row).into_any_element()
    }
}

fn is_wide(window: &Window) -> bool {
    f32::from(window.viewport_size().width) - size::SIDEBAR - 2. * size::PAGE_MARGIN >= NARROW
}

/// Where the pull request is, and who wrote it. The mark gives each repository its hue.
fn where_from(pull: &Pull) -> Div {
    let repo = say::repo_name(&pull.slug);
    let place = format!("{repo} #{}", pull.number);
    let text = if pull.mine { place } else { words::join([place, pull.author.clone()]) };
    div().row().gap(px(6.)).child(RepoMark::new(repo.to_string()).size(14.)).child(text)
}

fn small(text: impl Into<SharedString>, cx: &App) -> Div {
    div().type_small().truncate().text_color(cx.colors().text_faint).child(text.into())
}

fn group_head(group: PullGroup, count: usize, is_first: bool, shows_age: bool, cx: &App) -> AnyElement {
    let c = *cx.colors();
    let waits = group == PullGroup::ToRead;
    let column =
        |width: f32, name: &'static str| div().row().h(px(20.)).w(px(width)).flex_none().type_small().child(name);
    let name = div()
        .fill()
        .row()
        .gap(px(6.))
        .child(div().strong().text_color(c.text).child(name(group)))
        .child(div().when(waits, |el| el.text_color(c.signal_text)).child(count.to_string()));
    let head = div()
        .flex()
        .items_end()
        .h(px(52.))
        .mb(px(2.))
        .pb(px(7.))
        .border_b_1()
        .border_color(c.line)
        .text_color(c.text_faint)
        .child(div().w(px(DOT)).flex_none())
        .child(name)
        .when(is_first, |el| {
            el.child(column(SIZE, "Taille"))
                .when(shows_age, |el| el.child(column(AGE, "Ouverte")))
                .child(column(STATE, "État"))
                .child(div().w(px(ACTION)).flex_none())
        });
    page_line(head).into_any_element()
}

fn no_token(cx: &App) -> impl IntoElement + use<> {
    let c = *cx.colors();
    div()
        .id("no-token")
        .test_support()
        .role(Role::Link)
        .aria_label("Ajouter le jeton Gitea dans les réglages")
        .tab_index(0)
        .row()
        .gap(px(8.))
        .mt(px(16.))
        .h(px(40.))
        .px(px(12.))
        .rounded(px(size::RADIUS))
        .border_1()
        .border_color(c.line_strong)
        .cursor_pointer()
        .hover(move |s| s.bg(c.hover))
        .focus_visible(move |s| s.border_color(c.link))
        .child(Dot::new(Tone::Signal))
        .child(div().fill().truncate().child("Il manque le jeton de Gitea. Sans lui, aucune PR n’arrive ici."))
        .child(div().flex_none().text_color(c.text_soft).child("Ouvrir les réglages"))
        .child(icon(Icon::ChevronRight).size(px(13.)).text_color(c.text_faint))
        .on_click(go(Target::Settings(Section::Reviews)))
}
