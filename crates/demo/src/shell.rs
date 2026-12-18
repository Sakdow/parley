//! A false shell. It knows a few commands, so the terminal shows colors, long outputs, a program that takes the whole
//! screen and an exit code.

use protocol::{keys::Modes, *};
use std::time::Duration;

const TREE: &str = include_str!("../assets/tree.txt");
const HELP: &str = "ls, git status, git diff --stat, npm test, colors, menu, yes, echo, clear, exit [code]";

type Line = Vec<TerminalRun>;

pub struct Shell {
    cols: u16,
    rows: u16,
    lines: Vec<Line>,
    /// Rows under the visible part.
    below: usize,
    input: String,
    last: Vec<String>,
    /// The output that comes line after line, and the time before each line.
    running: Vec<(Duration, Line)>,
    wait: Duration,
    endless: Option<u64>,
    /// The choice in the menu that takes the whole screen.
    menu: Option<usize>,
    search: bool,
    sent: Vec<Line>,
    pub code: Option<i32>,
    /// The line that a command adds to a file, with the path.
    pub written: Option<(String, String)>,
}

fn run(text: impl Into<String>, fg: Option<u8>, style: u8) -> TerminalRun {
    TerminalRun { text: text.into(), fg: fg.map(TerminalColor::Ansi), bg: None, style }
}

fn plain(text: impl Into<String>) -> Line {
    vec![run(text, None, 0)]
}

fn prompt() -> Line {
    vec![run("nodes $ ", Some(8), 0)]
}

fn width(line: &Line) -> u16 {
    line.iter().map(|run| run.text.chars().count() as u16).sum()
}

impl Shell {
    pub fn new(cols: u16, rows: u16) -> Self {
        Self {
            cols,
            rows,
            lines: Vec::new(),
            below: 0,
            input: String::new(),
            last: Vec::new(),
            running: Vec::new(),
            wait: Duration::ZERO,
            endless: None,
            menu: None,
            search: false,
            sent: Vec::new(),
            code: None,
            written: None,
        }
    }

    pub fn resize(&mut self, cols: u16, rows: u16) -> TerminalFrame {
        (self.cols, self.rows) = (cols, rows);
        self.whole()
    }

    pub fn scroll(&mut self, lines: i32) -> TerminalFrame {
        let most = self.all().len().saturating_sub(usize::from(self.rows)) as i64;
        self.below = (self.below as i64 + i64::from(lines)).clamp(0, most) as usize;
        self.frame()
    }

    fn is_working(&self) -> bool {
        !self.running.is_empty() || self.endless.is_some()
    }

    pub fn write(&mut self, bytes: &[u8]) -> TerminalFrame {
        let text = String::from_utf8_lossy(bytes).replace("\x1b[200~", "").replace("\x1b[201~", "");
        if let Some(choice) = self.menu {
            match text.as_str() {
                "q" | "\x1b" | "\x03" => self.menu = None,
                text if text.starts_with("\x1b[A") => self.menu = Some(choice.saturating_sub(1)),
                text if text.starts_with("\x1b[B") => self.menu = Some((choice + 1).min(3)),
                _ => {}
            }
            return self.frame();
        }
        match text.as_str() {
            "\x1b[A" => self.input = self.last.last().cloned().unwrap_or_default(),
            text if text.starts_with('\x1b') => {}
            text => text.chars().for_each(|char| self.type_char(char)),
        }
        self.frame()
    }

    fn type_char(&mut self, char: char) {
        match char {
            '\x03' => {
                self.running.clear();
                self.endless = None;
                let mut line = prompt();
                line.push(run(format!("{}^C", self.input), None, 0));
                self.lines.push(line);
                self.input.clear();
            }
            _ if self.is_working() => {}
            '\x12' => self.search = !self.search,
            '\x0c' => self.lines.clear(),
            '\x04' if self.input.is_empty() => self.code = Some(0),
            '\x17' => {
                let kept = self.input.trim_end().rfind(' ').map_or(0, |at| at + 1);
                self.input.truncate(kept);
            }
            '\x15' => self.input.clear(),
            '\x7f' => drop(self.input.pop()),
            '\r' => self.enter(),
            char if !char.is_control() => self.input.push(char),
            _ => {}
        }
    }

    fn enter(&mut self) {
        let command = std::mem::take(&mut self.input);
        self.search = false;
        let mut line = prompt();
        line.push(run(command.clone(), None, 0));
        self.lines.push(line);
        let words: Vec<&str> = command.split_whitespace().collect();
        match words.as_slice() {
            [] => {}
            ["help"] => self.lines.push(plain(HELP)),
            ["clear"] => self.lines.clear(),
            ["exit"] => self.code = Some(0),
            ["exit", code] => self.code = Some(code.parse().unwrap_or(1)),
            ["echo", words @ .., ">>", path] => {
                self.written = Some(((*path).to_string(), words.join(" ").trim_matches('\'').to_string()));
            }
            ["echo", words @ ..] => self.lines.push(plain(words.join(" "))),
            ["ls"] => self.lines.push(list()),
            ["git", "status"] => self.lines.extend(status()),
            ["git", "diff", "--stat"] => self.lines.extend(stat()),
            ["colors"] => self.lines.extend(colors()),
            ["npm", "test"] | ["npm", "run", "test"] => self.running = tests(),
            ["yes"] => self.endless = Some(0),
            ["menu"] => self.menu = Some(0),
            [name, ..] => {
                self.lines.push(vec![run("sh: ", Some(1), 0), run(format!("command not found: {name}"), None, 0)]);
            }
        }
        if !command.trim().is_empty() {
            self.last.push(command);
        }
    }

