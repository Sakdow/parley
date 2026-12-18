//! Shows all the components of the design system. `--image <file>` draws the page without a window.

extern crate gpui_kit as gpui;

use anyhow::Result;
use gpui_kit::component::input::{InputState, TextareaState};
use std::path::PathBuf;
use ui::{
    code::{self, LineKind},
    prelude::*,
};

const SOURCE: &str = "import { Client } from 'pg';\n\n// The whole text of each page.\nexport async function fetchPages(client: Client, ids: string[]): Promise<Map<string, string>> {\n  if (ids.length === 0) return new Map();\n}";

struct Gallery {
    look: Look,
    segment: usize,
    switch: bool,
    tab: usize,
    menu: bool,
    field: Entity<InputState>,
    area: Entity<TextareaState>,
}

impl Gallery {
    fn new(look: Look, window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self {
            look,
            segment: 0,
            switch: true,
            tab: 1,
            menu: true,
            field: cx.new(|cx| InputState::new(window, cx).placeholder("Aller à un fichier")),
            area: cx
                .new(|cx| TextareaState::new(window, cx).placeholder("Demander, / pour un skill, @ pour un fichier")),
        })
    }

    fn part(title: &'static str, content: impl IntoElement, cx: &App) -> Div {
        div()
            .col()
            .gap(px(12.))
            .py(px(18.))
            .border_b_1()
            .border_color(cx.colors().line)
            .child(div().type_small().text_color(cx.colors().text_faint).child(title))
            .child(content)
    }

    /// The mark at the sizes of the app, the name beside it and under it, and the waits.
    fn brand() -> Div {
        let marks = Self::line()
            .gap(px(18.))
            .items_end()
            .children([14., 18., 32., 56., 96.].map(Mark::new))
            .child(Mark::new(56.).edition(Edition::Dev));
        let names = Self::line()
            .gap(px(40.))
            .items_end()
            .child(Wordmark::new(40.))
            .child(Wordmark::new(72.).stacked())
            .child(Wordmark::new(40.).edition(Edition::Dev));
        let waits = Self::line().gap(px(18.)).children([14., 20., 32., 56.].map(|size| Waves::new().size(size)));
        div().col().gap(px(24.)).child(marks).child(names).child(waits)
    }

    /// The model of a page that the user reads: the head with its actions, the text, and the facts on the right.
    fn page(cx: &App) -> Div {
        let state = div().row().gap(px(7.)).child(Dot::new(Tone::Signal)).child("Correction sûre");
        let place = page_link("page-link", "crates/engine/src/lanes.rs:212", cx).type_code();
        let title = div()
            .col()
            .child(div().type_page().child("The size of a turn is not known"))
            .child(div().mt(px(4.)).text_color(cx.colors().text_soft).child("ambiguous argument 'HEAD'"))
            .child(page_marks().child(state).child(place));
        let actions =
            [Button::new("page-ignore", "Ignorer"), Button::new("page-fix", "Corriger dans un fil").primary()];
        let text = div()
            .col()
            .child(page_section("Correction proposée", cx))
            .child("Comparer avec l’arbre vide quand le repo n’a aucun commit.");
        let facts = div()
            .col()
            .gap(px(6.))
            .child(page_section("Faits", cx).mb(px(6.)))
            .child(fact("Nombre", "14 fois", cx))
            .child(fact("Partie", "Moteur", cx))
            .child(fact_group("Opérations en cours", cx).child(div().type_code().child("git.diff")));
        div().col().gap(px(28.)).child(page_title(title, actions)).child(page_body(text, facts))
    }

    fn line() -> Div {
        div().row().flex_wrap().gap(px(10.))
    }

    fn palette(cx: &App) -> Div {
        let c = cx.colors();
        let colors = [
            ("window", c.window),
            ("pane", c.pane),
            ("raised", c.raised),
            ("hover", c.hover),
            ("active", c.active),
            ("line", c.line),
            ("line strong", c.line_strong),
            ("text", c.text),
            ("text soft", c.text_soft),
            ("text faint", c.text_faint),
            ("signal", c.signal),
            ("signal text", c.signal_text),
            ("claude", c.claude),
            ("dev build", c.dev_build),
            ("added", c.added),
            ("removed", c.removed),
            ("link", c.link),
            ("keyword", c.keyword),
            ("string", c.string),
            ("function", c.function),
            ("number", c.number),
            ("type", c.type_name),
            ("comment", c.comment),
        ];
        Self::line().children(colors.map(|(name, color)| {
            div()
                .col()
                .gap(px(4.))
                .w(px(84.))
                .child(div().h(px(34.)).rounded(px(6.)).border_1().border_color(c.line).bg(color))
                .child(div().type_small().text_color(c.text_soft).child(name))
        }))
    }
}

