use crate::code::{Alias, Call, Code, DEFAULT};
use crate::import::Import;
use crate::part::Lang;
use crate::path::stem;
use crate::resolver::{Resolver, unit};
use crate::words::is_common;
use std::cell::RefCell;
use std::collections::HashMap;

/// A name can go through this number of files that only export it again.
const HOPS: usize = 3;
/// Methods of the languages. The name alone does not say which code has them.
const BUILT_IN: &[&str] = &[
    "append",
    "apply",
    "catch",
    "concat",
    "entries",
    "every",
    "exec",
    "filter",
    "finally",
    "flat",
    "forEach",
    "includes",
    "indexOf",
    "insert",
    "isoformat",
    "match",
    "matchAll",
    "padStart",
    "push",
    "raise_for_status",
    "reduce",
    "replace",
    "replaceAll",
    "reverse",
    "safeParse",
    "slice",
    "splice",
    "split",
    "startsWith",
    "strip",
    "then",
    "toISOString",
    "toLowerCase",
    "toString",
    "toUpperCase",
    "trim",
    "test",
];

/// One file of a version of the repository.
pub struct Known<'a> {
    /// The path in this version.
    pub path: &'a str,
    /// The path on the map.
    pub name: &'a str,
    pub lang: Lang,
    pub code: &'a Code,
    pub imports: &'a [Import],
    pub is_test: bool,
}

/// A function: its file, then its place in the file.
pub type Function = (usize, usize);

/// The files of one version. It finds the function behind a call.
pub struct Scope<'a> {
    resolver: &'a Resolver,
    pub files: Vec<Known<'a>>,
    /// The files of each module.
    units: HashMap<&'a str, Vec<usize>>,
    methods: HashMap<&'a str, Vec<Function>>,
}

/// The modules behind the imports of one file.
type Targets = RefCell<HashMap<(usize, String, Option<String>), Vec<usize>>>;

impl<'a> Scope<'a> {
    pub fn new(resolver: &'a Resolver, files: Vec<Known<'a>>) -> Self {
        let mut units: HashMap<&str, Vec<usize>> = HashMap::new();
        let mut methods: HashMap<&str, Vec<Function>> = HashMap::new();
        for (at, file) in files.iter().enumerate() {
            units.entry(unit(file.path, file.lang)).or_default().push(at);
            for (place, item) in file.code.items.iter().enumerate().filter(|(_, item)| item.owner.is_some()) {
                if !file.is_test {
                    methods.entry(&item.name).or_default().push((at, place));
                }
            }
        }
        Self { resolver, files, units, methods }
    }

    /// Each call of a file with the function that it reaches.
    pub fn calls(&self, from: usize) -> Vec<(&'a Call, Function)> {
        let known = Targets::default();
        let calls = self.files[from].code.calls.iter();
        calls.filter_map(|call| Some((call, self.find(from, call, &known)?))).collect()
    }

    /// The files that a file imports, with the line of the import.
    pub fn imports(&self, file: &Known<'a>) -> Vec<(&'a str, u32)> {
        let read = file.imports.iter().flat_map(|import| {
            let modules = self.resolver.targets(file.path, file.lang, import);
            modules.into_iter().map(move |module| (module, import.line))
        });
        read.filter_map(|(module, line)| {
            let at = *self.units.get(module.as_str())?.first()?;
            Some((self.files[at].name, line))
        })
        .collect()
    }

    fn find(&self, from: usize, call: &Call, known: &Targets) -> Option<Function> {
        match &call.object {
            None => self.function(from, &call.name, HOPS, known),
            Some(object) => self.method(from, call, object, known),
        }
    }

