//! The behavior comes from `fake.json` in the root: `encoding`, `crash_on`, `hang_on`, `busy`, `defines`. The server
//! writes each message that it gets to `fake.log`.

use crate::{read, write};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    io::{Write, stdin, stdout},
    path::{Path, PathBuf},
};

struct Server {
    name: String,
    root: PathBuf,
    config: Value,
    documents: BTreeMap<String, String>,
    busy: i64,
}

pub fn run(name: &str) {
    let root = std::env::current_dir().unwrap();
    let config: Value =
        fs::read(root.join("fake.json")).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
    let busy = config["busy"].as_i64().unwrap_or(0);
    let mut server = Server { name: name.to_owned(), root, config, documents: BTreeMap::new(), busy };
    server.log(&json!({"start": std::process::id()}));
    let mut reader = stdin().lock();
    while let Some(message) = read(&mut reader) {
        server.log(&message);
        let method = message["method"].as_str().unwrap_or_default().to_owned();
        if server.listed("crash_on", &method) {
            eprintln!("panic: the fake server fell");
            std::process::exit(3);
        }
        if method == "exit" {
            return;
        }
        if !server.listed("hang_on", &method) {
            server.handle(&method, &message);
        }
    }
}

impl Server {
    fn listed(&self, key: &str, method: &str) -> bool {
        self.config[key].as_array().is_some_and(|methods| methods.iter().any(|item| item == method))
    }

    fn log(&self, message: &Value) {
        let mut file = fs::File::options().create(true).append(true).open(self.root.join("fake.log")).unwrap();
        // One write for the whole line, because two servers can share the file.
        file.write_all(format!("{}\n", json!({"server": self.name, "message": message})).as_bytes()).unwrap();
    }

    fn send(&self, message: &Value) {
        write(&mut stdout().lock(), message);
    }

    fn notify(&self, method: &str, params: Value) {
        self.send(&json!({"jsonrpc": "2.0", "method": method, "params": params}));
    }