impl Render for Gallery {
    #[expect(clippy::too_many_lines, reason = "one block for each component")]
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = *cx.colors();
        let theme = cx.listener(|this, dark: &bool, _, cx| {
            this.look.dark = *dark;
            this.look.apply(cx);
        });
        let lines = code::highlight("typescript", SOURCE, &ui::Design::global(cx).syntax);
        let left = div()
            .col()
            .w(px(660.))
            .child(Self::part("Couleurs", Self::palette(cx), cx))
            .child(Self::part(
                "Texte",
                div()
                    .col()
                    .gap(px(4.))
                    .child(div().type_page().child("Titre de page, 22 px"))
                    .child(div().type_title().child("Titre, 14 px"))
                    .child(div().type_message().child("Message, 14 px. Le ragger déployé à 08:50 n’écrit plus la clé."))
                    .child("Interface, 13 px")
                    .child(div().type_small().text_color(c.text_faint).child("Aide, 12 px"))
                    .child(div().type_code().child("let code = 12.5; // Geist Mono != ligature")),
                cx,
            ))
            .child(Self::part(
                "Boutons",
                div()
                    .col()
                    .gap(px(10.))
                    .child(
                        Self::line()
                            .child(Button::new("b1", "Livrer").primary())
                            .child(Button::new("b2", "Lire la règle"))
                            .child(Button::new("b3", "Refuser").quiet())
                            .child(Button::new("b4", "Lancer une review").before(Icon::Goal))
                            .child(Button::new("b5", "Opus 5.5").quiet().after(Icon::ChevronDown))
                            .child(Button::new("b6", "Lancer").primary().key("Entrée")),
                    )
                    .child(
                        Self::line()
                            .child(Button::new("b7", "Petit").small())
                            .child(Button::new("b8", "En cours").busy(true))
                            .child(Button::new("b9", "Impossible").disabled(true))
                            .child(Button::icon("b10", Icon::Sidebar, "Masquer les fils"))
                            .child(Button::icon("b11", Icon::Attach, "Joindre un fichier"))
                            .child(Button::icon("b12", Icon::Panel, "Panneau").selected(true))
                            .child(Button::round("b13", Icon::ArrowUp, "Envoyer")),
                    ),
                cx,
            ))
            .child(Self::part(
                "Contrôles",
                Self::line()
                    .gap(px(18.))
                    .child(Segmented::new("seg", self.segment).option("Diff").counted("Fichier", 3).on_pick({
                        let this = cx.weak_entity();
                        move |index, _, cx| {
                            let _ = this.update(cx, |this, cx| {
                                this.segment = index;
                                cx.notify();
                            });
                        }
                    }))
                    .child(Switch::new("sw", "Notifications", self.switch).on_toggle({
                        let this = cx.weak_entity();
                        move |on, _, cx| {
                            let _ = this.update(cx, |this, cx| {
                                this.switch = on;
                                cx.notify();
                            });
                        }
                    }))
                    .child(Switch::new("sw2", "Coupé", false))
                    .child(Waves::new())
                    .children([Tone::Signal, Tone::Good, Tone::Bad, Tone::Plain, Tone::Faint].map(Dot::new))
                    .child(Dot::new(Tone::Plain).hollow())
                    .child(div().row().gap(px(6.)).child("5 h").child(Meter::new(42.).width(26.)).child("42 %"))
                    .child(key_hint("Ctrl K", cx)),
                cx,
            ))
            .child(Self::part("Marque", Self::brand(), cx))
            .child(Self::part("Icônes", Self::line().gap(px(14.)).children(Icon::ALL.iter().map(|i| icon(*i))), cx));
        let right = div()
            .col()
            .fill()
            .child(Self::part("Champs", Field::new(&self.field, "Fichier").icon(Icon::Search).key("Ctrl P"), cx))
            .child(Self::part(
                "Question et message",
                div()
                    .col()
                    .child(
                        Banner::new("banner", "Règle proposée pour nodes/Ragger")
                            .child(Button::new("no", "Refuser").quiet().small())
                            .child(Button::new("read", "Lire la règle").small()),
                    )
                    .child(
                        div()
                            .p(px(12.))
                            .bg(c.raised)
                            .border_1()
                            .border_color(c.line_strong)
                            .rounded(px(size::RADIUS_CARD))
                            .child(text_area(&self.area, "Message")),
                    ),
                cx,
            ))
            .child(Self::part(
                "Lignes",
                div()
                    .col()
                    .child(Row::new("r1").start(icon(Icon::Pull)).child("Reviews").end(div().text_color(c.signal_text).child("5")))
                    .child(Row::new("r2").start(icon(Icon::Plus)).child("Nouveau fil").end(key_hint("Ctrl N", cx)).on_click(|_, _, _| {}))
                    .child(
                        Row::new("r3")
                            .selected(true)
                            .start(Dot::new(Tone::Signal))
                            .py(px(5.))
                            .child(two_lines("Bot support, pages coupées", "custom-nodes, prêt à livrer", cx)),
                    ),
                cx,
            ))
            .child(Self::part(
                "Onglets et code",
                div()
                    .card(cx)
                    .child(
                        Tabs::new("tabs", self.tab)
                            .tab(Tab::new(Icon::Pull, "PR #7", cx.listener(|this, _, _, cx| { this.tab = 0; cx.notify() })))
                            .tab(Tab::new(Icon::Folder, "Code", cx.listener(|this, _, _, cx| { this.tab = 1; cx.notify() })).count(3))
                            .after(Button::icon("add", Icon::Plus, "Ajouter un sujet"))
                            .child(Button::new("ship", "Livrer").primary()),
                    )
                    .child(div().col().py(px(6.)).children(SOURCE.split('\n').enumerate().map(|(index, text)| {
                        let kind = [LineKind::Same, LineKind::Same, LineKind::Added, LineKind::Added, LineKind::Removed, LineKind::Same][index];
                        let number = index as u32 + 1;
                        code::line(
                            index,
                            code::Line {
                                old: (kind != LineKind::Added).then_some(number),
                                new: (kind != LineKind::Removed).then_some(number),
                                kind,
                                text: text.to_string().into(),
                                runs: lines.get(index).cloned(),
                                both: true,
                                lit: false,
                            },
                            cx,
                        )
                    }))),
                cx,
            ))
            .child(Self::part("Page", Self::page(cx), cx))
            .child(Self::part(
                "Markdown",
                markdown("md", "Le node cherche `full_text`. **Deux causes** :\n\n1. le déploiement de 08:50\n2. une clé absente\n\n```rust\nlet page = read(id)?;\n```", cx),
                cx,
            ))
            .child(Self::part(
                "Commande à copier",
                div()
                    .col()
                    .gap(px(8.))
                    .child(command_line("command", "claude update", cx))
                    .child(div().row().child(CopyButton::new("copy", "claude update", "Copier la commande").label())),
                cx,
            ))
            .child(Self::part(
                "Menu et notification",
                div()
                    .flex()
                    .flex_wrap()
                    .items_start()
                    .gap(px(16.))
                    .child(
                        Menu::new("menu")
                            .title("Permissions")
                            .item("Auto", |_, _, _| {}).detail("Demande avant une commande risquée").checked(self.menu)
                            .item("Plan", |_, _, _| {}).detail("Ne change aucun fichier")
                            .item("Copier", |_, _, _| {}).icon(Icon::Copy).key("Ctrl C").apart(),
                    )
                    .child(
                        Toast::new("toast", Tone::Signal, "PR #12 à relire", "nodes, 4 fichiers, +63 −2")
                            .child(Button::new("later", "Plus tard").quiet().small())
                            .child(Button::new("go", "Lancer une review").small()),
                    ),
                cx,
            ));
        div()
            .id("page")
            .size_full()
            .type_body()
            .bg(c.pane)
            .text_color(c.text)
            .overflow_y_scroll()
            .px(px(32.))
            .pb(px(40.))
            .child(
                div().row().justify_between().pt(px(24.)).child(div().type_page().child("Design system")).child(
                    Segmented::new("theme", usize::from(!self.look.dark))
                        .option("Sombre")
                        .option("Clair")
                        .on_pick(move |index, window, cx| theme(&(index == 0), window, cx)),
                ),
            )
            .child(div().flex().gap(px(40.)).child(left).child(right))
            .when(window.viewport_size().width < px(900.), |el| el.child("Élargir la fenêtre"))
    }
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let look = Look { dark: !args.iter().any(|arg| arg == "--light"), ..Look::default() };
    if let Some(at) = args.iter().position(|arg| arg == "--image") {
        let path = args.get(at + 1).map(PathBuf::from).ok_or_else(|| anyhow::anyhow!("give a file after --image"))?;
        let mut stage = stage::Stage::new(look)?;
        stage.open((1440., 1180.), |window, cx| Gallery::new(look, window, cx))?;
        return stage.save(&path);
    }
    gpui_kit::application().with_assets(ui::Assets).run(move |cx| {
        if let Err(error) = ui::init(look, cx) {
            eprintln!("{error}");
            return cx.quit();
        }
        gpui_kit::open_window(WindowOptions::default(), cx, move |window, cx| Gallery::new(look, window, cx))
            .detach_and_log_err(cx);
    });
    Ok(())
}
