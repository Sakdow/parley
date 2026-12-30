use crate::{
    Repo,
    error::{Error, Result},
    limits::SHOW_BYTES,
    run::{check_rev, items, lossy},
};
use std::{collections::HashSet, io::Read};

/// The test of Git: a zero byte in the first 8 000 bytes.
pub fn is_binary(content: &[u8]) -> bool {
    content[..content.len().min(8000)].contains(&0)
}

impl Repo {
    /// The content of a file at a commit, without the filters of the working tree.
    #[tracing::instrument(skip_all, fields(repo = %self.name(), bytes))]
    pub fn show(&self, rev: &str, path: &str) -> Result<Vec<u8>> {
        self.inside(path)?;
        let object = format!("{}:{path}", check_rev(rev)?);
        let content = self.read("cat-file").args(["blob", &object]).stream(|reader| {
            let mut content = Vec::new();
            reader.take(SHOW_BYTES + 1).read_to_end(&mut content)?;
            Ok(content)
        });
        match content {
            Ok(content) if content.len() as u64 > SHOW_BYTES => {
                Err(Error::TooLarge { path: path.into(), limit: SHOW_BYTES })
            }
            Ok(content) => {
                tracing::Span::current().record("bytes", content.len());
                Ok(content)
            }
            Err(Error::Failed { .. }) if self.has_commit(rev)? => {
                Err(Error::NoFile { path: path.into(), at: rev.into() })
            }
            Err(error) => Err(error),
        }
    }

    /// The submodules of a commit: the path of each one and its commit.
    #[tracing::instrument(skip_all, fields(repo = %self.name()))]
    pub fn submodules(&self, rev: &str) -> Result<Vec<(String, String)>> {
        if self.read("cat-file").args(["-e", &format!("{}:.gitmodules", check_rev(rev)?)]).run()?.code != Some(0) {
            return Ok(Vec::new());
        }
        let output = self.read("ls-tree").args(["-r", "-z", "--full-tree", rev]).bytes()?;
        let links = items(&output).filter(|item| item.starts_with(b"160000"));
        let link = |item: &[u8]| {
            let commit = lossy(item).split_whitespace().nth(2)?.to_string();
            Some((lossy(after_tab(item)?), commit))
        };
        Ok(links.filter_map(link).collect())
    }

    /// The files of a revision, or the files on the disk that Git does not ignore. Sorted, without the submodules.
    #[tracing::instrument(skip_all, fields(repo = %self.name(), files))]
    pub fn list_files(&self, rev: Option<&str>) -> Result<Vec<String>> {
        let mut files = match rev {
            Some(rev) => {
                let output = self.read("ls-tree").args(["-r", "-z", "--full-tree", check_rev(rev)?]).bytes()?;
                items(&output).filter(|item| !item.starts_with(b"160000")).filter_map(after_tab).map(lossy).collect()
            }
            None => {
                let output = self
                    .read("ls-files")
                    .args(["-z", "-t", "--stage", "--cached", "--others", "--deleted", "--exclude-standard"])
                    .bytes()?;
                on_disk(&output)
            }
        };
        files.sort_unstable();
        files.dedup();
        tracing::Span::current().record("files", files.len());
        Ok(files)
    }

    /// The commit of `HEAD`. `None` in a repository without a commit.
    #[tracing::instrument(skip_all, fields(repo = %self.name()))]
    pub fn head(&self) -> Result<Option<String>> {
        self.git_dir()?;
        let output = self.read("rev-parse").args(["--verify", "--quiet", "HEAD"]).run()?;
        Ok((output.code == Some(0)).then(|| lossy(output.stdout.trim_ascii_end())))
    }

    /// It reads the local objects only. It never asks the remote.
    #[tracing::instrument(skip_all, fields(repo = %self.name()))]
    pub fn has_commit(&self, rev: &str) -> Result<bool> {
        self.git_dir()?;
        let commit = format!("{}^{{commit}}", check_rev(rev)?);
        let output = self.read("cat-file").args(["-e", &commit]).env("GIT_NO_LAZY_FETCH", "1").run()?;
        Ok(output.code == Some(0))
    }
}

fn after_tab(item: &[u8]) -> Option<&[u8]> {
    item.iter().position(|byte| *byte == b'\t').map(|at| &item[at + 1..])
}

/// Reads `ls-files -t --stage`: `H` is in the index, `R` is in the index and not on the disk, `?` is new.
fn on_disk(output: &[u8]) -> Vec<String> {
    let mut files = Vec::new();
    let mut gone = HashSet::new();
    for item in items(output) {
        match item.split_at_checked(2) {
            Some((b"? ", path)) if !path.ends_with(b"/") => files.push(path),
            Some((b"R ", entry)) => gone.extend(after_tab(entry)),
            Some((b"H " | b"S " | b"M ", entry)) if !entry.starts_with(b"160000") => files.extend(after_tab(entry)),
            _ => {}
        }
    }
    files.retain(|path| !gone.contains(path));
    files.into_iter().map(lossy).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_zero_byte_makes_a_file_binary() {
        assert!(is_binary(b"a\0b"));
        assert!(!is_binary(b"text"));
        assert!(!is_binary(&[b"a".repeat(8000), vec![0]].concat()));
        assert!(!is_binary(b""));
    }

    #[test]
    fn a_deleted_file_and_a_submodule_are_not_on_the_disk() {
        let output = b"? new\0? nested/\0H 100644 12 0\ta b\0H 100644 12 0\tgone\0R 100644 12 0\tgone\0\
                       H 160000 12 0\tsub\0M 100644 12 1\tboth\0M 100644 13 2\tboth\0";
        assert_eq!(on_disk(output), ["new", "a b", "both", "both"]);
    }
}
