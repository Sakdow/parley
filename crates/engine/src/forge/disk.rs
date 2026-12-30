//! What Claude cannot read on the forge without a token: the logs of the failed checks and the files of the comments. The
//! engine writes them in the folder of the attached files of a conversation.

use super::{client, refused};
use crate::{Shared, blocking, brief, failed, files::replace};
use protocol::{Check, CheckState, Pull, Refusal, RefusalCode, ThreadId};
use review::{Attached, Discussion, Forge, Log, LogFile, LogText, OnDisk, RemoteFile};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::task::JoinSet;

const LOGS: usize = 10;
const FILES: usize = 20;
const FILE_MB: u64 = 10;
/// For all the logs, and for each file.
const TIME: Duration = Duration::from_secs(20);
/// The end of the name of a file that has only the last part of a log.
const LAST_PART: &str = ".end.log";

/// Writes the log of each failed check of the last commit, and the files of the description and of the comments. What is
/// on the disk already costs no request.
#[tracing::instrument(name = "forge.on_disk", skip_all)]
pub async fn on_disk(engine: &Shared, thread: &ThreadId, pull: &Pull, discussion: Option<&Discussion>) -> OnDisk {
    let folder = brief::attached(engine, thread);
    let (logs, files) = tokio::join!(
        logs(engine, folder.join("checks"), pull),
        files(engine, folder.join("pull"), review::files(pull, discussion))
    );
    OnDisk { logs, files }
}

async fn logs(engine: &Shared, folder: PathBuf, pull: &Pull) -> Vec<Log> {
    let all = pull.checks.iter().flat_map(|checks| &checks.all);
    let failed: Vec<Check> = all.filter(|check| check.state == CheckState::Failure).cloned().collect();
    let names: Vec<String> = failed.iter().map(|check| log_name(pull, check)).collect();
    let known = {
        let (folder, names) = (folder.clone(), names.clone());
        blocking(move || names.iter().map(|name| known_log(&folder, name)).collect::<Vec<_>>()).await
    };
    let missing = failed.iter().zip(&known).filter(|(_, known)| known.is_none()).map(|(check, _)| check.clone());
    let missing: Vec<Check> = missing.take(LOGS).collect();
    let mut read = read_logs(engine, pull, &missing).await.into_iter();
    let mut logs = Vec::new();
    for ((check, name), known) in failed.into_iter().zip(names).zip(known) {
        let found = match known {
            Some(file) => Ok(file),
            None => match read.next() {
                Some(Ok(text)) => write_log(&folder, &name, text).await.map_err(|refusal| refusal.detail),
                Some(Err(why)) => Err(why),
                None => Err(format!("The app reads {LOGS} logs at most.")),
            },
        };
        logs.push(Log { check: check.name, found });
    }
    logs
}

async fn read_logs(engine: &Shared, pull: &Pull, checks: &[Check]) -> Vec<Result<LogText, String>> {
    if checks.is_empty() {
        return Vec::new();
    }
    let forge = match client(engine).await {
        Ok(forge) => forge,
        Err(refusal) => return vec![Err(refusal.detail); checks.len()],
    };
    let read = tokio::time::timeout(TIME, forge.logs(&pull.slug, &pull.head.sha, checks)).await;
    let Ok(read) = read else { return vec![Err(late()); checks.len()] };
    let other = || "Another program than the forge runs this check, and the app cannot read its log.".to_string();
    read.into_iter().map(|log| log.map_err(|error| error.to_string())?.ok_or_else(other)).collect()
}

fn late() -> String {
    "The forge did not give it in time.".into()
}

/// A new run of the same check changes its text or its address, so its log gets another name.
fn log_name(pull: &Pull, check: &Check) -> String {
    let mut hash = DefaultHasher::new();
    (&pull.slug, &pull.head.sha, &check.name, &check.detail, &check.url).hash(&mut hash);
    format!("{}-{:016x}", plain(&check.name), hash.finish())
}

