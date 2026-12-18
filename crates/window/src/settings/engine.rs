//! The process that runs the threads for all the windows.

use super::{SettingsPage, row::switch};
use crate::words;
use protocol::EngineStats;
use std::time::Duration;
use ui::prelude::*;

/// The slowest operations are enough.
const TIMINGS: usize = 6;

/// A time in microseconds.
fn time(micros: u64) -> String {
    match micros {
        0..1_000 => format!("{micros} µs"),
        1_000..1_000_000 => {
            let ms = micros as f64 / 1e3;
            format!("{} ms", if ms < 10. { format!("{ms:.1}") } else { format!("{ms:.0}") }.replace('.', ","))
        }
        _ => format!("{} s", format!("{:.1}", micros as f64 / 1e6).replace('.', ",")),
    }
}

fn facts(stats: &EngineStats) -> [(&'static str, String); 8] {
    let number = |value: u64| words::thousands(value);
    [
        ("En marche depuis", words::duration(Duration::from_secs(stats.uptime_secs))),
        ("Mémoire", words::bytes(stats.memory_bytes)),
        ("Fils et réglages", words::bytes(stats.db_bytes)),
        ("Longues sorties gardées", words::bytes(stats.blob_bytes)),
        ("Sessions de Claude Code", number(stats.claude_processes.into())),
        ("Fenêtres ouvertes", number(stats.windows.into())),
        ("Changements gardés", number(stats.journal_rows)),
        ("Processus", stats.pid.to_string()),
    ]
}

impl SettingsPage {
    pub(super) fn engine(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let c = *cx.colors();
        let trace = switch(
            "trace",
            "Garder le temps des opérations",
            "L’app l’écrit sur ton disque. Utile quand elle est lente.",
            self.settings(cx).trace,
            self.set(|s, on| s.trace = on, cx),
        );
        let Some(stats) = &self.stats else {
            return vec![trace.into_any_element()];
        };
        let fact = |(name, value): &(&'static str, String)| {
            div()
                .row()
                .justify_between()
                .h(px(size::NAV_ROW))
                .child(div().text_color(c.text_faint).child(*name))
                .child(value.clone())
        };
        let facts = facts(stats);
        let (left, right) = facts.split_at(facts.len() / 2);
        let grid = div()
            .flex()
            .gap(px(48.))
            .py(px(7.))
            .border_t_1()
            .border_color(c.line)
            .child(div().col().fill().children(left.iter().map(fact)))
            .child(div().col().fill().children(right.iter().map(fact)));
        let mut rows = vec![grid.into_any_element(), trace.into_any_element()];
        if !stats.timings.is_empty() {
            rows.push(self.timings(stats, cx).into_any_element());
        }
        rows
    }

    fn timings(&self, stats: &EngineStats, cx: &App) -> Div {
        let c = *cx.colors();
        let mut timings: Vec<_> = stats.timings.iter().collect();
        timings.sort_by_key(|(_, _, _, worst)| std::cmp::Reverse(*worst));
        let cell = |text: String| div().w(px(96.)).flex_none().text_right().child(text);
        let head = div()
            .row()
            .h(px(size::NAV_ROW))
            .type_small()
            .text_color(c.text_faint)
            .child(div().fill().child("Opérations les plus lentes"))
            .child(cell("Fois".into()))
            .child(cell("Une sur deux".into()))
            .child(cell("99 sur 100".into()));
        div().pt(px(7.)).border_t_1().border_color(c.line).child(head).children(timings.into_iter().take(TIMINGS).map(
            |(name, count, half, worst)| {
                div()
                    .row()
                    .h(px(size::TREE_ROW))
                    .child(div().fill().truncate().type_code().child(name.clone()))
                    .child(cell(words::thousands(*count)).text_color(c.text_faint))
                    .child(cell(time(*half)).text_color(c.text_faint))
                    .child(cell(time(*worst)))
            },
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_has_its_unit() {
        assert_eq!([240, 4_200, 38_000, 1_250_000].map(time), ["240 µs", "4,2 ms", "38 ms", "1,2 s"]);
    }
}
