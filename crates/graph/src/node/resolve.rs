use super::jsonc;
use crate::path::{ancestors, extension, file_name, join, parent};
use crate::source::Source;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

const EXTENSIONS: &[&str] = &[".ts", ".tsx", ".d.ts", ".js", ".jsx", ".vue", ".mts", ".cts", ".mjs", ".cjs"];

/// Folders of built files. A package names them as its entry, and the sources are in `src`.
const BUILT: &[&str] = &["dist", "lib", "build", "out", "esm", "cjs"];

/// Finds the file behind an import of TypeScript, JavaScript or Vue.
#[derive(Default)]
pub struct Resolver {
    configs: HashMap<String, Config>,
    packages: HashMap<String, Package>,
    package_folders: HashSet<String>,
}

#[derive(Default, Clone)]
struct Config {
    base: Option<String>,
    paths: Vec<Alias>,
}

#[derive(Clone)]
struct Alias {
    prefix: String,
    /// `None` if the pattern has no star. Then the import must be equal to the prefix.
    suffix: Option<String>,
    targets: Vec<String>,
}

struct Package {
    folder: String,
    entries: Vec<String>,
    exports: Value,
}

impl Resolver {
    pub fn new(source: &dyn Source, files: &[String]) -> Self {
        let mut resolver = Self::default();
        let mut configs: HashMap<&str, Vec<&str>> = HashMap::new();
        for path in files {
            let name = file_name(path);
            if name == "package.json" {
                resolver.add_package(source, path);
            } else if (name.starts_with("tsconfig") || name.starts_with("jsconfig")) && name.ends_with(".json") {
                configs.entry(parent(path)).or_default().push(path);
            }
        }
        for (folder, mut paths) in configs {
            paths.sort_by_key(|path| (!matches!(file_name(path), "tsconfig.json" | "jsconfig.json"), *path));
            let mut read = paths.into_iter().map(|path| resolver.config(source, path, 0));
            if let Some(config) = read.find(|config| config.base.is_some() || !config.paths.is_empty()) {
                resolver.configs.insert(folder.into(), config);
            }
        }
        resolver
    }

    fn add_package(&mut self, source: &dyn Source, path: &str) {
        let folder = parent(path);
        self.package_folders.insert(folder.into());
        let Some(mut package) = source.read(path).and_then(|text| jsonc::parse(&text)) else { return };
        let Some(name) = package["name"].as_str().map(str::to_owned) else { return };
        let exports = package["exports"].take();
        let mut entries = Vec::new();
        strings(exports.get(".").unwrap_or(&exports), &mut entries);
        for key in ["source", "types", "typings", "module", "main"] {
            entries.extend(package[key].as_str().map(str::to_owned));
        }
        self.packages.insert(name, Package { folder: folder.into(), entries, exports });
    }

    fn config(&self, source: &dyn Source, path: &str, depth: usize) -> Config {
        const MAX_DEPTH: usize = 8;
        let Some(value) = source.read(path).and_then(|text| jsonc::parse(&text)) else { return Config::default() };
        let folder = parent(path);
        let parents = match &value["extends"] {
            Value::String(one) => vec![one.as_str()],
            Value::Array(many) => many.iter().filter_map(Value::as_str).collect(),
            _ => Vec::new(),
        };
        let mut config = Config::default();
        for name in parents.into_iter().filter(|_| depth < MAX_DEPTH) {
            if let Some(path) = self.extended(source, folder, name) {
                let inherited = self.config(source, &path, depth + 1);
                config.base = inherited.base.or(config.base);
                if !inherited.paths.is_empty() {
                    config.paths = inherited.paths;
                }
            }
        }
        let options = &value["compilerOptions"];
        if let Some(base) = options["baseUrl"].as_str().and_then(|base| join(folder, base)) {
            config.base = Some(base);
        }
        if let Some(paths) = options["paths"].as_object() {
            let base = config.base.as_deref().unwrap_or(folder);
            config.paths = paths.iter().map(|(pattern, targets)| Alias::new(pattern, targets, base)).collect();
            config.paths.sort_by_key(|alias| (alias.suffix.is_some(), std::cmp::Reverse(alias.prefix.len())));
        }
        config
    }

    fn extended(&self, source: &dyn Source, folder: &str, name: &str) -> Option<String> {
        let path = if name.starts_with('.') {
            join(folder, name)?
        } else {
            let (package, rest) = split_package(name);
            let folder = &self.packages.get(package)?.folder;
            join(folder, if rest.is_empty() { "tsconfig.json" } else { rest })?
        };
        [path.clone(), format!("{path}.json"), format!("{path}/tsconfig.json")]
            .into_iter()
            .find(|path| source.read(path).is_some())
    }

