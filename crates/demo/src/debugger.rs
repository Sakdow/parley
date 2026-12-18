//! A false debugger. It stops on each breakpoint of the file, then on each line.

use protocol::*;
use std::collections::BTreeMap;

#[derive(Default)]
pub struct Debugger {
    breakpoints: BTreeMap<String, Vec<u32>>,
    at: Option<(String, u32)>,
    state: DebugState,
}

impl Debugger {
    pub fn act(&mut self, action: &DebugAction) -> DebugState {
        match action {
            DebugAction::Breakpoints { path, lines } => drop(self.breakpoints.insert(path.clone(), lines.clone())),
            DebugAction::Start { test, program } => {
                let path = test.as_ref().map(|test| test.path.clone()).or_else(|| program.clone()).unwrap_or_default();
                let first = test.as_ref().map_or(0, |test| test.line);
                self.state = DebugState { running: true, output: "Debugger attached.\n".into(), ..Default::default() };
                let stop = self.breakpoints.iter().find_map(|(path, lines)| Some((path.clone(), *lines.first()?)));
                self.stop(stop.unwrap_or((path, first + 1)));
            }
            DebugAction::Continue => {
                let next = self.at.as_ref().and_then(|(path, line)| {
                    let next = self.breakpoints.get(path)?.iter().find(|other| *other > line)?;
                    Some((path.clone(), *next))
                });
                match next {
                    Some(next) => self.stop(next),
                    None => self.end(),
                }
            }
            DebugAction::StepOver | DebugAction::StepIn | DebugAction::StepOut => {
                if let Some((path, line)) = self.at.clone() {
                    self.stop((path, line + 1));
                }
            }
            DebugAction::Expand { variable } => {
                let index = self.state.variables.iter().position(|known| known.children == *variable);
                if let Some(index) = index.filter(|_| *variable == 7) {
                    let child = |name: &str, value: &str| DebugVariable {
                        name: name.into(),
                        value: value.into(),
                        kind: "string".into(),
                        children: 0,
                    };
                    self.state.variables.splice(
                        index + 1..index + 1,
                        [child("pageIds.0", "'1'"), child("pageIds.1", "'4'"), child("pageIds.length", "2")],
                    );
                    self.state.variables[index].children = 0;
                }
            }
            DebugAction::Pause => {}
            DebugAction::Stop => self.end(),
        }
        self.state.clone()
    }

    fn end(&mut self) {
        self.at = None;
        self.state = DebugState { output: format!("{}Process ended.\n", self.state.output), ..Default::default() };
    }

    fn stop(&mut self, (path, line): (String, u32)) {
        let variable = |name: &str, value: &str, kind: &str, children: i64| DebugVariable {
            name: name.into(),
            value: value.into(),
            kind: kind.into(),
            children,
        };
        let frame = |id: i64, name: &str, path: &str, line: u32| DebugFrame {
            id,
            name: name.into(),
            path: Some(path.into()),
            line,
        };
        self.state.stopped = Some("breakpoint".into());
        self.state.frames = vec![
            frame(1, "fetchPagesText", &path, line),
            frame(2, "search", "search/operations.ts", 47),
            frame(3, "execute", "search/Search.node.ts", 3),
        ];
        self.state.variables = vec![
            variable("table", "'pages'", "string", 0),
            variable("textCol", "'text'", "string", 0),
            variable("pageIds", "Array(2) ['1', '4']", "string[]", 7),
            variable("out", "Map(0) {}", "Map<string, string>", 9),
        ];
        self.at = Some((path, line));
    }
}