    /// The files that see the names of each other: the package in Go, the file itself in the other languages.
    fn near(&self, file: usize) -> impl Iterator<Item = usize> + '_ {
        let one = &self.files[file];
        let package = (one.lang == Lang::Go).then(|| self.units.get(unit(one.path, one.lang))).flatten();
        std::iter::once(file).chain(package.into_iter().flatten().copied().filter(move |at| *at != file))
    }

    fn item(&self, file: usize, owner: Option<&str>, name: &str) -> Option<Function> {
        let items = &self.files[file].code.items;
        items.iter().position(|item| item.name == name && item.owner.as_deref() == owner).map(|place| (file, place))
    }

    fn function(&self, file: usize, name: &str, hops: usize, known: &Targets) -> Option<Function> {
        let here = |at| self.item(at, None, name).or_else(|| self.item(at, Some(name), "__init__"));
        if let Some(found) = self.near(file).find_map(here) {
            return Some(found);
        }
        let hops = hops.checked_sub(1)?;
        let names = self.files[file].code.names.iter();
        names.filter(|alias| alias.local == name || (alias.local == "*" && name != DEFAULT)).find_map(|alias| {
            if alias.spec.is_empty() {
                return alias.real.as_deref().filter(|real| *real != name).and_then(|real| self.item(file, None, real));
            }
            let real = if alias.local == "*" { name } else { alias.real.as_deref()? };
            self.targets(file, alias, known).into_iter().find_map(|target| self.function(target, real, hops, known))
        })
    }

    fn method(&self, from: usize, call: &Call, object: &str, known: &Targets) -> Option<Function> {
        let file = &self.files[from];
        let inside = file.code.at(call.line).and_then(|at| file.code.items[at].owner.as_deref());
        let is_self = matches!(object, "this" | "self" | "cls") || (file.lang == Lang::Go && object.len() < 3);
        if let Some(owner) = inside.filter(|_| is_self)
            && let Some(found) = self.near(from).find_map(|at| self.item(at, Some(owner), &call.name))
        {
            return Some(found);
        }
        let in_files = |files: Vec<usize>, real: Option<&str>| {
            let of_class = real.and_then(|real| files.iter().find_map(|at| self.item(*at, Some(real), &call.name)));
            let is_module = |at: &&usize| real.is_none_or(|real| stem(self.files[**at].path) == real);
            of_class
                .or_else(|| files.iter().filter(is_module).find_map(|at| self.function(*at, &call.name, HOPS, known)))
        };
        let names = file.code.names.iter().filter(|alias| alias.local == object && !alias.spec.is_empty());
        names
            .map(|alias| in_files(self.targets(from, alias, known), alias.real.as_deref()))
            .find(Option::is_some)
            .flatten()
            .or_else(|| self.near(from).find_map(|at| self.item(at, Some(object), &call.name)))
            .or_else(|| self.guess(object, &call.name))
    }

    /// The only method with this name. A name that many classes have needs an object that looks like its class.
    fn guess(&self, object: &str, name: &str) -> Option<Function> {
        let methods = self.methods.get(name)?;
        let owner =
            |(file, place): &Function| self.files[*file].code.items[*place].owner.as_deref().unwrap_or_default();
        let looks = methods.iter().filter(|method| is_like(object, owner(method)));
        if let [one] = looks.collect::<Vec<_>>().as_slice() {
            return Some(**one);
        }
        let is_usual = is_common(name, 0) || BUILT_IN.contains(&name) || name == "constructor";
        match methods.as_slice() {
            [one] if !is_usual => Some(*one),
            _ => None,
        }
    }

    fn targets(&self, file: usize, alias: &Alias, known: &Targets) -> Vec<usize> {
        let key = (file, alias.spec.clone(), alias.real.clone());
        if let Some(found) = known.borrow().get(&key) {
            return found.clone();
        }
        let one = &self.files[file];
        let modules = targets(self.resolver, one.path, one.lang, alias);
        let files = modules.iter().filter_map(|module| self.units.get(module.as_str())).flatten().copied();
        let files: Vec<usize> = files.filter(|at| !self.files[*at].is_test).collect();
        known.borrow_mut().insert(key, files.clone());
        files
    }
}

/// The modules that can hold a name of an import.
pub fn targets(resolver: &Resolver, path: &str, lang: Lang, alias: &Alias) -> Vec<String> {
    let names = alias.real.iter().filter(|_| lang == Lang::Python).cloned().collect();
    resolver.targets(path, lang, &Import { spec: alias.spec.clone(), names, line: 0 })
}

