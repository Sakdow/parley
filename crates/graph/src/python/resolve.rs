use crate::import::Import;
use crate::path::{ancestors, extension, file_name, join, parent};
use std::collections::HashSet;

/// Standard modules that projects often use as file names. Python loads the standard one.
const STANDARD: &[&str] = &[
    "abc",
    "argparse",
    "array",
    "ast",
    "asyncio",
    "base64",
    "calendar",
    "cmd",
    "code",
    "collections",
    "concurrent",
    "contextlib",
    "copy",
    "csv",
    "ctypes",
    "dataclasses",
    "datetime",
    "decimal",
    "difflib",
    "email",
    "enum",
    "errno",
    "fractions",
    "functools",
    "glob",
    "gzip",
    "hashlib",
    "heapq",
    "hmac",
    "html",
    "http",
    "importlib",
    "inspect",
    "io",
    "itertools",
    "json",
    "keyword",
    "locale",
    "logging",
    "math",
    "mimetypes",
    "multiprocessing",
    "numbers",
    "operator",
    "os",
    "pathlib",
    "pickle",
    "pkgutil",
    "platform",
    "pprint",
    "profile",
    "queue",
    "random",
    "re",
    "resource",
    "sched",
    "secrets",
    "select",
    "selectors",
    "shelve",
    "shlex",
    "shutil",
    "signal",
    "site",
    "smtplib",
    "socket",
    "sqlite3",
    "ssl",
    "stat",
    "statistics",
    "string",
    "struct",
    "subprocess",
    "symtable",
    "sys",
    "tarfile",
    "tempfile",
    "textwrap",
    "threading",
    "time",
    "timeit",
    "token",
    "tokenize",
    "tomllib",
    "trace",
    "traceback",
    "types",
    "typing",
    "unittest",
    "urllib",
    "uuid",
    "venv",
    "warnings",
    "weakref",
    "webbrowser",
    "xml",
    "zipfile",
    "zlib",
    "zoneinfo",
];

/// Finds the file behind an import of Python.
#[derive(Default)]
pub struct Resolver {
    packages: HashSet<String>,
    roots: Vec<String>,
}

impl Resolver {
    pub fn new(files: &[String]) -> Self {
        let packages: HashSet<String> =
            files.iter().filter(|path| is_init(path)).map(|path| parent(path).to_string()).collect();
        let outside = packages.iter().map(|package| parent(package)).filter(|folder| !packages.contains(*folder));
        let mut roots: Vec<String> = outside.map(str::to_string).collect();
        for path in files {
            if matches!(file_name(path), "pyproject.toml" | "setup.py" | "setup.cfg") {
                roots.push(parent(path).into());
                roots.extend(join(parent(path), "src"));
            }
        }
        roots.extend([String::new(), "src".into()]);
        roots.sort_unstable_by(|a, b| a.len().cmp(&b.len()).then_with(|| a.cmp(b)));
        roots.dedup();
        Self { packages, roots }
    }

    pub fn resolve(&self, files: &HashSet<String>, from: &str, import: &Import) -> Vec<String> {
        let module = import.spec.trim_start_matches('.');
        let level = import.spec.len() - module.len();
        let path = module.replace('.', "/");
        if level > 0 {
            let base = join(parent(from), &"../".repeat(level - 1)).and_then(|folder| join(&folder, &path));
            return base.and_then(|base| find(files, &base, &import.names)).unwrap_or_default();
        }
        let top = module.split('.').next().unwrap_or(module);
        if STANDARD.binary_search(&top).is_ok() {
            return Vec::new();
        }
        let near = ancestors(from).filter(|folder| !self.packages.contains(*folder));
        near.chain(self.roots.iter().map(String::as_str))
            .filter_map(|root| join(root, &path))
            .find_map(|base| find(files, &base, &import.names))
            .unwrap_or_default()
    }
}

fn is_init(path: &str) -> bool {
    file_name(path) == "__init__.py" && matches!(extension(path), "py")
}

