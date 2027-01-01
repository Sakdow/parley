//! A window without a display. The tests, the images and the benches of the interface use it. The
//! graphics card draws the real pixels, so an image shows what the user sees.

mod compare;
mod measure;

pub use compare::{Difference, check_image};
pub use measure::{BUDGET, Frames};

use anyhow::{Context as _, Result};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, ElementId, Entity, ExternalPaths, FileDropEvent, HeadlessAppContext,
    InputEvent as _, MouseButton, Pixels, PlatformTextSystem, Point, Render, ScrollDelta, Window, point, px, size,
    test::{ClickOptions, ElementSnapshot, TestWindowExt as _},
};
use image::RgbaImage;
use std::{
    cell::OnceCell,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use ui::{Assets, Look};

/// The size of the screens in the images, in points. The image has two pixels for each point.
pub const SIZE: (f32, f32) = (1440., 900.);

/// The most turns of the wheel to reach an element of a list.
const REACH: usize = 60;

thread_local! {
    static TEXT: OnceCell<Arc<dyn PlatformTextSystem>> = const { OnceCell::new() };
}

/// The text of one platform, with the fonts of the app. The platform starts a thread for each core and never stops them,
/// so the stages share it.
fn text() -> Result<Arc<dyn PlatformTextSystem>> {
    TEXT.with(|shared| {
        if let Some(text) = shared.get() {
            return Ok(text.clone());
        }
        let text = gpui_kit::platform::current_platform(true).text_system();
        text.add_fonts(ui::fonts())?;
        Ok(shared.get_or_init(|| text).clone())
    })
}

pub struct Stage {
    cx: HeadlessAppContext,
    /// The one that gets the clicks and the keys.
    window: Option<AnyWindowHandle>,
}

impl Stage {
    /// No movement, so two images of the same screen are the same.
    pub fn new(look: Look) -> Result<Self> {
        let mut cx =
            HeadlessAppContext::with_platform(text()?, Arc::new(Assets), gpui_kit::platform::current_headless_renderer);
        cx.update(|cx| ui::init_with_fonts(Look { still: true, ..look }, cx));
        Ok(Self { cx, window: None })
    }

    pub fn open<V: Render>(
        &mut self,
        (width, height): (f32, f32),
        build: impl FnOnce(&mut Window, &mut App) -> Entity<V>,
    ) -> Result<Entity<V>> {
        let mut view = None;
        let window = self.cx.open_window(size(px(width), px(height)), |window, cx| {
            let content = build(window, cx);
            view = Some(content.clone());
            cx.new(|cx| gpui_kit::component::Root::new(content, window, cx))
        })?;
        self.window = Some(window.into());
        self.settle();
        view.context("the window has no content")
    }

    /// The window that the next calls use. `open` chooses the window that it makes.
    pub fn choose(&mut self, window: AnyWindowHandle) {
        self.window = Some(window);
        self.settle();
    }

    pub fn update<R>(&mut self, change: impl FnOnce(&mut App) -> R) -> R {
        let result = self.cx.update(change);
        self.settle();
        result
    }

    pub fn in_window<R>(&mut self, run: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        let window = self.window.expect("open a window first");
        let result = self.cx.update_window(window, |_, window, cx| run(window, cx)).expect("the window is open");
        self.settle();
        result
    }

    /// The window that the clicks, the keys and the images are for. It can be closed since.
    pub fn window(&self) -> Option<AnyWindowHandle> {
        self.window
    }

    /// The windows that are open, the oldest one first. The app can open one by itself.
    pub fn windows(&mut self) -> Vec<AnyWindowHandle> {
        self.cx.update(|cx| cx.windows())
    }

    /// The clicks, the keys and the images are for this window from now.
    pub fn turn_to(&mut self, window: AnyWindowHandle) {
        self.window = Some(window);
        self.in_window(|window, _| window.activate_window());
    }

    /// Runs all the work that waits, then draws each window.
    pub fn settle(&mut self) {
        self.cx.run_until_parked();
        for window in self.windows() {
            let _ = self.cx.update_window(window, |_, window, cx| window.render_frame(cx));
            self.cx.run_until_parked();
        }
    }

    pub fn wait(&mut self, time: Duration) {
        self.cx.advance_clock(time);
        self.settle();
    }

    /// Runs an action and the time after it, one frame after the other. The result is the longest time that each part
    /// keeps the thread of the window. The stage has one thread, so the work of the background pool does not count.
    pub fn longest_wait(&mut self, time: Duration, run: impl FnOnce(&mut Window, &mut App)) -> Duration {
        let window = self.window.expect("open a window first");
        let start = Instant::now();
        self.cx.update_window(window, |_, window, cx| run(window, cx)).expect("the window is open");
        let mut longest = start.elapsed();
        let mut left = time;
        loop {
            longest = longest.max(self.longest_task());
            let start = Instant::now();
            self.cx.update_window(window, |_, window, cx| window.render_frame(cx)).expect("the window is open");
            longest = longest.max(start.elapsed());
            if left.is_zero() {
                return longest;
            }
            let step = left.min(BUDGET);
            left -= step;
            self.cx.advance_clock(step);
        }
    }

    fn longest_task(&self) -> Duration {
        let dispatcher = self.cx.background_executor().dispatcher().clone();
        let Some(tasks) = dispatcher.as_test() else { return Duration::ZERO };
        let mut longest = Duration::ZERO;
        loop {
            while tasks.tick(true) {}
            let start = Instant::now();
            if !tasks.tick(false) {
                return longest;
            }
            longest = longest.max(start.elapsed());
        }
    }

    pub fn click(&mut self, id: impl Into<ElementId>) {
        self.in_window(|window, cx| window.click(id, cx));
    }

    /// Clicks an element whose id repeats on the screen, inside the element `scope`.
    pub fn click_in(&mut self, scope: impl Into<ElementId>, id: impl Into<ElementId>) {
        let scope = scope.into();
        self.in_window(|window, cx| window.within(scope).click(id, cx));
    }

    /// Opens the menu of an element.
    pub fn right_click(&mut self, id: impl Into<ElementId>) {
        let right = ClickOptions::new().with_button(MouseButton::Right);
        self.in_window(|window, cx| window.click_with_options(id, right, cx));
    }

    pub fn hover(&mut self, id: impl Into<ElementId>) {
        self.in_window(|window, cx| window.hover(id, cx));
    }

    pub fn press(&mut self, key: &str) {
        self.in_window(|window, cx| window.press(key, cx));
    }

    pub fn write(&mut self, text: &str) {
        self.in_window(|window, cx| window.input(text, cx));
    }

    pub fn scroll(&mut self, id: impl Into<ElementId>, lines: f32) {
        self.in_window(|window, cx| window.scroll(id, ScrollDelta::Pixels(point(px(0.), px(-20. * lines))), cx));
    }

    /// The user holds files of another window over an element.
    pub fn carry(&mut self, files: impl IntoIterator<Item = PathBuf>, id: impl Into<ElementId>) {
        let position = self.center_of(id);
        self.file_drop(FileDropEvent::Entered { position, paths: ExternalPaths(files.into_iter().collect()) });
    }

    pub fn carry_to(&mut self, id: impl Into<ElementId>) {
        let position = self.center_of(id);
        self.file_drop(FileDropEvent::Pending { position });
    }

    /// The files that the user holds go on this element.
    pub fn drop_on(&mut self, id: impl Into<ElementId>) {
        let position = self.center_of(id);
        self.file_drop(FileDropEvent::Submit { position });
    }

    /// The files that the user holds leave the window.
    pub fn carry_away(&mut self) {
        self.file_drop(FileDropEvent::Exited);
    }

    fn center_of(&mut self, id: impl Into<ElementId>) -> Point<Pixels> {
        self.in_window(|window, _| window.find(id).bounds().center())
    }

    fn file_drop(&mut self, event: FileDropEvent) {
        self.in_window(|window, cx| window.dispatch_event(event.to_platform_input(), cx));
    }

    /// Scrolls a list down until an element of it is on the screen.
    pub fn reach(&mut self, list: &'static str, id: impl Into<ElementId>) {
        let id = id.into();
        let is_shown = |stage: &mut Self| stage.find(id.clone()).is_some_and(|found| found.visible());
        for _ in 0..REACH {
            if is_shown(self) {
                return;
            }
            self.scroll(list, 6.);
            self.settle();
        }
        panic!("{id:?} is not in the list {list}");
    }

    pub fn find(&mut self, id: impl Into<ElementId>) -> Option<ElementSnapshot> {
        self.in_window(|window, _| window.try_find(id))
    }

    pub fn image(&mut self) -> Result<RgbaImage> {
        self.settle();
        self.cx.capture_screenshot(self.window.context("open a window first")?)
    }

    pub fn save(&mut self, path: &Path) -> Result<()> {
        let image = self.image()?;
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        image.save(path).with_context(|| format!("cannot write {}", path.display()))
    }

    /// Draws the window many times. `step` changes something before each frame, for example the scroll.
    pub fn frames(&mut self, count: usize, mut step: impl FnMut(usize, &mut Window, &mut App)) -> Frames {
        Frames::new((0..count).map(|index| self.frame(|window, cx| step(index, window, cx))).collect())
    }

    /// Draws what moves in the window for this time, a frame each [`BUDGET`].
    pub fn moving(&mut self, time: Duration) -> Frames {
        let count = time.as_nanos() / BUDGET.as_nanos();
        let frames = (0..count).map(|_| {
            self.cx.advance_clock(BUDGET);
            self.frame(|_, _| {})
        });
        Frames::new(frames.collect())
    }

    /// The time of one frame, after `change`.
    fn frame(&mut self, change: impl FnOnce(&mut Window, &mut App)) -> Duration {
        let window = self.window.expect("open a window first");
        let took = self.cx.update_window(window, |_, window, cx| {
            change(window, cx);
            window.refresh();
            let start = Instant::now();
            window.render_frame(cx);
            start.elapsed()
        });
        self.cx.run_until_parked();
        took.expect("the window is open")
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn a_stage_leaves_no_thread_behind() {
        let threads = || std::fs::read_dir("/proc/self/task").map(Iterator::count).unwrap_or_default();
        let open = || drop(Stage::new(Look::default()).expect("a stage opens"));
        open();
        let first = threads();
        for _ in 0..4 {
            open();
        }
        assert!(threads() <= first, "{first} threads after one stage, {} after five", threads());
    }
}
