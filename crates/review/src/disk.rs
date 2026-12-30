//! The files that people attach to a pull request, and what the engine puts on the disk for Claude.

use crate::{Discussion, parse_link};
use protocol::Pull;
use std::path::PathBuf;

const FOLDER: &str = "/attachments/";
const ID: usize = 36;

/// A file on the forge.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RemoteFile {
    pub id: String,
    pub name: String,
    /// `None` when only a link in a text names the file.
    pub bytes: Option<u64>,
    pub url: String,
}

/// What the engine wrote for Claude. A part that did not come has its reason.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OnDisk {
    pub logs: Vec<Log>,
    pub files: Vec<Attached>,
}

/// The log of one failed check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Log {
    pub check: String,
    pub found: Result<LogFile, String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogFile {
    pub path: PathBuf,
    /// `false` when the file has only the last part of the log.
    pub is_whole: bool,
}

/// A [`RemoteFile`] by its id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attached {
    pub id: String,
    pub found: Result<PathBuf, String>,
}

impl OnDisk {
    pub(crate) fn log(&self, check: &str) -> Option<&Log> {
        self.logs.iter().find(|log| log.check == check)
    }

    pub(crate) fn file(&self, id: &str) -> Option<&Attached> {
        self.files.iter().find(|file| file.id == id)
    }
}

/// The files of the description, then the ones of each remark.
pub fn files(pull: &Pull, discussion: Option<&Discussion>) -> Vec<RemoteFile> {
    let remarks = discussion.iter().flat_map(|discussion| &discussion.talks).flat_map(|talk| &talk.messages);
    let mut all: Vec<RemoteFile> = Vec::new();
    for file in of_description(pull).into_iter().chain(remarks.flat_map(|remark| remark.files.clone())) {
        if !all.iter().any(|known| known.id == file.id) {
            all.push(file);
        }
    }
    all
}

pub(crate) fn of_description(pull: &Pull) -> Vec<RemoteFile> {
    parse_link(&pull.url).map(|link| linked(&pull.body, &link.base)).unwrap_or_default()
}

/// The files of the forge at `base` that a text links to.
pub(crate) fn linked(text: &str, base: &str) -> Vec<RemoteFile> {
    let mut files: Vec<RemoteFile> = Vec::new();
    for (at, _) in text.match_indices(FOLDER) {
        let id = text[at + FOLDER.len()..].get(..ID).filter(|id| is_id(id));
        let Some(id) = id.filter(|id| !files.iter().any(|file| file.id == *id)) else { continue };
        let ends = |c: char| c.is_whitespace() || "()<>[]\"'=".contains(c);
        let start = text[..at].char_indices().rev().find(|(_, c)| ends(*c)).map_or(0, |(at, c)| at + c.len_utf8());
        let site = &text[start..at];
        let is_here = site.is_empty()
            || (site.starts_with('/') && !site.starts_with("//"))
            || site.get(..base.len()).is_some_and(|start| start.eq_ignore_ascii_case(base));
        if is_here {
            let label = text[..start].strip_suffix("](").and_then(|text| text.rsplit_once('[')).map(|(_, label)| label);
            let name = label.filter(|label| !label.trim().is_empty()).unwrap_or("file").to_string();
            files.push(RemoteFile { id: id.into(), name, bytes: None, url: format!("{base}{FOLDER}{id}") });
        }
    }
    files
}

/// The id is also the name of a folder.
pub(crate) fn is_id(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{RemoteRemark, Talk};
    use protocol::fixtures;

    const ONE: &str = "0b0e6a4c-1111-4222-8333-444455556666";
    const TWO: &str = "1b0e6a4c-1111-4222-8333-444455556666";

    #[test]
    fn a_text_gives_the_files_of_its_forge_only() {
        let text = format!(
            "![the é screen](/attachments/{ONE}) again /attachments/{ONE}\n<img src=\"https://FORGE.test/team/app/attachments/{TWO}\">\n\
             [x](https://other.test/attachments/2b0e6a4c-1111-4222-8333-444455556666) /attachments/short //evil.test/attachments/{TWO}"
        );
        let names: Vec<_> = linked(&text, "https://forge.test").into_iter().map(|file| (file.id, file.name)).collect();
        assert_eq!(names, [(ONE.into(), "the é screen".into()), (TWO.into(), "file".to_string())]);
        assert!(linked("attachments/é", "https://forge.test").is_empty());
    }

    #[test]
    fn the_files_of_the_description_come_first_and_one_time() {
        let pull = Pull { body: format!("/attachments/{TWO}"), ..fixtures::pull("pr_1") };
        let file = |id: &str| RemoteFile { id: id.into(), name: "a.log".into(), ..RemoteFile::default() };
        let remark = RemoteRemark { files: vec![file(ONE), file(TWO)], ..RemoteRemark::default() };
        let talk = Talk { place: None, messages: vec![remark], resolved: false, waits: false };
        let discussion = Discussion { talks: vec![talk], ..Discussion::default() };
        let all: Vec<_> = files(&pull, Some(&discussion)).into_iter().map(|file| file.id).collect();
        assert_eq!(all, [TWO, ONE]);
    }
}