/// The files of a module. A name of `from module import name` can be a module too.
fn find(files: &HashSet<String>, base: &str, names: &[String]) -> Option<Vec<String>> {
    let own = module_file(files, base);
    let mut found = Vec::new();
    for name in names {
        let target = join(base, name).and_then(|path| module_file(files, &path)).or_else(|| own.clone());
        if let Some(target) = target.filter(|target| !found.contains(target)) {
            found.push(target);
        }
    }
    if names.is_empty() {
        found.extend(own);
    }
    (!found.is_empty()).then_some(found)
}

fn module_file(files: &HashSet<String>, base: &str) -> Option<String> {
    let folder = if base.is_empty() { String::new() } else { format!("{base}/") };
    [format!("{folder}__init__.py"), format!("{base}.py"), format!("{base}.pyi")]
        .into_iter()
        .find(|path| files.contains(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(files: &[&str], from: &str, spec: &str, names: &[&str]) -> Vec<String> {
        let files: Vec<String> = files.iter().map(|path| path.to_string()).collect();
        let import = Import { spec: spec.into(), names: names.iter().map(|name| name.to_string()).collect(), line: 1 };
        let resolver = Resolver::new(&files);
        resolver.resolve(&files.into_iter().collect(), from, &import)
    }

    const FLAT: &[&str] = &["run.py", "pages/__init__.py", "pages/api.py", "pages/query.py", "pages/sub/__init__.py"];

    #[test]
    fn the_list_of_standard_modules_is_sorted() {
        assert!(STANDARD.is_sorted());
    }

    #[test]
    fn absolute_imports_from_the_root() {
        assert_eq!(find(FLAT, "run.py", "pages.api", &["fetch"]), ["pages/api.py"]);
        assert_eq!(find(FLAT, "run.py", "pages.api", &[]), ["pages/api.py"]);
        assert_eq!(find(FLAT, "pages/query.py", "pages", &["api", "VERSION"]), ["pages/api.py", "pages/__init__.py"]);
        assert_eq!(find(FLAT, "pages/query.py", "pages", &["sub"]), ["pages/sub/__init__.py"]);
        assert_eq!(find(FLAT, "run.py", "requests", &[]), Vec::<String>::new());
    }

    #[test]
    fn relative_imports() {
        assert_eq!(find(FLAT, "pages/query.py", ".", &["api"]), ["pages/api.py"]);
        assert_eq!(find(FLAT, "pages/query.py", ".", &["VERSION"]), ["pages/__init__.py"]);
        assert_eq!(find(FLAT, "pages/query.py", ".api", &["fetch"]), ["pages/api.py"]);
        assert_eq!(find(FLAT, "pages/sub/__init__.py", "..api", &["fetch"]), ["pages/api.py"]);
        assert_eq!(find(FLAT, "pages/sub/__init__.py", "..", &["query"]), ["pages/query.py"]);
        assert_eq!(find(FLAT, "run.py", "...x", &[]), Vec::<String>::new());
    }

    #[test]
    fn a_package_can_be_in_a_source_folder_or_in_a_project_of_a_large_repository() {
        let files = &[
            "services/mail/pyproject.toml",
            "services/mail/src/mail/__init__.py",
            "services/mail/src/mail/send.py",
            "services/mail/scripts/run.py",
            "libs/text/text/__init__.py",
            "libs/text/text/split.py",
        ];
        assert_eq!(
            find(files, "services/mail/scripts/run.py", "mail.send", &["send"]),
            ["services/mail/src/mail/send.py"]
        );
        assert_eq!(find(files, "services/mail/src/mail/send.py", "text.split", &[]), ["libs/text/text/split.py"]);
    }

    #[test]
    fn the_nearest_project_wins() {
        let files = &["a/app/db.py", "a/main.py", "b/app/db.py", "b/main.py"];
        assert_eq!(find(files, "b/main.py", "app.db", &["x"]), ["b/app/db.py"]);
        assert_eq!(find(files, "a/main.py", "app.db", &["x"]), ["a/app/db.py"]);
    }

    #[test]
    fn a_package_does_not_see_its_own_files_without_its_name() {
        assert_eq!(find(FLAT, "pages/query.py", "api", &[]), Vec::<String>::new());
    }

    #[test]
    fn a_standard_module_wins() {
        assert_eq!(find(&["main.py", "logging.py"], "main.py", "logging", &[]), Vec::<String>::new());
    }
}