    /// `None` if nothing changed.
    pub fn tick(&mut self, time: Duration) -> Option<TerminalFrame> {
        if let Some(count) = &mut self.endless {
            for _ in 0..6 {
                *count += 1;
                let color = (*count % 6) as u8 + 1;
                self.lines.push(vec![
                    run(format!("{count:>8} "), Some(8), 0),
                    run("search/db.ts", Some(color), 0),
                    run(format!("  reads part {} of the page in {} ms", *count % 97, *count % 13), None, 0),
                ]);
            }
            if self.lines.len() > 5_000 {
                self.lines.drain(..1_000);
            }
            return Some(self.frame());
        }
        self.running.first()?;
        self.wait += time;
        let mut changed = false;
        while self.running.first().is_some_and(|(delay, _)| *delay <= self.wait) {
            let (delay, line) = self.running.remove(0);
            self.wait -= delay;
            self.lines.push(line);
            changed = true;
        }
        changed.then(|| self.frame())
    }

    fn last_line(&self) -> Option<Line> {
        (!self.is_working() && self.code.is_none()).then(|| {
            let mut line = if self.search { plain("(reverse-i-search)`': ") } else { prompt() };
            line.push(run(self.input.clone(), None, 0));
            line
        })
    }

    fn all(&self) -> Vec<Line> {
        self.lines.iter().cloned().chain(self.last_line()).collect()
    }

    pub fn whole(&mut self) -> TerminalFrame {
        self.sent.clear();
        self.frame()
    }

    fn frame(&mut self) -> TerminalFrame {
        let height = usize::from(self.rows);
        let (mut visible, history, cursor) = match self.menu {
            Some(choice) => (menu(self.cols, self.rows, choice), 0, None),
            None => {
                let last = self.last_line();
                let count = self.lines.len() + usize::from(last.is_some());
                self.below = self.below.min(count.saturating_sub(height));
                let end = count - self.below;
                let start = end.saturating_sub(height);
                let visible: Vec<Line> =
                    self.lines[start..end.min(self.lines.len())].iter().chain(last.as_ref()).cloned().collect();
                let column = last.as_ref().map_or(0, |line| width(line).min(self.cols - 1));
                let cursor = (self.below == 0 && count > 0).then(|| (column, (end - start - 1) as u16));
                (visible, start, cursor)
            }
        };
        visible.resize(height, Line::new());
        let old = std::mem::take(&mut self.sent);
        let lines = visible.iter().enumerate().filter(|(row, line)| old.get(*row) != Some(line));
        let lines = lines.map(|(row, line)| (row as u16, line.clone())).collect();
        self.sent = visible;
        let title = self.last.last().filter(|_| self.is_working() || self.menu.is_some());
        TerminalFrame {
            cols: self.cols,
            rows: self.rows,
            lines,
            cursor,
            title: Some(title.cloned().unwrap_or_else(|| "nodes".into())),
            history: history as u32,
            below: self.below as u32,
            modes: Modes {
                bracketed_paste: true,
                alt_screen: self.menu.is_some(),
                alternate_scroll: true,
                ..Modes::default()
            },
        }
    }

    pub fn text(&self, from: (u16, i32), to: (u16, i32)) -> String {
        let all = self.all();
        let top = (all.len() - self.below).saturating_sub(usize::from(self.rows)) as i32;
        let lines = (from.1..=to.1).filter_map(|row| {
            let line: Vec<char> =
                all.get(usize::try_from(top + row).ok()?)?.iter().flat_map(|run| run.text.chars()).collect();
            let start = if row == from.1 { usize::from(from.0) } else { 0 };
            let end = if row == to.1 { usize::from(to.0) + 1 } else { line.len() };
            let end = end.min(line.len());
            Some(line[start.min(end)..end].iter().collect::<String>().trim_end().to_string())
        });
        lines.collect::<Vec<_>>().join("\n")
    }
}

fn list() -> Line {
    let mut names: Vec<(&str, bool)> = Vec::new();
    for path in TREE.lines() {
        let name = path.split_once('/').map_or((path, false), |(folder, _)| (folder, true));
        if !names.contains(&name) {
            names.push(name);
        }
    }
    let names = names.into_iter();
    names.map(|(name, folder)| run(format!("{name}  "), folder.then_some(4), u8::from(folder))).collect()
}