/// `store` and `pageStore` look like `PageStore`.
fn is_like(object: &str, owner: &str) -> bool {
    let word = |text: &str| text.replace('_', "").to_ascii_lowercase();
    let (object, owner) = (word(object), word(owner));
    object.len() >= 3
        && owner.len() >= 3
        && (owner.ends_with(&object) || owner.starts_with(&object) || object.ends_with(&owner))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code;
    use crate::part::by_name;
    use crate::source::{Memory, Source};
    use crate::syntax::parse;

    /// The calls of a file, as `line > file#function`.
    fn calls(files: &[(&str, &str)], from: &str) -> Vec<String> {
        let source = Memory::new(files.iter().copied());
        let resolver = Resolver::new(&source, &source.files());
        let read: Vec<(&str, Lang, Code)> = files
            .iter()
            .filter_map(|(path, text)| {
                let lang = by_name(path)?;
                Some((*path, lang, code::read_tree(lang, parse(lang, text)?.root_node(), text)))
            })
            .collect();
        let known = read.iter().map(|(path, lang, code)| Known {
            path,
            name: path,
            lang: *lang,
            code,
            imports: &[],
            is_test: false,
        });
        let scope = Scope::new(&resolver, known.collect());
        let at = scope.files.iter().position(|file| file.path == from).expect("the file is in the list");
        let said = |(call, (file, place)): (&Call, Function)| {
            let file = &scope.files[file];
            format!("{} > {}#{}", call.line, file.path, file.code.items[place].label())
        };
        scope.calls(at).into_iter().map(said).collect()
    }

    #[test]
    fn the_calls_of_a_typescript_file() {
        let files = [
            (
                "web/page.ts",
                "import read, { cut as split } from '../text'\nimport * as api from '../api'\nimport { Store } from '../store'\nfunction show(pages: Store) {\n  split(1)\n  read()\n  api.load()\n  new Store()\n  own()\n  pages.findBySpace(1)\n  rows.filter(own)\n  unknown.trim()\n}\nfunction own() {}\n",
            ),
            ("text/index.ts", "export * from './cut'\nexport { default } from './read'\n"),
            ("text/cut.ts", "export const cut = () => 1\n"),
            ("text/read.ts", "function all() {}\nexport default all\n"),
            ("api.ts", "export function load() {}\n"),
            ("store.ts", "export class Store {\n  constructor() {}\n  findBySpace() { this.trim() }\n  trim() {}\n}\n"),
        ];
        assert_eq!(
            calls(&files, "web/page.ts"),
            [
                "5 > text/cut.ts#cut",
                "6 > text/read.ts#all",
                "7 > api.ts#load",
                "8 > store.ts#Store.constructor",
                "9 > web/page.ts#own",
                "10 > store.ts#Store.findBySpace",
                "11 > web/page.ts#own",
            ]
        );
        assert_eq!(calls(&files, "store.ts"), ["3 > store.ts#Store.trim"]);
    }

    #[test]
    fn the_calls_of_a_python_file() {
        let files = [
            ("pages/__init__.py", "from .api import fetch\n"),
            ("pages/api.py", "def fetch(): ...\nclass Client:\n    def __init__(self): ...\n    def get(self): ...\n"),
            (
                "run.py",
                "from pages import fetch, api\nfrom pages.api import Client\nimport pages.api\n\ndef run(client, row):\n    fetch()\n    api.fetch()\n    Client()\n    client.get()\n    row.get()\n",
            ),
        ];
        assert_eq!(
            calls(&files, "run.py"),
            [
                "6 > pages/api.py#fetch",
                "7 > pages/api.py#fetch",
                "8 > pages/api.py#Client.__init__",
                "9 > pages/api.py#Client.get",
            ]
        );
    }

    #[test]
    fn the_calls_of_a_go_file() {
        let files = [
            ("go.mod", "module example.test/app\n"),
            (
                "web/server.go",
                "package web\n\nimport \"example.test/app/store\"\n\nfunc (s *Server) Show() {\n\tstore.Open()\n\ts.render()\n\tlisten()\n\ts.store.Save()\n}\n",
            ),
            ("web/render.go", "package web\n\nfunc (s *Server) render() {}\nfunc listen() {}\n"),
            ("store/pg.go", "package store\n\nfunc Open() {}\nfunc (s *Store) Save() {}\n"),
        ];
        assert_eq!(
            calls(&files, "web/server.go"),
            [
                "6 > store/pg.go#Open",
                "7 > web/render.go#Server.render",
                "8 > web/render.go#listen",
                "9 > store/pg.go#Store.Save",
            ]
        );
    }

    #[test]
    fn two_files_that_export_each_other_do_not_loop() {
        let files =
            [("a.ts", "export * from './b'\nimport { gone } from './b'\ngone()\n"), ("b.ts", "export * from './a'\n")];
        assert!(calls(&files, "a.ts").is_empty());
    }
}
