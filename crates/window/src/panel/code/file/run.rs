//! The tests of a file and the debugger: what the icons beside the numbers do.

use super::{FileView, State};
use crate::{
    client::Ask as _,
    keys,
    panel::code::{
        debug,
        debug::Breakpoints,
        keys::{Breakpoint, DebugGo, RunTest},
    },
};
use gpui_kit::component::input::{GutterColumn, InputHitArea};
use protocol::{Command, Query, Reply, TestCase, TestState};
use ui::prelude::*;

/// The output of a test that failed. It stays until the next run or until the user closes it.
pub struct Failure {
    pub test: TestCase,
    pub output: SharedString,
}

impl FileView {
    pub(super) fn find_tests(&mut self, cx: &mut Context<Self>) {
        let answer = cx.ask(Query::Tests { repo: self.repo.clone(), path: self.path.clone() });
        self.testing = cx.spawn(async move |this, cx| {
            let Ok(Reply::Tests(tests)) = answer.await else { return };
            let _ = this.update(cx, |this, cx| {
                this.marks.set_tests(&tests);
                this.tests = tests;
                this.mark(cx);
            });
        });
    }

    /// The marks changed, so the editor draws its gutter again.
    pub(super) fn mark(&mut self, cx: &mut Context<Self>) {
        self.marks.refresh(cx);
        self.editor.update(cx, |_, cx| cx.notify());
        cx.notify();
    }

    pub(super) fn tested(&mut self, cx: &mut Context<Self>) {
        let key = |test: &TestCase| (self.repo.clone(), self.path.clone(), test.line);
        let failed = self.tests.iter().rev().find_map(|test| match cx.live().tests.get(&key(test))? {
            TestState::Failed { output, .. } if self.ran == Some(test.line) => {
                Some(Failure { test: test.clone(), output: output.clone().into() })
            }
            _ => None,
        });
        if failed.is_some() {
            self.ran = None;
            self.failure = failed;
        }
        self.mark(cx);
    }

    pub(super) fn run(&mut self, test: usize, cx: &mut Context<Self>) {
        let Some(test) = self.tests.get(test).cloned() else { return };
        self.failure = None;
        self.menu = None;
        self.ran = Some(test.line);
        cx.command(Command::RunTest { repo: self.repo.clone(), test });
        cx.notify();
    }

    /// Runs the test under the cursor.
    pub fn run_here(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        match self.marks.test_around(self.place(cx).0) {
            Some(test) => self.run(test, cx),
            None => cx.propagate(),
        }
    }

    pub(super) fn debug_test(&mut self, test: usize, cx: &mut Context<Self>) {
        self.menu = None;
        debug::start(&self.repo, self.tests.get(test).cloned(), &self.path, cx);
        cx.notify();
    }

    /// Debugs the test under the cursor, or the whole file.
    pub fn debug(&mut self, cx: &mut Context<Self>) {
        let test = self.marks.test_around(self.place(cx).0);
        debug::start(&self.repo, test.and_then(|test| self.tests.get(test)).cloned(), &self.path, cx);
    }

    pub fn toggle_breakpoint(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.break_at(self.place(cx).0, cx);
    }

    pub(super) fn break_at(&mut self, line: u32, cx: &mut Context<Self>) {
        self.menu = None;
        if matches!(self.state, State::Ready) {
            let breakpoints = Breakpoints::global(cx);
            breakpoints.update(cx, |breakpoints, cx| breakpoints.toggle(&self.repo, &self.path, line, cx));
        }
        cx.notify();
    }

    /// The numbers and the icons act before the editor, which would move the cursor. So does a click on a name
    /// with Ctrl, because the editor waits for the link that only a movement of the pointer brings.
    pub(super) fn press(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(hit) = self.editor.read(cx).hit_test(event.position) else { return };
        if let InputHitArea::Text { offset, .. } = hit.area {
            if event.button == MouseButton::Left && event.modifiers.secondary(cx) {
                self.editor.update(cx, |editor, cx| {
                    editor.focus(window, cx);
                    editor.set_selected_range(offset..offset, cx);
                });
                self.definition(window, cx);
                window.prevent_default();
                cx.stop_propagation();
            }
            return;
        }
        let (InputHitArea::Gutter { column: Some(column), .. }, Some(row)) = (hit.area, hit.row) else { return };
        if !matches!(column, GutterColumn::LineNumbers | GutterColumn::Icons) || hit.spacer {
            return;
        }
        let line = row as u32 + 1;
        let test = self.marks.test_at(line);
        match (event.button, test) {
            (MouseButton::Left, Some(test)) if column == GutterColumn::Icons => self.run(test, cx),
            (MouseButton::Left, _) => self.break_at(line, cx),
            (MouseButton::Right, _) => {
                self.forget(cx);
                self.menu = Some((event.position, line));
                cx.notify();
            }
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation();
    }

    pub(super) fn gutter_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (at, line) = self.menu?;
        let close = cx.weak_entity();
        let mut menu = Menu::new("gutter").width(240.);
        if let Some(test) = self.marks.test_at(line) {
            menu = menu
                .item("Lancer le test", cx.listener(move |this, _: &ClickEvent, _, cx| this.run(test, cx)))
                .icon(Icon::Play)
                .key(keys::of::<RunTest>(cx))
                .item("Déboguer le test", cx.listener(move |this, _: &ClickEvent, _, cx| this.debug_test(test, cx)))
                .icon(Icon::Bug)
                .key(keys::of::<DebugGo>(cx));
        }
        let has = Breakpoints::lines(&self.repo, &self.path, cx).is_some_and(|lines| lines.contains(&line));
        let label = if has { "Enlever le point d’arrêt" } else { "S’arrêter à cette ligne" };
        let toggle = cx.listener(move |this, _: &ClickEvent, _, cx| this.break_at(line, cx));
        menu = menu.item(label, toggle).icon(Icon::Breakpoint).key(keys::of::<Breakpoint>(cx));
        let close = move |_: &mut Window, cx: &mut App| {
            let _ = close.update(cx, |this, cx| {
                this.menu = None;
                cx.notify();
            });
        };
        Some(floating_at(at, menu, close).into_any_element())
    }

    pub(super) fn failure(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let failure = self.failure.as_ref()?;
        let c = *cx.colors();
        let line = failure.test.line;
        let again = cx.listener(move |this, _: &ClickEvent, _, cx| {
            if let Some(test) = this.tests.iter().position(|test| test.line == line) {
                this.run(test, cx);
            }
        });
        let close = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.failure = None;
            cx.notify();
        });
        let head = div()
            .row()
            .flex_none()
            .gap(px(8.))
            .h(px(36.))
            .pl(px(16.))
            .pr(px(8.))
            .child(icon(Icon::Close).size(px(size::ICON_SMALL)).text_color(c.removed))
            .child(div().fill().truncate().child(format!("« {} » échoue", failure.test.name)))
            .child(Button::new("run-again", "Relancer").small().quiet().on_click(again))
            .child(Button::icon("close-failure", Icon::Close, "Fermer").small().on_click(close));
        let output = div()
            .id("failure-output")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(16.))
            .pb(px(10.))
            .type_code()
            .text_color(c.text_soft)
            .child(failure.output.clone());
        let body =
            div().id("failure").test_support().col().flex_none().max_h(px(200.)).border_t_1().border_color(c.line);
        Some(body.child(head).child(output).into_any_element())
    }
}
