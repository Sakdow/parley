//! New versions of the app, from the releases of a GitHub repository. A release has an archive for each system, and a
//! `.sha256` file for each archive. The engine puts a new version beside the others in the installation, and the next
//! launch opens it on trial: if its engine does not start, the launcher opens the version before it again.

use anyhow::{Context as _, Result, bail, ensure};
use link::{Install, PROGRAMS};
pub use reqwest::Client;
use reqwest::{
    Response, StatusCode,
    header::{ACCEPT, USER_AGENT},
};
use serde::Deserialize;
use sha2::{Digest as _, Sha256};
use std::{fs, path::Path, time::Duration};
use tokio::io::AsyncWriteExt as _;

/// The address of the GitHub API.
pub const GITHUB: &str = "https://api.github.com";

/// What a look at the repository found.
#[derive(Debug, PartialEq, Eq)]
pub enum Found {
    /// The app has the last version.
    Latest,
    /// The next launch opens this version.
    Ready(String),
    /// This version did not start on this computer, so the app keeps its own.
    Refused(String),
}

/// Where the releases are.
pub struct Source<'a> {
    pub api: &'a str,
    /// `owner/name`
    pub repo: &'a str,
    /// Only a private repository needs it.
    pub token: Option<&'a str>,
    /// Takes the experimental releases too. GitHub calls them prereleases.
    pub experimental: bool,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    /// The owner of the repository sees a release before its checks passed.
    #[serde(default)]
    draft: bool,
    assets: Vec<Asset>,
}

impl Release {
    fn version(&self) -> &str {
        self.tag_name.trim_start_matches('v')
    }
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    /// The address of the asset in the API. It works for a private repository too.
    url: String,
}

/// A client for the API and the downloads. An archive has tens of megabytes, so a download has minutes.
pub fn client() -> reqwest::Result<Client> {
    Client::builder().connect_timeout(Duration::from_secs(15)).timeout(Duration::from_secs(15 * 60)).build()
}

/// The archive for this system, such as `linux-x86_64.tar.gz`.
pub fn archive_name() -> String {
    format!("{}-{}.tar.gz", std::env::consts::OS, std::env::consts::ARCH)
}

/// `true` if `candidate` comes after `build`. A build for development has no number, so nothing comes after it.
pub fn newer(candidate: &str, build: &str) -> bool {
    match (link::release_number(candidate), link::release_number(build)) {
        (Some(candidate), Some(build)) => candidate > build,
        _ => false,
    }
}

/// Looks for a version after `build` and installs it beside the others.
pub async fn look(client: &Client, source: &Source<'_>, install: &Install, build: &str) -> Result<Found> {
    let Some(release) = newest(client, source).await? else { return Ok(Found::Latest) };
    let version = release.version().to_string();
    if !newer(&version, build) {
        return Ok(Found::Latest);
    }
    if install.refused().as_deref() == Some(version.as_str()) {
        return Ok(Found::Refused(version));
    }
    if !PROGRAMS.iter().all(|program| install.version(&version).join(program).is_file()) {
        fetch(client, source, &release, install, &version).await?;
    }
    install.try_out(&version, build).context("cannot choose the new version")?;
    prune(install, &[&version, build]);
    Ok(Found::Ready(version))
}

/// The release for everyone, or the last one of all with the experimental ones. An experimental release that becomes
/// one for everyone keeps its number, so the two follow one order.
async fn newest(client: &Client, source: &Source<'_>) -> Result<Option<Release>> {
    let releases = format!("{}/repos/{}/releases", source.api, source.repo);
    let format = "a release has an unknown format";
    if !source.experimental {
        let answer = get(client, source, &format!("{releases}/latest"), "application/vnd.github+json").await?;
        return Ok(Some(serde_json::from_slice(&answer.bytes().await?).context(format)?));
    }
    let answer = get(client, source, &format!("{releases}?per_page=30"), "application/vnd.github+json").await?;
    let all: Vec<Release> = serde_json::from_slice(&answer.bytes().await?).context(format)?;
    let ready = all.into_iter().filter(|release| !release.draft && link::release_number(release.version()).is_some());
    Ok(ready.max_by_key(|release| link::release_number(release.version())))
}

