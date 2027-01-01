//! The drawings of points: the owl, the gauges of the limits, and the scenes of the banners.

use ui::{
    pixel::{Drain, DrainFacts, Gauge, GaugeFacts, Limit, NightSea, owl::Calm},
    prelude::*,
};

fn gauge(id: &'static str, width: usize, used: f32, limit: Limit) -> Points<Gauge> {
    Points::new(id, GaugeFacts { width, used, is_high: used >= 0.75, limit })
}

fn line() -> Div {
    div().row().flex_wrap().gap(px(24.))
}

pub fn page(cx: &App) -> impl IntoElement {
    let moods = line()
        .items_end()
        .child(Points::<Calm>::new("calm", ()))
        .child(Mark::new(48.).mood(Mood::Talks))
        .child(Mark::new(48.).mood(Mood::Sleeps))
        .child(Mark::new(48.).alone(true))
        .child(Waves::new().size(20.))
        .child(Waves::new().size(20.).held(true));
    let small = line()
        .child(gauge("open", 48, 0.34, Limit::Open))
        .child(gauge("high", 48, 0.82, Limit::Open))
        .child(gauge("waits", 48, 1., Limit::Waits(0.4)))
        .child(gauge("paid", 48, 1., Limit::Paid));
    let large = line()
        .child(gauge("large-open", 288, 0.34, Limit::Open))
        .child(gauge("large-high", 288, 0.82, Limit::Open))
        .child(gauge("large-waits", 288, 1., Limit::Waits(0.4)))
        .child(gauge("large-paid", 288, 1., Limit::Paid));
    let seas = line()
        .child(Points::<NightSea>::new("sea-waits", Limit::Waits(0.4)))
        .child(Points::<NightSea>::new("sea-paid", Limit::Paid));
    let undo = Points::<Drain>::new("drain", DrainFacts { width: 288, seconds: 6., color: None });
    let cards = Scene::ALL
        .map(|scene| {
            let sign = Sign { scene: Some(scene), ..Sign::of("Atlas") };
            BannerCard::new(("scene", scene as usize), scene.name(), sign)
                .picked(scene == Scene::Planet)
                .on_click(|_, _, _| {})
                .into_any_element()
        })
        .into_iter()
        .chain([banner_add("own", |_, _, _| {}, cx)])
        .collect::<Vec<_>>();
    let cards = div().w(px(560.)).child(banner_cards(cards));
    div().col().gap(px(24.)).child(moods).child(small).child(large).child(seas).child(undo).child(cards)
}

/// The limits in the top bar in their states, then what their panel and a stopped turn say.
pub fn limits(cx: &App) -> impl IntoElement {
    let facts = |width, used: f32, limit| GaugeFacts { width, used, is_high: used >= 0.75, limit };
    let marks = [
        (0.34, Limit::Open, "34%", None),
        (0.86, Limit::Open, "86%", None),
        (1., Limit::Waits(0.4), "Back at 16:20", None),
        (1., Limit::Spends(1240), "€12.40", Some(1240)),
        (0., Limit::Open, "Limit reset", None),
    ];
    let marks = marks.map(|(used, limit, text, paid)| {
        let mark = LimitMark::new("5h", facts(48, used, limit), text).coin(paid).news(text == "Limit reset");
        limit_marks(format!("5 hours {text}"), vec![mark], cx)
    });
    let panel = limits_body()
        .w(px(LIMIT_WIDE as f32))
        .child(limit_scene(Limit::Waits(0.4), "Claude is back at 16:20", "The 5-hour limit is reached.", cx))
        .child(limit_gauge("5 hours", facts(LIMIT_WIDE, 1., Limit::Waits(0.4)), "1h 12m left", "Resets at 16:20", cx))
        .child(limit_gauge("Week", facts(LIMIT_WIDE, 0.34, Limit::Open), "34%", "Resets on Monday", cx))
        .child(credit_line("Credits", "€12.40", Some(12.4), false, "€100 for this month", cx));
    let stop = Button::new("gallery-stop-waiting", "Stop waiting").small().quiet();
    let go_on = Button::new("gallery-go-on", "Continue").small();
    let held = limit_note(("gallery-held", 0), "Claude goes on at 16:20", true, vec![stop.into_any_element()], cx);
    let ended =
        limit_note(("gallery-ended", 0), "The 5-hour limit is reached", false, vec![go_on.into_any_element()], cx);
    div()
        .col()
        .gap(px(24.))
        .child(line().children(marks))
        .child(panel)
        .child(div().col().w(px(560.)).child(held).child(ended))
}