fn status() -> Vec<Line> {
    let changed = |path: &str| vec![run(format!("        modified:   {path}"), Some(1), 0)];
    vec![
        vec![run("On branch ", None, 0), run("feat/whole-page", Some(5), 0)],
        plain("Changes not staged for commit:"),
        vec![run("  (use \"git add <file>...\" to update what will be committed)", None, 8)],
        changed("search/db.ts"),
        changed("search/operations.ts"),
        plain(""),
        plain("Untracked files:"),
        vec![run("        search/page.ts", Some(1), 0)],
    ]
}

fn stat() -> Vec<Line> {
    let line = |path: &str, count: u32, added: usize, removed: usize| {
        vec![
            run(format!(" {path:<22} | {count:>3} "), None, 0),
            run("+".repeat(added), Some(2), 0),
            run("-".repeat(removed), Some(1), 0),
        ]
    };
    vec![
        line("search/db.ts", 31, 29, 2),
        line("search/operations.ts", 3, 2, 1),
        line("search/page.ts", 31, 31, 0),
        plain(" 3 files changed, 63 insertions(+), 2 deletions(-)"),
    ]
}

fn colors() -> Vec<Line> {
    const NAMES: [&str; 8] = ["black", "red", "green", "yellow", "blue", "magenta", "cyan", "white"];
    let row = |shift: u8| NAMES.iter().zip(shift..).map(|(name, index)| run(format!("{name:<9}"), Some(index), 0));
    let filled = |text: &str, bg: TerminalColor, fg: Option<TerminalColor>, style: u8| TerminalRun {
        text: text.into(),
        fg,
        bg: Some(bg),
        style,
    };
    let back = |shift: u8| (shift..shift + 8).map(|index| filled("         ", TerminalColor::Ansi(index), None, 0));
    let styles = [("bold", 1), ("italic", 2), ("underline", 4), ("dim", 8), ("strike", 16)];
    let mut styles: Line =
        styles.into_iter().flat_map(|(name, style)| [run(name, None, style), run("  ", None, 0)]).collect();
    let (pane, text) = (TerminalColor::Ansi(0), TerminalColor::Ansi(7));
    styles.push(filled(" reversed ", text, Some(pane), REVERSED_DEFAULT));
    styles.extend([run("  漢字 é  ", None, 0), run("▁▂▃▄▅▆▇█", Some(2), 0), run(" ░▒▓█", Some(4), 0)]);
    let rainbow =
        (0..72).map(|step| filled(" ", TerminalColor::Rgb(220 - step * 2, 80 + step * 2, 120 + step), None, 0));
    vec![row(0).collect(), row(8).collect(), back(0).collect(), back(8).collect(), styles, rainbow.collect()]
}

fn tests() -> Vec<(Duration, Line)> {
    let file = |path: &str, count: u32, time: u32| {
        vec![
            run(" ✓ ", Some(2), 0),
            run(path, None, 0),
            run(format!(" ({count} tests) "), Some(8), 0),
            run(format!("{time}ms"), Some(8), 0),
        ]
    };
    let total = |name: &str, passed: &str, all: &str| {
        vec![run(format!("{name:>11}  "), None, 0), run(passed, Some(2), 0), run(all, None, 0)]
    };
    let lines = vec![
        plain(""),
        file("search/page.test.ts", 6, 4),
        file("search/columns.test.ts", 9, 7),
        file("search/db.test.ts", 14, 212),
        file("search/operations.test.ts", 21, 38),
        plain(""),
        total("Test Files", "4 passed", " (4)"),
        total("Tests", "50 passed", " (50)"),
        total("Duration", "", "1.18s"),
        plain(""),
    ];
    lines.into_iter().map(|line| (Duration::from_millis(60), line)).collect()
}

fn menu(cols: u16, rows: u16, choice: usize) -> Vec<Line> {
    let wide = usize::from(cols).clamp(30, 64) - 2;
    let title = " Branches ";
    let edge = |text: String| vec![run(text, Some(2), 0)];
    let mut lines = vec![edge(format!("╭─{title}{}╮", "─".repeat(wide - title.len() - 1)))];
    for (index, name) in ["feat/whole-page", "main", "fix/empty-columns", "docs/readme"].iter().enumerate() {
        let text = format!(" {name:<width$}", width = wide - 1);
        let middle = if index == choice {
            TerminalRun { text, fg: None, bg: Some(TerminalColor::Ansi(0)), style: 1 }
        } else {
            run(text, None, 0)
        };
        lines.push(vec![run("│", Some(2), 0), middle, run("│", Some(2), 0)]);
    }
    lines.push(edge(format!("╰{}╯", "─".repeat(wide))));
    lines.resize(usize::from(rows).max(8) - 1, Line::new());
    lines.push(vec![run(" ↑↓ ", Some(6), 0), run("choose  ", None, 8), run("q ", Some(6), 0), run("quit", None, 8)]);
    lines
}
