//! One diagram in the whole panel. It has no chip: the user comes from a text and goes back to it.

use super::{Key, Panel};
use crate::go::TogglePanel;
use ui::{DiagramView, prelude::*};

pub(super) struct Opened {
    view: Entity<DiagramView>,
    /// The panel was hidden, so it hides again when the user leaves the diagram.
    alone: bool,
}

impl Panel {
    pub(super) fn show_diagram(
        &mut self,
        text: SharedString,
        shown: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let was_open = matches!(self.open, Some(Key::Diagram(_)));
        let alone = !shown || was_open && self.diagram.as_ref().is_some_and(|opened| opened.alone);
        self.diagram = Some(Opened { view: DiagramView::new(text.clone(), cx), alone });
        self.select(Key::Diagram(text), window, cx);
    }

    /// The history of the panel can come back to a diagram that another one replaced.
    pub(super) fn make_diagram(&mut self, text: &SharedString, cx: &mut Context<Self>) {
        if self.diagram.as_ref().is_none_or(|opened| opened.view.read(cx).text() != text) {
            self.diagram = Some(Opened { view: DiagramView::new(text.clone(), cx), alone: false });
        }
    }

    pub(super) fn diagram_view(&self) -> Option<Entity<DiagramView>> {
        self.diagram.as_ref().map(|opened| opened.view.clone())
    }

    /// Escape goes back to what the panel showed before the diagram. It says `false` if there is no diagram.
    pub(super) fn leave_diagram(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !matches!(self.open, Some(Key::Diagram(_))) {
            return false;
        }
        let alone = self.diagram.take().is_some_and(|opened| opened.alone);
        self.trail.retain(|seen| !matches!(seen, Key::Diagram(_)));
        self.at = self.trail.len().saturating_sub(1);
        self.open = self.trail.last().cloned();
        if let Some(key) = self.open.clone() {
            self.make(&key, window, cx);
        }
        if alone {
            window.dispatch_action(Box::new(TogglePanel), cx);
        } else {
            self.focus_handle(cx).focus(window, cx);
        }
        cx.notify();
        true
    }

    pub(super) fn diagram_actions(&self, cx: &App) -> Vec<AnyElement> {
        let Some(view) = self.diagram_view() else { return Vec::new() };
        let (text, as_source) = (view.read(cx).text().clone(), view.read(cx).is_source());
        let turn = move |index: usize, _: &mut Window, cx: &mut App| {
            view.update(cx, |view, cx| view.show_source(index == 1, cx));
        };
        vec![
            Segmented::new("diagram-side", usize::from(as_source))
                .option("Diagram")
                .option("Source")
                .on_pick(turn)
                .into_any_element(),
            CopyButton::new("copy-diagram", text, "Copy source").into_any_element(),
        ]
    }
}
