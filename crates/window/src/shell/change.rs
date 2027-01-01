//! The changes of the whole window: the owl that opens the app, a new theme and a new workspace.

use super::{Shell, Side};
use gpui_kit::Global;
use protocol::WorkspaceId;
use std::time::Duration;
use ui::{
    pixel::{Landed, Launch, SPACE_TURNS, Sheet, THEME_TURNS, space_points, spot_of, theme_points},
    prelude::*,
};

/// The places that the points need: the page beside the sidebar, and the banner of the workspace.
pub(crate) const PAGE: &str = "page";
pub(crate) const BANNER: &str = "banner";
/// The engine keeps a new theme before the windows take it. The click that asked for it is not older than this.
const PRESS: Duration = Duration::from_secs(2);

/// The app opened its first window.
struct Opened;

impl Global for Opened {}

/// The owl opens the first window of the program, and no other one.
pub(super) fn launch(cx: &mut Context<Shell>) -> Option<Entity<Launch>> {
    let is_first = cx.try_global::<Opened>().is_none();
    cx.set_global(Opened);
    if !is_first || motion::is_still(cx) {
        return None;
    }
    let launch = cx.new(|_| Launch::new());
    cx.subscribe(&launch, |this, _, _: &Landed, cx| {
        this.launch = None;
        cx.notify();
    })
    .detach();
    Some(launch)
}

impl Shell {
    /// The owl of the top bar is still on its way.
    pub(crate) fn is_launching(&self) -> bool {
        self.launch.is_some()
    }

    fn hurry(&self, cx: &mut Context<Self>) {
        if let Some(launch) = &self.launch {
            launch.update(cx, |launch, _| launch.hurry());
        }
    }

    pub(super) fn note_press(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.pressed = Some((event.position, cx.background_executor().now()));
        self.hurry(cx);
    }

    pub(super) fn note_key(&mut self, _: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.pressed = None;
        self.hurry(cx);
    }

    fn sheet(&self, look: &Look, window: &Window, cx: &App) -> Sheet {
        let colors = look.palette();
        Sheet { page: spot_of(PAGE, window, cx), pane: colors.pane, around: colors.window }
    }

    /// The points of a new theme start from the control that the user clicked. The theme changes under them.
    pub(super) fn turn_theme(&mut self, look: &Look, window: &mut Window, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let pressed = self.pressed.filter(|(_, at)| now.duration_since(*at) < PRESS).map(|(at, _)| at);
        let middle = window.viewport_size();
        let from = pressed.unwrap_or(point(middle.width / 2., middle.height / 2.));
        let sheet = self.sheet(look, window, cx);
        let points = theme_points((from.x.into(), from.y.into()), sheet, window, cx);
        let timer = cx.background_executor().timer(THEME_TURNS);
        let turn = cx.spawn_in(window, async move |this, cx| {
            timer.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.turning = None;
                this.apply_look(false, window, cx);
            });
        });
        self.turning = Some((turn, points));
    }

    /// Opens a workspace on its first page. Points cross the window, and the page changes under them. A second choice
    /// before the change takes the place of the first one.
    pub(super) fn enter(&mut self, workspace: WorkspaceId, window: &mut Window, cx: &mut Context<Self>) {
        let is_other = self.workspace.as_ref().is_some_and(|here| *here != workspace);
        if !is_other || motion::is_still(cx) {
            self.entering = None;
            return self.arrive(workspace, window, cx);
        }
        let is_crossing = self.entering.is_some();
        let timer = match self.entering.take() {
            Some((_, timer)) => timer,
            None => {
                let timer = cx.background_executor().timer(SPACE_TURNS);
                cx.spawn_in(window, async move |this, cx| {
                    timer.await;
                    let _ = this.update_in(cx, |this, window, cx| {
                        if let Some((workspace, _)) = this.entering.take() {
                            this.arrive(workspace, window, cx);
                        }
                    });
                })
            }
        };
        self.entering = Some((workspace, timer));
        if !is_crossing {
            let look = ui::Design::global(cx).look;
            let banner = (self.side() == Side::Beside).then(|| spot_of(BANNER, window, cx)).flatten();
            let sheet = self.sheet(&look, window, cx);
            space_points(banner, sheet, window, cx);
        }
    }

    /// The user opens something during the change, so the new workspace is there at once and the points end over it.
    pub(super) fn land(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((workspace, _)) = self.entering.take() {
            self.arrive(workspace, window, cx);
        }
    }

    fn arrive(&mut self, workspace: WorkspaceId, window: &mut Window, cx: &mut Context<Self>) {
        self.workspace = Some(workspace);
        let page = self.first_page();
        self.set_workspace(self.workspace.clone(), page, window, cx);
    }
}
