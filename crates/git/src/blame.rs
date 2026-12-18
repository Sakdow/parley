use crate::{
    Repo,
    error::{Error, Result},
    run::lossy,
};
use protocol::{BlameLine, Timestamp};
use std::{collections::HashMap, fs};

impl Repo {
    /// Who wrote each line on the disk. A line that is not committed has an empty `sha` and an empty `author`.
    #[tracing::instrument(skip_all, fields(repo = %self.name(), lines))]
    pub fn blame(&self, path: &str) -> Result<Vec<BlameLine>> {
        let file = self.inside(path)?;
        let blame = || self.read("blame").args(["--porcelain", "--", path]);
        let output = match blame().bytes() {
            // Git stops if `blame.ignoreRevsFile` gives a file that this repository does not have.
            Err(Error::Failed { output, .. }) if output.contains("object name list") => {
                blame().env("GIT_CONFIG_GLOBAL", "/dev/null").bytes()
            }
            other => other,
        };
        let lines = match output {
            Ok(output) => parse(&output),
            Err(Error::Failed { .. }) if file.is_file() && !self.head_holds(path)? => {
                let content = fs::read(&file).map_err(Error::io(format!("read `{path}`")))?;
                let count = content.split_inclusive(|byte| *byte == b'\n').count() as u32;
                (1..=count).map(|line| not_committed(line, Timestamp::now())).collect()
            }
            Err(_) if !file.exists() => return Err(Error::NoFile { path: path.into(), at: "the folder".into() }),
            Err(error) => return Err(error),
        };
        tracing::Span::current().record("lines", lines.len());
        Ok(lines)
    }

    fn head_holds(&self, path: &str) -> Result<bool> {
        Ok(self.read("cat-file").args(["-e", &format!("HEAD:{path}")]).run()?.code == Some(0))
    }
}

fn not_committed(line: u32, at: Timestamp) -> BlameLine {
    BlameLine { line, sha: String::new(), author: String::new(), at, summary: String::new() }
}

#[derive(Default, Clone)]
struct Commit {
    author: String,
    at: Timestamp,
    summary: String,
}

/// Git writes the details of a commit only the first time that it appears.
fn parse(output: &[u8]) -> Vec<BlameLine> {
    let mut commits: HashMap<String, Commit> = HashMap::new();
    let mut lines = Vec::new();
    let (mut sha, mut number) = (String::new(), 0);
    for raw in output.split(|byte| *byte == b'\n') {
        if raw.starts_with(b"\t") {
            let commit = commits.get(&sha).cloned().unwrap_or_default();
            lines.push(if sha.bytes().all(|byte| byte == b'0') {
                not_committed(number, commit.at)
            } else {
                BlameLine {
                    line: number,
                    sha: sha.clone(),
                    author: commit.author,
                    at: commit.at,
                    summary: commit.summary,
                }
            });
            sha.clear();
            continue;
        }
        let text = lossy(raw);
        let (key, value) = text.split_once(' ').unwrap_or((&text, ""));
        if sha.is_empty() {
            sha = key.into();
            number = value.split(' ').nth(1).and_then(|number| number.parse().ok()).unwrap_or(0);
            commits.entry(sha.clone()).or_default();
        } else if let Some(commit) = commits.get_mut(&sha) {
            match key {
                "author" => commit.author = value.into(),
                "author-time" => commit.at = Timestamp::from_secs(value.parse().unwrap_or(0)),
                "summary" => commit.summary = value.into(),
                _ => {}
            }
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_commit_gives_its_details_to_all_its_lines() {
        let (a, zero) = ("a".repeat(40), "0".repeat(40));
        let output = format!(
            "{a} 1 1 1\nauthor Someone Else\nauthor-mail <a@b.c>\nauthor-time 1700000000\nauthor-tz +0100\n\
             summary fix: a thing\nboundary\nfilename x\n\tauthor of a line\n\
             {zero} 2 2 1\nauthor Not Committed Yet\nauthor-time 1700000100\nsummary Version of x\nfilename x\n\t\n\
             {a} 2 3 1\n\tlast\n"
        );
        let lines = parse(output.as_bytes());
        assert_eq!(lines.len(), 3);
        assert_eq!((lines[0].author.as_str(), lines[0].at), ("Someone Else", Timestamp(1_700_000_000_000)));
        assert_eq!((lines[1].sha.as_str(), lines[1].author.as_str(), lines[1].line), ("", "", 2));
        assert_eq!((lines[2].line, lines[2].summary.as_str()), (3, "fix: a thing"));
        assert!(parse(b"").is_empty());
    }
}