    fn handle(&mut self, method: &str, message: &Value) {
        let params = &message["params"];
        let uri = params["textDocument"]["uri"].as_str().unwrap_or_default().to_owned();
        match method {
            "initialized" => {
                self.notify("$/progress", json!({"token": "t", "value": {"kind": "begin", "title": "Reading"}}));
                self.notify("$/progress", json!({"token": "t", "value": {"kind": "end"}}));
                let items = json!({"items": [{"section": "python.analysis"}, {"section": "vtsls"}]});
                self.send(&json!({"jsonrpc": "2.0", "id": "c1", "method": "workspace/configuration", "params": items}));
                if self.name == "rust-analyzer" && self.config["loading"] != true {
                    let status = json!({"health": "warning", "quiescent": true, "message": "no manifest"});
                    self.notify("experimental/serverStatus", status);
                }
            }
            "textDocument/didOpen" => {
                self.documents.insert(uri.clone(), params["textDocument"]["text"].as_str().unwrap().to_owned());
                self.publish(&uri);
            }
            "textDocument/didChange" => {
                self.documents.insert(uri.clone(), params["contentChanges"][0]["text"].as_str().unwrap().to_owned());
                self.publish(&uri);
            }
            "textDocument/didClose" => {
                self.documents.remove(&uri);
            }
            _ => {}
        }
        let Some(id) = message.get("id").filter(|_| !method.is_empty()) else { return };
        let question = method.starts_with("textDocument/");
        let answer = if question && self.busy > 0 {
            self.busy -= 1;
            json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32801, "message": "content modified"}})
        } else {
            match self.answer(method, params, &uri) {
                Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
                Err(text) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32602, "message": text}}),
            }
        };
        self.send(&answer);
    }

    fn publish(&self, uri: &str) {
        if self.name != "tsc" {
            self.notify("textDocument/publishDiagnostics", json!({"uri": uri, "diagnostics": self.problems(uri)}));
        }
    }

    fn problems(&self, uri: &str) -> Vec<Value> {
        let word = if self.name == "ruff" { "LINT" } else { "BAD" };
        let found = self.find(&self.documents[uri], word);
        let problem = |range| {
            json!({"range": range, "severity": 1, "source": self.name, "code": "E1", "message": format!("{word} word"),
                "data": {"keep": 7}})
        };
        found.into_iter().map(problem).collect()
    }

    fn width(&self, text: &str) -> usize {
        match self.config["encoding"].as_str() {
            Some("utf-8") => text.len(),
            Some("utf-32") => text.chars().count(),
            _ => text.encode_utf16().count(),
        }
    }

    fn find(&self, text: &str, word: &str) -> Vec<Value> {
        let mut found = Vec::new();
        for (index, line) in text.lines().enumerate() {
            for (at, _) in line.match_indices(word) {
                let start = self.width(&line[..at]);
                let end = start + self.width(word);
                found.push(
                    json!({"start": {"line": index, "character": start}, "end": {"line": index, "character": end}}),
                );
            }
        }
        found
    }

    fn word(&self, params: &Value, uri: &str) -> String {
        let text = &self.documents[uri];
        let line = text.lines().nth(params["position"]["line"].as_u64().unwrap() as usize).unwrap_or_default();
        let column = params["position"]["character"].as_u64().unwrap() as usize;
        let byte =
            line.char_indices().map(|(at, _)| at).find(|at| self.width(&line[..*at]) == column).unwrap_or(line.len());
        let is_word = |c: char| c.is_alphanumeric();
        let start =
            line[..byte].rfind(|c| !is_word(c)).map_or(0, |at| at + line[at..].chars().next().unwrap().len_utf8());
        let end = line[byte..].find(|c| !is_word(c)).map_or(line.len(), |at| byte + at);
        line[start..end].to_owned()
    }

    fn answer(&self, method: &str, params: &Value, uri: &str) -> Result<Value, String> {
        let location = |uri: &str, range: &Value| json!({"uri": uri, "range": range});
        Ok(match method {
            "initialize" => self.abilities(),
            "textDocument/hover" => {
                let word = self.word(params, uri);
                json!({"contents": {"kind": "markdown", "value": format!("```ts\nlet {word}\n```\n---\nAbout {word}.")}})
            }
            "textDocument/definition" if self.word(params, uri) == "outside" => {
                let path = self.root.parent().unwrap().join("lib/outside.ts");
                let range = self.find(&fs::read_to_string(&path).unwrap(), "outside").remove(0);
                json!([location(&format!("file://{}", path.display()), &range), location("bundled:///a.ts", &range)])
            }
            "textDocument/definition" if self.config["defines"].is_string() => {
                let path = self.root.join(self.config["defines"].as_str().unwrap());
                let start = json!({"line": 0, "character": "export ".len()});
                location(&format!("file://{}", path.display()), &json!({"start": start, "end": start}))
            }
            "textDocument/definition" => {
                let range = self.find(&self.documents[uri], &self.word(params, uri)).remove(0);
                json!({"uri": uri, "range": range})
            }
            "textDocument/references" => {
                let word = self.word(params, uri);
                let mut texts = self.documents.clone();
                let other = self.root.join("other.ts");
                if let Ok(text) = fs::read_to_string(&other) {
                    texts.insert(format!("file://{}", other.display()), text);
                }
                let found = texts.iter().flat_map(|(uri, text)| {
                    self.find(text, &word).into_iter().map(|range| location(uri, &range)).collect::<Vec<_>>()
                });
                found.collect()
            }
            "textDocument/rename" => {
                if params["newName"] == "" {
                    return Err("the name is empty".into());
                }
                let found = self.find(&self.documents[uri], &self.word(params, uri));
                let edits: Vec<_> =
                    found.iter().map(|range| json!({"range": range, "newText": params["newName"]})).collect();
                json!({"documentChanges": [{"textDocument": {"uri": uri, "version": null}, "edits": edits}]})
            }
            "textDocument/completion" => json!({"isIncomplete": false, "items": [
                {"label": "alphabet", "sortText": "2", "kind": 6, "data": 1},
                {"label": "alpha", "sortText": "1", "kind": 3, "data": 2},
                {"label": "beta", "sortText": "0"},
            ]}),
            "completionItem/resolve" => {
                let mut item = params.clone();
                let start = json!({"line": 0, "character": 0});
                item["additionalTextEdits"] = json!([{"range": {"start": start, "end": start}, "newText": "import\n"}]);
                item
            }
            "textDocument/codeAction" => {
                if params["context"]["diagnostics"][0]["data"]["keep"] != 7 {
                    return Err("the diagnostic lost its data".into());
                }
                json!([
                    {"title": "Run a command", "command": "x"},
                    {"title": "Extract", "kind": "refactor.extract", "data": params["range"]},
                    {"title": "Say GOOD", "kind": "quickfix", "data": {"uri": uri, "range": params["range"]}},
                    {"title": "Erase", "kind": "quickfix", "isPreferred": true,
                        "edit": {"changes": {uri: [{"range": params["range"], "newText": ""}]}}},
                ])
            }
            "codeAction/resolve" => {
                let mut action = params.clone();
                let (uri, range) =
                    (action["data"]["uri"].as_str().unwrap().to_owned(), action["data"]["range"].clone());
                action["edit"] = json!({"changes": {uri: [{"range": range, "newText": "GOOD"}]}});
                action
            }
            "textDocument/formatting" => {
                let text: String = self.documents[uri].lines().map(|line| format!("{}\n", line.trim_end())).collect();
                let range = json!({"start": {"line": 0, "character": 0}, "end": {"line": 9999, "character": 0}});
                json!([{"range": range, "newText": text}])
            }
            "textDocument/diagnostic" => json!({"kind": "full", "items": self.problems(uri)}),
            "workspace/symbol" => {
                let range = json!({"start": {"line": 0, "character": 4}, "end": {"line": 0, "character": 5}});
                let inside = format!("file://{}", self.root.join("other.ts").display());
                json!([
                    {"name": params["query"], "kind": 12, "containerName": "shop", "location": location(&inside, &range)},
                    {"name": "far", "kind": 12, "location": location("file:///usr/far.ts", &range)},
                ])
            }
            _ => Value::Null,
        })
    }

    fn abilities(&self) -> Value {
        let mut answer = json!({"capabilities": {
            "textDocumentSync": {"openClose": true, "change": 2, "save": {"includeText": true}},
            "hoverProvider": true,
            "definitionProvider": true,
            "referencesProvider": true,
            "renameProvider": {"prepareProvider": true},
            "completionProvider": {"triggerCharacters": ["."], "resolveProvider": true},
            "codeActionProvider": {"resolveProvider": true},
            "documentFormattingProvider": !Path::new("no-format").exists(),
            "workspaceSymbolProvider": true,
            "diagnosticProvider": {"interFileDependencies": true},
        }});
        if let Some(encoding) = self.config["encoding"].as_str() {
            answer["capabilities"]["positionEncoding"] = json!(encoding);
        }
        answer
    }
}