async fn fetch(
    client: &Client,
    source: &Source<'_>,
    release: &Release,
    install: &Install,
    version: &str,
) -> Result<()> {
    let name = archive_name();
    let asset = |name: &str| release.assets.iter().find(|asset| asset.name == name);
    let (Some(archive), Some(sum)) = (asset(&name), asset(&format!("{name}.sha256"))) else {
        bail!("the release {version} has no {name} with its .sha256");
    };
    let sum = get(client, source, &sum.url, "application/octet-stream").await?.text().await?;
    let wanted = sum.split_whitespace().next().unwrap_or_default().to_ascii_lowercase();
    ensure!(wanted.len() == 64, "the .sha256 of the release {version} has no sum");

    let versions = install.versions();
    tokio::fs::create_dir_all(&versions).await?;
    let file = versions.join(format!(".{version}.tar.gz"));
    let found = download(client, source, &archive.url, &file).await;
    let found = match found {
        Ok(found) => found,
        Err(error) => {
            let _ = tokio::fs::remove_file(&file).await;
            return Err(error);
        }
    };
    if found != wanted {
        let _ = tokio::fs::remove_file(&file).await;
        bail!("the archive of the release {version} does not have the sum of its .sha256");
    }
    let into = install.version(version);
    let unpacked = tokio::task::spawn_blocking(move || {
        let result = unpack(&file, &into);
        let _ = fs::remove_file(&file);
        result
    })
    .await?;
    unpacked.with_context(|| format!("cannot unpack the release {version}"))
}

/// Writes the asset to `to`, and gives its SHA-256.
async fn download(client: &Client, source: &Source<'_>, url: &str, to: &Path) -> Result<String> {
    let mut response = get(client, source, url, "application/octet-stream").await?;
    let mut file = tokio::fs::File::create(to).await.with_context(|| format!("cannot write {}", to.display()))?;
    let mut hash = Sha256::new();
    while let Some(chunk) = response.chunk().await? {
        hash.update(&chunk);
        file.write_all(&chunk).await?;
    }
    file.flush().await?;
    Ok(hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect())
}

/// The folder of the version appears only with all its files.
fn unpack(archive: &Path, into: &Path) -> Result<()> {
    let name = into.file_name().unwrap_or_default().to_string_lossy();
    let part = into.with_file_name(format!(".{name}.part"));
    remove(&part)?;
    fs::create_dir_all(&part)?;
    tar::Archive::new(flate2::read::GzDecoder::new(fs::File::open(archive)?)).unpack(&part)?;
    ensure!(PROGRAMS.iter().all(|program| part.join(program).is_file()), "the archive has no {PROGRAMS:?}");
    remove(into)?;
    fs::rename(&part, into)?;
    Ok(())
}

fn remove(folder: &Path) -> std::io::Result<()> {
    match fs::remove_dir_all(folder) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Deletes the versions out of `keep`, and the parts of a download that stopped.
fn prune(install: &Install, keep: &[&str]) {
    let Ok(entries) = fs::read_dir(install.versions()) else { return };
    let current = install.current();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if keep.contains(&name.as_str()) || current.as_deref() == Some(name.as_str()) {
            continue;
        }
        let path = entry.path();
        let result = if path.is_dir() { fs::remove_dir_all(&path) } else { fs::remove_file(&path) };
        if let Err(error) = result {
            tracing::debug!(path = %path.display(), %error, "an old version stays");
        }
    }
}

async fn get(client: &Client, source: &Source<'_>, url: &str, accept: &str) -> Result<Response> {
    let mut request = client
        .get(url)
        .header(USER_AGENT, link::FOLDER)
        .header(ACCEPT, accept)
        .header("X-GitHub-Api-Version", "2022-11-28");
    if let Some(token) = source.token {
        request = request.bearer_auth(token);
    }
    let response = request.send().await.with_context(|| format!("cannot reach {url}"))?;
    match response.status() {
        status if status.is_success() => Ok(response),
        StatusCode::NOT_FOUND => {
            bail!("{url} answers 404: the repository has no release, or it is private and the app has no token")
        }
        status => bail!("{url} answers {status}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_higher_number_is_newer() {
        assert!(newer("2026.12.19.7", "2026.12.18.6"));
        assert!(newer("2026.12.18.10", "2026.12.18.9"));
        assert!(!newer("2026.12.18.6", "2026.12.18.6"));
        assert!(!newer("2026.12.17.9", "2026.12.18.6"));
        assert!(!newer("2026.12.19.7", "0.1.0-dev"), "a build for development never updates");
        assert!(!newer("latest", "2026.12.18.6"));
    }
}
