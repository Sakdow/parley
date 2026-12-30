use crate::limits::ERROR_OUTPUT_BYTES;
use std::{io, path::PathBuf};

pub type Result<T> = std::result::Result<T, Error>;

/// Each message says what happened, then what to do. An `output` is the text of `git` or of a hook.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("The program `git` was not found. Install Git, then try again.")]
    NoGit,
    #[error("{} is not a Git repository. Choose the folder of a repository.", path.display())]
    NotRepo { path: PathBuf },
    #[error("`{path}` is not a path inside the repository. Give a relative path.")]
    InvalidPath { path: String },
    #[error("`{rev}` is not a valid revision. Give a branch, a tag or a commit.")]
    InvalidRev { rev: String },
    #[error("`{path}` does not exist in {at}. Refresh the list of files.")]
    NoFile { path: String, at: String },
    #[error("`{path}` has more than {limit} bytes. Open it in another program.")]
    TooLarge { path: String, limit: u64 },

    #[error("The commit {sha} is not on the remote any more. Refresh the pull request.")]
    NoCommit { sha: String },

    #[error("The worktree has {} files that are not committed. Commit them, or force the removal.", files.len())]
    Dirty { files: Vec<String> },

    #[error("The repository has no default branch. Set `origin/HEAD`, or make a branch `main`.")]
    NoBase,
    #[error("`{base}` changes the same lines in {}. Ask Claude to merge it.", files.join(", "))]
    Conflicts { base: String, files: Vec<String> },

    #[error("The checkpoint {id} does not exist. No file was changed.")]
    NoCheckpoint { id: String },
    #[error("The checkpoint {id} is not complete. No file was changed.\n{output}")]
    IncompleteCheckpoint { id: String, output: String },
    #[error("`{path}` is in the way of the restore. Move it, then try again. No file was changed.")]
    Blocked { path: String },
    #[error("The block at line {line} of `{path}` changed since. Refresh the changes, then try again.")]
    NoHunk { path: String, line: u32 },
    #[error("The block does not fit `{path}` any more, because the file changed. No file was changed.\n{output}")]
    HunkDoesNotFit { path: String, output: String },

    #[error("The message of the commit is empty. Write a message.")]
    NoMessage,
    #[error("The files have no change to commit. Refresh the list of changes.")]
    NothingToCommit,
    #[error("Git does not know your name or your email. Set `user.name` and `user.email` with `git config`.")]
    NoIdentity,
    #[error("A {operation} is in progress in the repository. Finish it or cancel it, then try again.")]
    Busy { operation: &'static str },
    #[error("The hook `{hook}` refused the operation. Correct what it reports, then try again.\n{output}")]
    Hook { hook: String, output: String },
    #[error(
        "The remote refused the push because it has commits that you do not have. Get them, then push again.\n{output}"
    )]
    Rejected { output: String },
    #[error("`{path}` is not a submodule of the repository. Give the path of a submodule.")]
    NotSubmodule { path: String },

    #[error("`git {command}` failed.\n{output}")]
    Failed { command: &'static str, output: String },
    #[error("The app could not {action}. Make sure that the disk has space and that you have the rights.\n{source}")]
    Io { action: String, source: io::Error },
}

impl Error {
    pub(crate) fn io(action: impl Into<String>) -> impl FnOnce(io::Error) -> Self {
        let action = action.into();
        move |source| Self::Io { action, source }
    }
}

/// The readable end of an output, without the password that an address can hold.
pub(crate) fn clean_output(parts: &[&[u8]]) -> String {
    let mut text = String::new();
    for part in parts {
        let part = String::from_utf8_lossy(part);
        if !part.trim().is_empty() {
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(part.trim_end());
        }
    }
    let mut start = text.len().saturating_sub(ERROR_OUTPUT_BYTES);
    while !text.is_char_boundary(start) {
        start += 1;
    }
    mask_credentials(&text[start..])
}

fn mask_credentials(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("://") {
        let (before, after) = rest.split_at(at + 3);
        out.push_str(before);
        let end = after.find(|c: char| c == '/' || c.is_whitespace() || c == '\'').unwrap_or(after.len());
        rest = match after[..end].rfind('@') {
            Some(user) => &after[user + 1..],
            None => after,
        };
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_output_never_shows_a_password() {
        let out = clean_output(&[b"fatal: 'https://user:pass@forge.test/a/b' and ssh://git@forge.test:22/a"]);
        assert_eq!(out, "fatal: 'https://forge.test/a/b' and ssh://forge.test:22/a");
        assert_eq!(clean_output(&[b"see https://forge.test/a@b"]), "see https://forge.test/a@b");
    }

    #[test]
    fn an_output_joins_its_parts_and_keeps_the_end() {
        assert_eq!(clean_output(&[b"one\n", b"  \n", b"two\n"]), "one\ntwo");
        let long = "é".repeat(ERROR_OUTPUT_BYTES) + "end";
        let out = clean_output(&[long.as_bytes()]);
        assert!(out.len() <= ERROR_OUTPUT_BYTES && out.ends_with("end"));
    }
}
