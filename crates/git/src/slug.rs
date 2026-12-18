/// `owner/name` from the address of a remote. `None` for a folder or an address with less than two segments.
///
/// A forge can live under a path, so only the last two segments count.
pub fn parse(url: &str) -> Option<String> {
    let url = url.trim();
    let path = match url.split_once("://") {
        Some(("file", _)) => return None,
        Some((_, rest)) => rest.split_once('/')?.1,
        None => scp_path(url)?,
    };
    let path = path.trim_end_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let mut segments = path.rsplit('/').filter(|segment| !segment.is_empty());
    let (name, owner) = (segments.next()?, segments.next()?);
    Some(format!("{owner}/{name}"))
}

/// The path of `user@host:path` or `[user@host:port]:path`. Git reads `./a:b` and `/a:b` as folders.
fn scp_path(url: &str) -> Option<&str> {
    let (host, path) = url.rsplit_once("]:").or_else(|| url.split_once(':'))?;
    (!host.contains('/')).then_some(path)
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn every_form_of_address_gives_the_same_slug() {
        for url in [
            "git@forge.test:team/repo.git",
            "git@forge.test:team/repo",
            "git@forge.test:/team/repo.git",
            "forge.test:team/repo.git",
            "[git@forge.test:2222]:team/repo.git",
            "git@[::1]:team/repo.git",
            "ssh://git@forge.test/team/repo.git",
            "ssh://git@forge.test:2222/team/repo.git",
            "ssh://git@[::1]:2222/team/repo.git",
            "https://forge.test/team/repo",
            "https://forge.test/team/repo.git/",
            "https://user:secret@forge.test:8443/team/repo.git",
            "https://forge.test/git/team/repo.git",
            "git://forge.test/team/repo.git",
            "  https://forge.test/team/repo.git\n",
        ] {
            assert_eq!(parse(url).as_deref(), Some("team/repo"), "{url}");
        }
    }

    #[test]
    fn a_name_keeps_its_dots() {
        assert_eq!(parse("git@forge.test:team/repo.js.git").as_deref(), Some("team/repo.js"));
        assert_eq!(parse("git@forge.test:team/.github").as_deref(), Some("team/.github"));
    }

    #[test]
    fn a_folder_has_no_slug() {
        for url in [
            "/srv/git/repo.git",
            "../repo",
            "./a:b/c",
            "file:///srv/team/repo.git",
            "",
            "https://forge.test",
            "host:repo",
        ] {
            assert_eq!(parse(url), None, "{url}");
        }
    }
}
