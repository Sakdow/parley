use crate::{
    place::{folder_of, normal},
    tree::Tree,
};
use ignore::gitignore::{Gitignore, GitignoreBuilder};
use regex::Regex;
use std::{
    collections::{BTreeMap, HashSet},
    path::Path,
    sync::LazyLock,
};

/// Folders that a build makes.
const OUTPUTS: &[&str] = &["bin", "build", "coverage", "dist", "out", "target", "tmp"];

const CODE: &[&str] = &[
    "py", "pyi", "ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs", "go", "rs", "rb", "php", "java", "kt", "swift",
    "c", "h", "cc", "cpp", "hpp", "cs", "sh", "bash", "zsh", "fish", "sql", "css", "scss", "less", "vue", "svelte",
    "astro", "proto", "graphql", "tf", "ex", "exs", "lua", "scala",
];
const DATA: &[&str] = &["md", "mdx", "rst", "txt", "json", "yaml", "yml", "toml", "ini", "cfg", "csv", "xml", "html"];

/// A line with one of these words can speak of a file that does not exist yet, that a command makes, or that is gone.
static UNSURE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?ix)\b(creat\w*|generate[sd]?|generating|produc\w*|writes?|output\w*|export\w*|build\sartifacts?|remov\w*|delete[sd]?|deleting
        |deprecated|no\slonger|not\sexist|missing|never|don['’]t|do\snot|must\snot|avoid|instead\sof|optional\w*|if\sany
        |emits?|dumps?|gone|if\s(it\s|they\s)?(exists?|present)|for\sexample|example|such\sas|like|copy|copies|rename\w*|new|temporary
        |ignored?|disparu\w*|cr[ée]e\w*|g[ée]n[éè]r\w*|[ée]crit\w*|supprim\w*|obsol[èe]te\w*|existe\spas|par\sex[a-z]+|comme
        |jamais|[ée]vit\w*|ne\spas|optionnel\w*|copi\w*|renomm\w*|nouveau|nouvelle|ignore?[ée]\w*|temporaire)\b
        |\be\.g\.|\bex\.|n['’]t\sexist|\bau\slieu\b",
    )
    .expect("a valid expression")
});
/// A step that asks for a new file.
static NEW_FILE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(add an?|ajout\w* une?) `").expect("a valid expression"));
static FOLDER_WORD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(folders?|director(?:y|ies)|dossiers?|r[ée]pertoires?|packages?|modules?)\b")
        .expect("a valid expression")
});
static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\]\(([^)\s]+)\)").expect("a valid expression"));
static SUFFIX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(#.*|::.*|:\d+(?:[-:,]\d+)*)$").expect("a valid expression"));

/// The files of the repository, to find if a cited path exists.
pub(super) struct Paths<'a> {
    root: &'a Path,
    tree: &'a Tree,
    names: HashSet<&'a str>,
    folders: HashSet<&'a str>,
    /// The folder of each `.gitignore`, with its patterns.
    ignored: BTreeMap<&'a str, Gitignore>,
}

impl<'a> Paths<'a> {
    pub fn new(root: &'a Path, tree: &'a Tree) -> Self {
        let last = |path: &'a String| path.rsplit('/').next().unwrap_or(path);
        let ignores = tree.files.iter().filter(|file| last(file) == ".gitignore").map(|file| folder_of(file));
        let ignored = ignores.chain([""]).map(|folder| (folder, ignored_in(root, folder))).collect();
        Self {
            root,
            tree,
            names: tree.files.iter().map(last).collect(),
            folders: tree.folders.iter().map(last).collect(),
            ignored,
        }
    }

    /// The cited files that do not exist. `plain` is the line without its code spans.
    pub fn missing(&self, line: &str, plain: &str, bases: &[&str]) -> Vec<String> {
        let plain = LINK.replace_all(plain, "] ");
        if UNSURE.is_match(&plain) || NEW_FILE.is_match(line) {
            return Vec::new();
        }
        let folder_line = FOLDER_WORD.is_match(&plain);
        let spans = crate::markdown::spans(line).into_iter().map(|span| (span, true));
        let links = LINK.captures_iter(line).filter_map(|found| found.get(1)).map(|target| (target.as_str(), true));
        let words = plain.split_whitespace().filter(|word| word.contains('/')).map(|word| (word, false));
        let mut out = Vec::new();
        for (text, coded) in spans.chain(links).chain(words) {
            let Some(path) = clean(text) else { continue };
            let kind = Kind::of(path);
            let checked = match (kind, path.contains('/')) {
                (Kind::Code, true) => self.knows_start(path, bases) || self.folders.contains(first(path)),
                (Kind::Code, false) => coded && !is_product(path),
                (Kind::Data, true) => self.knows_start(path, bases),
                (Kind::Folder, true) => {
                    coded
                        && (path.ends_with('/') || folder_line)
                        && path.trim_end_matches('/').contains('/')
                        && self.knows_start(path, bases)
                }
                _ => false,
            };
            if checked && !self.exists(path, bases) && !out.iter().any(|known| known == path) {
                out.push(path.to_string());
            }
        }
        out
    }

    /// A path that a command runs or reads.
    pub fn missing_argument(&self, text: &str, bases: &[&str]) -> Option<String> {
        let path = clean(text)?;
        (Kind::of(path) == Kind::Code && !self.exists(path, bases)).then(|| path.to_string())
    }

    /// A script that a command starts with its path, for example `./dev`.
    pub fn missing_program(&self, text: &str, bases: &[&str]) -> bool {
        clean(text).is_some_and(|path| !self.exists(path, bases))
    }

    fn exists(&self, path: &str, bases: &[&str]) -> bool {
        let path = path.trim_end_matches('/');
        let mut outside = false;
        for base in bases {
            match normal(&Path::new(base).join(path)) {
                Some(full) => {
                    if self.root.join(&full).exists() || self.is_ignored(&full) {
                        return true;
                    }
                }
                None => outside = true,
            }
        }
        let short = path.trim_start_matches("./");
        if outside || short.starts_with("..") || self.is_output(short) {
            return true;
        }
        if !short.contains('/') {
            return self.names.contains(short)
                || self.twin(short).is_some_and(|twin| self.names.contains(twin.as_str()));
        }
        let ends = |known: &String, path: &str| {
            known.strip_suffix(path).is_some_and(|rest| rest.is_empty() || rest.ends_with('/'))
        };
        let twin = self.twin(short);
        self.tree
            .files
            .iter()
            .chain(&self.tree.folders)
            .any(|known| ends(known, short) || twin.as_ref().is_some_and(|twin| ends(known, twin)))
    }

    /// A TypeScript project cites `a.js` for the file `a.ts`.
    fn twin(&self, path: &str) -> Option<String> {
        path.strip_suffix(".js")
            .map(|stem| format!("{stem}.ts"))
            .or_else(|| path.strip_suffix(".jsx").map(|s| format!("{s}.tsx")))
    }

    fn is_ignored(&self, path: &Path) -> bool {
        path.ancestors().skip(1).any(|folder| {
            let patterns = folder.to_str().and_then(|folder| self.ignored.get(folder));
            let inner = path.strip_prefix(folder).unwrap_or(path);
            patterns.is_some_and(|patterns| {
                [true, false].iter().any(|is_dir| patterns.matched_path_or_any_parents(inner, *is_dir).is_ignore())
            })
        })
    }

    /// A build makes this path.
    pub fn is_output(&self, path: &str) -> bool {
        let start = first(path);
        path.contains('/') && OUTPUTS.contains(&start) && !self.folders.contains(start)
    }

    /// The first folder of the path exists, so the path is about this repository.
    fn knows_start(&self, path: &str, bases: &[&str]) -> bool {
        let first = first(path);
        !first.is_empty() && bases.iter().any(|base| self.root.join(base).join(first).is_dir())
    }
}

fn ignored_in(root: &Path, folder: &str) -> Gitignore {
    let mut patterns = GitignoreBuilder::new(root.join(folder));
    patterns.add(root.join(folder).join(".gitignore"));
    if folder.is_empty() {
        patterns.add(root.join(".git/info/exclude"));
    }
    patterns.build().unwrap_or_else(|_| Gitignore::empty())
}

fn first(path: &str) -> &str {
    path.trim_start_matches("./").split('/').next().unwrap_or_default()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Code,
    Data,
    Folder,
    Other,
}

impl Kind {
    fn of(path: &str) -> Self {
        let name = path.rsplit('/').next().unwrap_or(path);
        match name.rsplit_once('.') {
            _ if name.starts_with('.') => Self::Other,
            // `_test.go` alone is the end of a name.
            _ if name.starts_with('_') && name == path => Self::Other,
            Some((_, ext)) if CODE.contains(&ext) => Self::Code,
            Some((_, ext)) if DATA.contains(&ext) => Self::Data,
            Some(_) => Self::Other,
            None => Self::Folder,
        }
    }
}

/// The path in a text, or `None` if the text does not look like a path of this repository.
fn clean(text: &str) -> Option<&str> {
    let text = text.trim().trim_matches(['"', '\'', '(', ')', '*', '«', '»']).trim_end_matches(['.', ',', ';', ':']);
    let text = SUFFIX.find(text).map_or(text, |found| &text[..found.start()]);
    let strange = |c: char| c.is_whitespace() || "*?{}<>$|&=,;\"'`()\\!%@~^:…".contains(c) || c.is_control();
    let plain = text.len() >= 4
        && text.len() <= 200
        && !text.contains(strange)
        && !text.starts_with(['/', '-', '+', '#'])
        && !text.contains("//")
        && !text.contains("...");
    let mut parts = text.split('/').filter(|part| *part != "." && *part != "..");
    let host =
        text.contains('/') && parts.clone().next().is_some_and(|first| first.contains('.') && !first.starts_with('.'));
    (plain && !host && !parts.any(is_placeholder)).then_some(text)
}

