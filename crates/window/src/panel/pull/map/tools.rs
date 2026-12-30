//! The controls of the map: its level, what it shows, the search, the scale, and what has no place.

use super::{MapEvent, MapView, Pick, STEP, Shown, Version, say, sight::DEPTHS};
use crate::words;
use protocol::{Change3, MapDepth, PartKind};
use ui::prelude::*;

const VERSIONS: [(Version, &str, &str); 3] = [
    (Version::Changes, "Changes", "What is new, changed or lost"),
    (Version::Before, "Before", "How the code was"),
    (Version::After, "After", "How the code is"),
];
/// A smaller surface has no room for the search and for the legend.
const NARROW: f32 = 520.;

type Press = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

impl MapView {
    fn width(&self) -> f32 {
        self.sight.page(self.low).map_or(f32::MAX, |page| page.width)
    }

    pub(super) fn tools(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let at = DEPTHS.iter().position(|(depth, _)| *depth == self.depth).unwrap_or_default();
        let depth = DEPTHS.iter().fold(Segmented::new("map-depth", at), |all, (_, name)| all.option(*name));
        let this = cx.weak_entity();
        let depth = depth.framed().on_pick(move |index, _, cx| {
            if let Some((depth, _)) = DEPTHS.get(index) {
                let _ = this.update(cx, |this, cx| this.set_depth(*depth, cx));
            }
        });
        let name = VERSIONS.iter().find(|(version, ..)| *version == self.version).map_or("", |(_, name, _)| name);
        let open = cx.listener(|this, _: &ClickEvent, window, cx| this.toggle_menu(Shown::Version, window, cx));
        let version = Button::new("map-version", name).quiet().after(Icon::ChevronDown).on_click(open);
        let menu = self.menu.is(&Shown::Version).then(|| self.over(Place::Below, self.versions(cx), cx));
        let has_find = self.width() >= NARROW;
        let mut tools = vec![depth.into_any_element(), with_menu(version, menu).into_any_element()];
        tools.extend(has_find.then(|| map_find(&self.find, window, cx).into_any_element()));
        map_tools(tools, cx).into_any_element()
    }

    fn versions(&self, cx: &mut Context<Self>) -> Menu {
        let menu = Menu::new("map-version-menu").title("Show").width(250.).keyboard(self.menu.focus());
        let menu = VERSIONS.iter().fold(menu, |menu, (version, name, detail)| {
            let pick = self.choice(cx, move |this, _, cx| this.set_version(*version, cx));
            menu.item(*name, pick).detail(*detail).checked(*version == self.version)
        });
        let verb = |shows: bool| if shows { "Hide" } else { "Show" };
        let same = self.choice(cx, |this, _, cx| {
            this.shows_same = !this.shows_same;
            this.show_again(cx);
        });
        let tests = self.choice(cx, |this, _, cx| {
            this.shows_tests = !this.shows_tests;
            this.show_again(cx);
        });
        menu.item(format!("{} what did not change", verb(self.shows_same)), same)
            .apart()
            .item(format!("{} the tests", verb(self.shows_tests)), tests)
    }

    /// Other parts are on the map now.
    fn show_again(&mut self, cx: &mut Context<Self>) {
        self.pick = super::Pick::Nothing;
        self.fit(cx);
    }

    /// Does what the user picked in a menu, then closes it.
    fn choice(
        &self,
        cx: &mut Context<Self>,
        act: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Press {
        Box::new(cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.menu.close(window, cx);
            act(this, window, cx);
            cx.notify();
        }))
    }

    fn over(&self, place: Place, menu: Menu, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.weak_entity();
        let close = move |window: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                this.menu.close(window, cx);
                cx.notify();
            });
        };
        floating(place, menu, close).into_any_element()
    }

    pub(super) fn foot(&self, cx: &mut Context<Self>) -> AnyElement {
        let zoom = self.sight.now(cx).map_or(1., |camera| camera.zoom);
        let less = Button::icon("map-less", Icon::Minus, "Zoom out")
            .small()
            .quiet()
            .key("-")
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.zoom(1. / STEP, cx)));
        let fit = Button::new("map-fit", format!("{:.0}%", zoom * 100.))
            .small()
            .quiet()
            .tip("Fit the map")
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.fit(cx)));
        let more = Button::icon("map-more", Icon::Plus, "Zoom in")
            .small()
            .quiet()
            .key("+")
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.zoom(STEP, cx)));
        let zoom = map_zoom([less.into_any_element(), fit.into_any_element(), more.into_any_element()]);
        let more = self.level().filter(|level| level.depth == MapDepth::Functions).map(|level| level.level.more);
        let has_parts = self.level().is_some_and(|level| !level.level.parts.is_empty());
        let notes = [
            say::more(more.unwrap_or_default(), self.depth),
            say::unread(&self.map.unread).filter(|_| has_parts),
            say::ignored(self.ignored.len()),
        ];
        let notes: Vec<_> = notes.into_iter().flatten().map(SharedString::from).collect();
        let has_less = !notes.is_empty() || !matches!(self.pick, Pick::Nothing);
        let has_place = self.width() >= if has_less { MAP_WIDE } else { NARROW };
        let legend = has_place.then(|| self.legend(cx)).flatten();
        let parts = [Some(zoom.into_any_element()), legend, self.aside(cx)];
        map_foot(self.low, parts.into_iter().flatten(), notes, cx).into_any_element()
    }

    /// Says what the lines mean, for the kinds that are on the map.
    fn legend(&self, cx: &App) -> Option<AnyElement> {
        let level = &self.level().filter(|_| self.version == Version::Changes)?.level;
        let has = |change: Change3| {
            level.links.iter().any(|link| link.change == change) || level.parts.iter().any(|part| part.change == change)
        };
        let is_read = level.parts.iter().any(|part| part.kind == PartKind::Repo);
        let kinds = [
            (MapInk::New, "New", has(Change3::Added)),
            (MapInk::Changed, "Changed", has(Change3::Changed)),
            (MapInk::Removed, "Removed", has(Change3::Removed) || is_read),
        ];
        let kinds: Vec<_> = kinds.into_iter().filter(|(.., has)| *has).map(|(ink, name, _)| (ink, name)).collect();
        (!kinds.is_empty()).then(|| map_legend(kinds, cx).into_any_element())
    }

    /// The changed files that have no place, in a menu that opens them.
    fn aside(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let level = self.level()?;
        let aside = self.map.aside_of(&level.level, level.depth);
        let menu = self.menu.is(&Shown::Aside).then(|| {
            let menu = Menu::new("map-aside-menu").title("Not on the map").width(280.).keyboard(self.menu.focus());
            let menu = aside.iter().fold(menu, |menu, file| {
                let path = file.path.clone();
                let open = self.choice(cx, move |_, _, cx| cx.emit(MapEvent::File(path.clone())));
                menu.item(words::file_name(&file.path).to_string(), open).detail(say::aside(file.why)).icon(Icon::File)
            });
            self.over(Place::Above, menu, cx)
        });
        let open = cx.listener(|this, _: &ClickEvent, window, cx| this.toggle_menu(Shown::Aside, window, cx));
        let text = format!("{} not on the map", words::count(aside.len(), "file"));
        let link = text_link("map-aside", text, None, cx).on_click(open);
        (!aside.is_empty()).then(|| with_menu(link, menu).into_any_element())
    }
}