fn known_log(folder: &Path, name: &str) -> Option<LogFile> {
    let at = |end: &str| Some(folder.join(format!("{name}{end}"))).filter(|path| path.is_file());
    let whole = at(".log").map(|path| LogFile { path, is_whole: true });
    whole.or_else(|| at(LAST_PART).map(|path| LogFile { path, is_whole: false }))
}

async fn write_log(folder: &Path, name: &str, log: LogText) -> Result<LogFile, Refusal> {
    let path = folder.join(format!("{name}{}", if log.is_whole { ".log" } else { LAST_PART }));
    let file = LogFile { path: path.clone(), is_whole: log.is_whole };
    blocking(move || replace(&path, log.text.as_bytes())).await.map_err(failed)?;
    Ok(file)
}

async fn files(engine: &Shared, folder: PathBuf, all: Vec<RemoteFile>) -> Vec<Attached> {
    if all.is_empty() {
        return Vec::new();
    }
    let forge = client(engine).await;
    let mut tasks = JoinSet::new();
    let mut files = Vec::with_capacity(all.len());
    for (at, file) in all.into_iter().enumerate() {
        let why = if at < FILES { late() } else { format!("The app reads {FILES} files at most.") };
        files.push(Attached { id: file.id.clone(), found: Err(why) });
        if at < FILES {
            let (forge, folder) = (forge.clone(), folder.join(&file.id));
            tasks.spawn(async move { (at, file_of(forge, folder, &file).await) });
        }
    }
    while let Some(done) = tasks.join_next().await {
        if let Ok((at, read)) = done
            && let Some(file) = files.get_mut(at)
        {
            file.found = read.map_err(|refusal| refusal.detail);
        }
    }
    files
}

/// Each file has its own folder, so two files can have the same name.
async fn file_of(
    forge: Result<Arc<dyn Forge>, Refusal>,
    folder: PathBuf,
    file: &RemoteFile,
) -> Result<PathBuf, Refusal> {
    let known = folder.clone();
    if let Some(path) = blocking(move || file_in(&known)).await {
        return Ok(path);
    }
    if file.bytes.is_some_and(|bytes| bytes > FILE_MB * 1024 * 1024) {
        return Err(Refusal::new(RefusalCode::TooLarge, format!("The file has more than {FILE_MB} MB.")));
    }
    let read = tokio::time::timeout(TIME, forge?.file(&file.id)).await;
    let content = read.map_err(|_| Refusal::new(RefusalCode::Offline, late()))?.map_err(refused)?;
    let path = folder.join(plain(if content.name.is_empty() { &file.name } else { &content.name }));
    let place = path.clone();
    blocking(move || replace(&place, &content.bytes)).await.map_err(failed)?;
    Ok(path)
}

/// The file of a folder that has one. A file that starts with a dot is one that the app did not finish.
fn file_in(folder: &Path) -> Option<PathBuf> {
    let files = std::fs::read_dir(folder).ok()?.flatten().map(|entry| entry.path());
    files
        .filter(|path| path.is_file())
        .find(|path| path.file_name().is_some_and(|name| !name.as_encoded_bytes().starts_with(b".")))
}

/// A name from outside as the name of a file. It cannot leave its folder, and it is not one that a program reads by
/// itself, such as `CLAUDE.md`.
fn plain(name: &str) -> String {
    let name: String = name.chars().map(|c| if c.is_alphanumeric() || "._-".contains(c) { c } else { '-' }).collect();
    let name = name.trim_start_matches(['.', '-']);
    let from = name.char_indices().rev().nth(79).map_or(0, |(at, _)| at);
    format!("file-{}", &name[from..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_from_outside_stays_in_its_folder() {
        assert_eq!(plain("../../etc/passwd"), "file-etc-passwd");
        assert_eq!(plain("CLAUDE.md"), "file-CLAUDE.md");
        assert_eq!(plain("ci / unit tests (push)"), "file-ci---unit-tests--push-");
        assert_eq!(plain(""), "file-");
        let long = plain(&format!("{}.png", "é".repeat(300)));
        assert!(long.chars().count() == 85 && long.ends_with("é.png"), "{long}");
    }
}