fn is_placeholder(part: &str) -> bool {
    let stem = part.split('.').next().unwrap_or(part).to_lowercase();
    let generic =
        ["foo", "bar", "baz", "qux", "path", "xxx", "yyy", "filename", "module", "your", "example", "examplefile"];
    generic.contains(&stem.as_str())
        || ["my-", "my_", "your-", "your_", "some-", "some_", "example-", "example_"]
            .iter()
            .any(|start| stem.starts_with(start))
        || ["XX", "NNN", "YYYY", "xxx"].iter().any(|mark| part.contains(mark))
}

/// `Node.js` and `Next.js` are names of products.
fn is_product(name: &str) -> bool {
    name.ends_with(".js") && name.starts_with(char::is_uppercase)
        || ["node.js", "next.js", "vue.js", "nuxt.js", "express.js", "three.js", "d3.js", "react.js", "asp.net"]
            .contains(&name.to_lowercase().as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Files;

    fn missing(line: &str) -> Vec<String> {
        let dir = Files::new(&[
            (".gitignore", "dist/\n*.local.json\n"),
            ("web/.gitignore", "/env.sh\n"),
            ("src/api/client.ts", ""),
            ("src/app/[id]/page.tsx", ""),
            ("web/CLAUDE.md", ""),
            ("web/lib/util.py", ""),
            ("docs/guide.md", ""),
            ("api/x.go", ""),
        ]);
        let tree = Tree::read(dir.path(), "");
        let plain = crate::markdown::prose(line);
        Paths::new(dir.path(), &tree).missing(line, &plain, &["web", "web", ""])
    }

    #[test]
    fn a_path_that_is_gone() {
        for (line, name) in [
            ("The client is in `src/api/old.ts`.", "src/api/old.ts"),
            ("- **`src/store.go`**: the store", "src/store.go"),
            ("See `src/api/old.ts:42`", "src/api/old.ts"),
            ("See `src/api/old.py::test_a`", "src/api/old.py"),
            ("See src/api/old.ts, then go.", "src/api/old.ts"),
            ("Read [the guide](docs/gone.md#part)", "docs/gone.md"),
            ("All is in `helpers.py`", "helpers.py"),
            ("The `src/legacy/` part", "src/legacy/"),
            ("The folder `src/legacy` has the views", "src/legacy"),
            ("Le client est dans `src/client.rs`", "src/client.rs"),
            ("From here, `./lib/gone.py`", "./lib/gone.py"),
        ] {
            assert_eq!(missing(line), [name], "{line}");
        }
    }

    #[test]
    fn a_path_that_exists_from_any_start() {
        for line in [
            "`src/api/client.ts` and `src/api/client.js`",
            "`lib/util.py`, `./lib/util.py`, `web/lib/util.py` and `util.py`",
            "`api/client.ts` is short for the same file",
            "`src/app/[id]/page.tsx`",
            "`../docs/guide.md` and `../../outside/x.ts`",
            "`src/api/` and the folder `src/api`",
            "`dist/main.js` and `settings.local.json`",
            "[guide](../docs/guide.md)",
        ] {
            assert!(missing(line).is_empty(), "{line}: {:?}", missing(line));
        }
    }

    #[test]
    fn what_looks_like_a_path_and_is_not_one() {
        for line in [
            "The branch `origin/main` or `feat/thing`",
            "Type `application/json`, and/or `text/html`",
            "`GET /api/users/list.json`, `/etc/hosts.yaml` and `~/.config/x.toml`",
            "`src/**/*.ts`, `src/{a,b}.ts`, `src/<name>.ts` and `$HOME/x.sh`",
            "https://host.test/a/b.html and host.test/a/b.html",
            "`@scope/pkg/index.js`, `golang.org/x/tools/go.sh`",
            "Node.js, `Next.js` and `node.js`",
            "`foo/bar.py`, `path/to/file.ts` and `my-module.ts`",
            "`.env`, `.test.ts`, `package.json` and `tsconfig.json`",
            "`obj.method.call`, `os.path`, `v1.2.3` and `a/b`",
            "`infra/deploy.yaml` and `infra/deploy.py` are in another repository",
            "Tests are in `_test.go`, next to `bin/tool.sh` and `build/app.js`",
            "Load `env.sh` first",
            "`api/users` is a route",
            "24/7, 1/2 and km/h",
            "`npm run build`",
        ] {
            assert!(missing(line).is_empty(), "{line}: {:?}", missing(line));
        }
    }

    #[test]
    fn a_line_that_speaks_of_a_future_or_past_file_gives_no_alert() {
        for line in [
            "Create `src/new.ts` for each view",
            "The build writes `src/out.js`",
            "`src/old.ts` was removed",
            "Never add a `helpers.py`",
            "Files such as `src/thing.ts`",
            "Ne pas toucher à `src/vieux.ts`",
            "`src/a.ts`, par exemple à copier",
            "`src/a.ts` is gone, and so is its test",
            "Add a `late_topics.py` script",
            "Ajouter un `late_topics.py`",
        ] {
            assert!(missing(line).is_empty(), "{line}");
        }
    }

    proptest::proptest! {
        #[test]
        fn any_text_is_safe(text in ".{0,60}") {
            clean(&text);
        }
    }
}
