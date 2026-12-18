use crate::part::Lang;
use regex::Regex;
use std::sync::LazyLock;

static NODE: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r#"\b(?:from|import|require)\b[\s(]*["'`]"#).ok());
static PYTHON: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"(?m)(?:^|[:;])[ \t]*(?:from|import)\b").ok());
static GO: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"(?m)^import\b").ok());

/// The start of a file, up to its last import. Most of the time of a map is the parse, and the imports are at the top.
/// If this part has a syntax error, the caller must read all the file.
pub fn head(lang: Lang, text: &str) -> &str {
    let marks = match lang {
        Lang::Vue => return text,
        Lang::TypeScript | Lang::Tsx | Lang::JavaScript => &*NODE,
        Lang::Python => &*PYTHON,
        Lang::Go => &*GO,
    };
    let Some(marks) = marks else { return text };
    let end = marks.find_iter(text).last().map_or(0, |last| match lang {
        Lang::Python | Lang::Go => end_of_statement(text, last.end()),
        _ => end_of_line(text, last.end()),
    });
    // A comment can stay between the call and its text.
    let has_call = |rest: &str| rest.contains("import(") || rest.contains("require(");
    if !matches!(lang, Lang::Python | Lang::Go) && has_call(&text[end..]) { text } else { &text[..end] }
}

fn end_of_line(text: &str, at: usize) -> usize {
    text[at..].find('\n').map_or(text.len(), |line| at + line + 1)
}

fn end_of_statement(text: &str, at: usize) -> usize {
    let mut end = end_of_line(text, at);
    while text[..end].trim_end_matches(['\n', '\r']).ends_with('\\') && end < text.len() {
        end = end_of_line(text, end);
    }
    let statement = &text[at..end];
    match statement.find('(') {
        Some(open) if !statement[open..].contains(')') => {
            text[end..].find(')').map_or(text.len(), |close| end_of_line(text, end + close))
        }
        _ => end,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::{read, read_tree};
    use crate::syntax::parse;

    #[test]
    fn stops_after_the_last_import() {
        for (lang, text, expected) in [
            (Lang::Python, "import a\nfrom b import (\n  c,\n)\nx = 1\n", "import a\nfrom b import (\n  c,\n)\n"),
            (Lang::Python, "import a, \\\n  b\nx = 1\n", "import a, \\\n  b\n"),
            (Lang::Python, "def f():\n  import a\n  return a\n", "def f():\n  import a\n"),
            (Lang::Python, "x = 1\n", ""),
            (Lang::TypeScript, "import {\n a } from './a'\nconst b = 1\n", "import {\n a } from './a'\n"),
            (Lang::TypeScript, "const from = Array.from(a)\n", ""),
            (Lang::Go, "package a\nimport (\n\t\"b\"\n)\nfunc c() {}\n", "package a\nimport (\n\t\"b\"\n)\n"),
            (Lang::Go, "package a\nfunc c() {}\n", ""),
        ] {
            assert_eq!(head(lang, text), expected, "{text}");
        }
    }

    #[test]
    fn a_comment_inside_a_call_keeps_all_the_file() {
        let text = "import a from './a'\nconst b = () => import(/* name */ './b')\n";
        assert_eq!(head(Lang::TypeScript, text), text);
    }

    /// The short way must give the same imports as a parse of all the file.
    #[test]
    fn gives_the_imports_of_all_the_file() {
        for (lang, text) in [
            (Lang::Python, "try:\n    import a\nexcept ImportError:\n    a = None\nclass B:\n    def c(self): pass\n"),
            (
                Lang::Python,
                "\"\"\"Text\nfrom x import y\n\"\"\"\nimport a\n\ndef b():\n    if c: import d\n    return d\n",
            ),
            (Lang::Python, "import a\nx = '''\nimport b\n'''\ny = 1\n"),
            (
                Lang::TypeScript,
                "import a from './a'\nexport function b() {\n  const c = require('./c')\n  return c\n}\n",
            ),
            (
                Lang::TypeScript,
                "import a from './a'\nconst b = [1].map((x) => {\n  return `from './no'`\n})\nexport { c } from './c'\n",
            ),
            (
                Lang::JavaScript,
                "/* import x from './x' */\nconst a = require('./a'),\n  b = require('./b')\nmodule.exports = { a, b }\n",
            ),
            (
                Lang::Go,
                "// Package a\npackage a\n\nimport \"b\"\n\nimport (\n\t\"c\" // (text)\n\td \"e\"\n)\n\nfunc f() {}\n",
            ),
        ] {
            let tree = parse(lang, text).unwrap();
            assert_eq!(read(lang, text), read_tree(lang, tree.root_node(), text), "{text}");
        }
    }
}
