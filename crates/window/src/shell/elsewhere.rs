//! The page of a window while another build of the app has the data. One build works on the threads at a time.

use crate::client::{Ask as _, Connection};
use ui::prelude::*;

/// The other build, as the user knows it.
pub fn other_name(other: Edition, cx: &App) -> String {
    match other == Edition::of(cx) {
        true => format!("Une autre version de {}", other.product()),
        false => other.product(),
    }
}

/// Covers the page while the engine of another build has the data.
pub fn cover(cx: &App) -> Option<AnyElement> {
    let (other, waits) = match cx.client().read(cx).connection {
        Connection::Handover(other) => (other, true),
        Connection::Elsewhere(other) => (other, false),
        Connection::Starting | Connection::Ready | Connection::Lost => return None,
    };
    let c = *cx.colors();
    let name = other_name(other, cx);
    let (sign, title, detail) = match waits {
        true => (
            Waves::new().size(28.).into_any_element(),
            format!("{name} finit son travail en cours"),
            "Cette fenêtre prend la main juste après.".to_string(),
        ),
        false => (
            Mark::new(40.).edition(other).into_any_element(),
            format!("{name} utilise tes données"),
            format!(
                "Une seule version de l’app travaille à la fois sur tes fils. Si tu reprends la main, {name} finit \
                 d’abord son travail en cours."
            ),
        ),
    };
    let take = Button::new("claim", "Reprendre ici").primary().on_click(|_, _, cx| cx.client().read(cx).claim());
    let page = div()
        .id("elsewhere")
        .test_support()
        .role(accesskit::Role::Status)
        .aria_label(title.clone())
        .absolute()
        .top(px(size::TOP_BAR))
        .left_0()
        .right_0()
        .bottom_0()
        .occlude()
        .col()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .p(px(32.))
        .bg(c.window)
        .text_center()
        .child(div().mb(px(10.)).child(sign))
        .child(div().type_title().strong().child(title))
        .child(div().max_w(px(400.)).text_color(c.text_faint).child(detail))
        .when(!waits, |el| el.child(div().mt(px(14.)).child(take)));
    Some(page.into_any_element())
}