    pub fn resolve(&self, files: &HashSet<String>, from: &str, spec: &str) -> Option<String> {
        let spec = spec.split('?').next().unwrap_or(spec);
        if spec.starts_with('.') {
            return file(files, &join(parent(from), spec)?);
        }
        if spec.is_empty() || spec.starts_with('/') || spec.contains(':') {
            return None;
        }
        self.by_config(files, from, spec)
            .or_else(|| self.by_package(files, spec))
            .or_else(|| self.by_usual_alias(files, from, spec))
    }

    /// The names that reach a file without a word of its path, for each of these files.
    pub fn exact_names(&self, files: &HashSet<String>) -> HashMap<String, Vec<String>> {
        let mut names: HashMap<String, Vec<String>> = HashMap::new();
        let aliases = self.configs.values().flat_map(|config| &config.paths).filter(|alias| alias.suffix.is_none());
        for alias in aliases {
            if let Some(path) = alias.targets.iter().find_map(|target| file(files, target)) {
                names.entry(path).or_default().push(alias.prefix.clone());
            }
        }
        for name in self.packages.keys() {
            if let Some(path) = self.by_package(files, name) {
                names.entry(path).or_default().push(name.clone());
            }
        }
        names
    }

    fn by_config(&self, files: &HashSet<String>, from: &str, spec: &str) -> Option<String> {
        let config = ancestors(from).find_map(|folder| self.configs.get(folder))?;
        let aliased = config.paths.iter().filter_map(|alias| alias.targets(spec)).flatten();
        let based = config.base.iter().filter_map(|base| join(base, spec));
        aliased.chain(based).find_map(|path| file(files, &path))
    }

    fn by_package(&self, files: &HashSet<String>, spec: &str) -> Option<String> {
        let (name, rest) = split_package(spec);
        let package = self.packages.get(name)?;
        let entries = if rest.is_empty() { package.entries.clone() } else { package.exported(rest) };
        let written = entries.iter().filter_map(|entry| join(&package.folder, entry));
        let built = entries.iter().filter_map(|entry| join(&package.folder, &source_of(entry)?));
        let usual = match rest {
            "" => ["src/index".to_string(), "index".to_string()],
            _ => [rest.to_string(), format!("src/{rest}")],
        };
        let usual = usual.iter().filter_map(|path| join(&package.folder, path));
        written.chain(built).chain(usual).find_map(|path| file(files, &path))
    }

    /// `@/x` and `~/x` are the sources of the nearest package in Vue and Nuxt, without any configuration.
    fn by_usual_alias(&self, files: &HashSet<String>, from: &str, spec: &str) -> Option<String> {
        let rest = spec.strip_prefix("@/").or_else(|| spec.strip_prefix("~/"))?;
        let root = ancestors(from).find(|folder| self.package_folders.contains(*folder)).unwrap_or("");
        [format!("src/{rest}"), rest.to_string()].iter().find_map(|path| file(files, &join(root, path)?))
    }
}

impl Alias {
    fn new(pattern: &str, targets: &Value, base: &str) -> Self {
        let (prefix, suffix) = match pattern.split_once('*') {
            Some((prefix, suffix)) => (prefix.into(), Some(suffix.into())),
            None => (pattern.into(), None),
        };
        let targets = targets.as_array().into_iter().flatten().filter_map(Value::as_str);
        Self { prefix, suffix, targets: targets.filter_map(|target| join(base, target)).collect() }
    }

    fn targets(&self, spec: &str) -> Option<Vec<String>> {
        let rest = spec.strip_prefix(&self.prefix)?;
        let star = match &self.suffix {
            Some(suffix) => rest.strip_suffix(suffix.as_str())?,
            None if rest.is_empty() => "",
            None => return None,
        };
        Some(self.targets.iter().map(|target| target.replacen('*', star, 1)).collect())
    }
}

impl Package {
    fn exported(&self, rest: &str) -> Vec<String> {
        let mut found = Vec::new();
        let wanted = format!("./{rest}");
        for (key, value) in self.exports.as_object().into_iter().flatten() {
            let star = match key.split_once('*') {
                Some((prefix, suffix)) => {
                    wanted.strip_prefix(prefix).and_then(|rest| rest.strip_suffix(suffix)).unwrap_or_default()
                }
                None => "",
            };
            if *key == wanted || !star.is_empty() {
                let mut entries = Vec::new();
                strings(value, &mut entries);
                found.extend(entries.into_iter().map(|entry| entry.replacen('*', star, 1)));
            }
        }
        found
    }
}

fn split_package(spec: &str) -> (&str, &str) {
    let skip = if spec.starts_with('@') { spec.find('/').map_or(spec.len(), |at| at + 1) } else { 0 };
    match spec[skip..].find('/') {
        Some(at) => (&spec[..skip + at], &spec[skip + at + 1..]),
        None => (spec, ""),
    }
}

fn strings(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::String(text) => out.push(text.clone()),
        Value::Array(many) => many.iter().for_each(|value| strings(value, out)),
        Value::Object(many) => {
            many.iter().filter(|(key, _)| !key.starts_with('.')).for_each(|(_, value)| strings(value, out));
        }
        _ => {}
    }
}

/// `dist/api/index.js` comes from `src/api/index`.
fn source_of(entry: &str) -> Option<String> {
    let mut parts: Vec<&str> = entry.trim_start_matches("./").split('/').collect();
    let built = parts.iter().take_while(|part| BUILT.contains(part)).count();
    if built == 0 {
        return None;
    }
    parts.splice(..built, ["src"]);
    let path = parts.join("/");
    let path = path.strip_suffix(".d.ts").unwrap_or(&path);
    Some(path.strip_suffix(&format!(".{}", extension(path))).unwrap_or(path).into())
}

fn file(files: &HashSet<String>, path: &str) -> Option<String> {
    if files.contains(path) {
        return Some(path.into());
    }
    // With ESM, TypeScript imports `./a.js` for the file `a.ts`.
    for (written, real) in [(".js", ".ts"), (".js", ".tsx"), (".jsx", ".tsx"), (".mjs", ".mts"), (".cjs", ".cts")] {
        if let Some(stem) = path.strip_suffix(written) {
            let path = format!("{stem}{real}");
            if files.contains(&path) {
                return Some(path);
            }
        }
    }
    let direct = EXTENSIONS.iter().map(|extension| format!("{path}{extension}"));
    let folder = if path.is_empty() { String::new() } else { format!("{path}/") };
    let index = EXTENSIONS.iter().map(|extension| format!("{folder}index{extension}"));
    direct.chain(index).find(|path| files.contains(path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::Memory;

    struct Repo {
        files: HashSet<String>,
        resolver: Resolver,
    }

    fn repo(files: &[(&str, &str)]) -> Repo {
        let source = Memory::new(files.iter().copied());
        let paths = source.files();
        Repo { resolver: Resolver::new(&source, &paths), files: paths.into_iter().collect() }
    }

    impl Repo {
        fn find(&self, from: &str, spec: &str) -> Option<String> {
            self.resolver.resolve(&self.files, from, spec)
        }
    }

    #[test]
    fn relative_imports_find_extensions_and_index_files() {
        let repo = repo(&[
            ("src/a.ts", ""),
            ("src/b.tsx", ""),
            ("src/c/index.ts", ""),
            ("src/card.vue", ""),
            ("src/d.js", ""),
            ("src/types.d.ts", ""),
            ("index.ts", ""),
        ]);
        for (from, spec, expected) in [
            ("src/a.ts", "./b", Some("src/b.tsx")),
            ("src/a.ts", "./c", Some("src/c/index.ts")),
            ("src/a.ts", "./c/", Some("src/c/index.ts")),
            ("src/c/index.ts", "../a", Some("src/a.ts")),
            ("src/c/index.ts", "../a.js", Some("src/a.ts")),
            ("src/a.ts", "./d.js", Some("src/d.js")),
            ("src/a.ts", "./card.vue", Some("src/card.vue")),
            ("src/a.ts", "./types", Some("src/types.d.ts")),
            ("src/a.ts", "./card.vue?raw", Some("src/card.vue")),
            ("src/a.ts", "..", Some("index.ts")),
            ("src/a.ts", "./missing", None),
            ("src/a.ts", "../../outside", None),
            ("src/a.ts", "react", None),
            ("src/a.ts", "node:fs", None),
        ] {
            assert_eq!(repo.find(from, spec).as_deref(), expected, "{spec} from {from}");
        }
    }

    #[test]
    fn a_file_wins_over_a_folder_with_the_same_name() {
        let repo = repo(&[("a.ts", ""), ("b.ts", ""), ("b/index.ts", "")]);
        assert_eq!(repo.find("a.ts", "./b").as_deref(), Some("b.ts"));
    }

    #[test]
    fn tsconfig_paths_with_comments_and_base_url() {
        let repo = repo(&[
            (
                "web/tsconfig.json",
                "{\n  // aliases\n  \"compilerOptions\": { \"baseUrl\": \".\", \"paths\": {\n    \"@/*\": [\"src/*\"],\n    \"@/special/*\": [\"src/other/*\"],\n    \"config\": [\"src/config/main.ts\"],\n  } }\n}",
            ),
            ("web/src/api/client.ts", ""),
            ("web/src/other/x.ts", ""),
            ("web/src/config/main.ts", ""),
            ("web/shared/y.ts", ""),
            ("web/src/pages/home.ts", ""),
            ("src/api/client.ts", ""),
        ]);
        let from = "web/src/pages/home.ts";
        assert_eq!(repo.find(from, "@/api/client").as_deref(), Some("web/src/api/client.ts"));
        assert_eq!(repo.find(from, "@/special/x").as_deref(), Some("web/src/other/x.ts"));
        assert_eq!(repo.find(from, "config").as_deref(), Some("web/src/config/main.ts"));
        assert_eq!(repo.find(from, "shared/y").as_deref(), Some("web/shared/y.ts"));
        let names = repo.resolver.exact_names(&repo.files);
        assert_eq!(names, HashMap::from([("web/src/config/main.ts".to_string(), vec!["config".to_string()])]));
    }

    #[test]
    fn paths_without_base_url_start_at_the_folder_of_the_file() {
        let repo = repo(&[
            ("tsconfig.base.json", r##"{ "compilerOptions": { "paths": { "#lib/*": ["./packages/lib/*"] } } }"##),
            ("app/tsconfig.json", r#"{ "extends": "../tsconfig.base" }"#),
            ("app/main.ts", ""),
            ("packages/lib/text.ts", ""),
        ]);
        assert_eq!(repo.find("app/main.ts", "#lib/text").as_deref(), Some("packages/lib/text.ts"));
    }

    #[test]
    fn the_paths_can_be_in_a_second_file_of_the_folder() {
        let repo = repo(&[
            ("tsconfig.json", r#"{ "files": [], "references": [{ "path": "./tsconfig.app.json" }] }"#),
            ("tsconfig.app.json", r#"{ "compilerOptions": { "paths": { "$ui/*": ["./src/ui/*"] } } }"#),
            ("src/main.ts", ""),
            ("src/ui/button.vue", ""),
        ]);
        assert_eq!(repo.find("src/main.ts", "$ui/button.vue").as_deref(), Some("src/ui/button.vue"));
    }

    #[test]
    fn a_tsconfig_that_extends_itself_stops() {
        let repo = repo(&[("tsconfig.json", r#"{ "extends": "./tsconfig.json" }"#), ("a.ts", "")]);
        assert_eq!(repo.find("a.ts", "b"), None);
    }

    #[test]
    fn packages_of_the_workspace() {
        let repo = repo(&[
            ("packages/core/package.json", r#"{ "name": "@team/core", "main": "dist/main.js" }"#),
            ("packages/core/src/main.ts", ""),
            ("packages/core/src/text/split.ts", ""),
            (
                "packages/ui/package.json",
                r#"{ "name": "ui-kit", "exports": { ".": { "import": "./entry.js" }, "./icons/*": "./src/icons/*.ts" } }"#,
            ),
            ("packages/ui/entry.ts", ""),
            ("packages/ui/src/icons/add.ts", ""),
            ("packages/plain/package.json", r#"{ "name": "plain" }"#),
            ("packages/plain/src/index.ts", ""),
            ("app/main.ts", ""),
        ]);
        for (spec, expected) in [
            ("@team/core", Some("packages/core/src/main.ts")),
            ("@team/core/text/split", Some("packages/core/src/text/split.ts")),
            ("ui-kit", Some("packages/ui/entry.ts")),
            ("ui-kit/icons/add", Some("packages/ui/src/icons/add.ts")),
            ("plain", Some("packages/plain/src/index.ts")),
            ("@team/other", None),
        ] {
            assert_eq!(repo.find("app/main.ts", spec).as_deref(), expected, "{spec}");
        }
    }

    #[test]
    fn the_usual_alias_of_vue_needs_no_configuration() {
        let repo =
            repo(&[("shop/package.json", "{}"), ("shop/src/store/cart.js", ""), ("shop/src/views/Home.vue", "")]);
        assert_eq!(repo.find("shop/src/views/Home.vue", "@/store/cart").as_deref(), Some("shop/src/store/cart.js"));
    }
}
