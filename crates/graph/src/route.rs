use regex::Regex;

const VERBS: &[&str] =
    &["get", "post", "put", "patch", "delete", "head", "options", "all", "route", "any", "controller"];
const MOUNTS: &[&str] = &["HandleFunc", "Handle", "use", "route", "Route", "Mount", "Group"];
const CLIENTS: &[&str] = &["axios", "http", "client", "request", "fetch", "session", "got", "ky", "api", "agent"];

pub fn is_verb(name: &str) -> bool {
    VERBS.iter().any(|verb| name.eq_ignore_ascii_case(verb))
}

/// `true` for `app.get("/x", handler)` and `false` for `axios.get("/x", options)`.
pub fn is_server_call(object: &str, method: &str, arguments: usize) -> bool {
    if MOUNTS.contains(&method) {
        return true;
    }
    let object = object.rsplit('.').next().unwrap_or(object).to_ascii_lowercase();
    is_verb(method) && arguments > 1 && !CLIENTS.iter().any(|client| object.ends_with(client))
}

/// The path of a route, or `None` if the text is something else. Go can put the method before the path.
pub fn clean(text: &str) -> Option<String> {
    let path = match text.split_once(' ') {
        Some((verb, path)) if is_verb(verb) => path,
        Some(_) => return None,
        None => text,
    };
    let letters = path.bytes().filter(u8::is_ascii_alphabetic).count();
    let allowed = |byte: u8| byte.is_ascii_alphanumeric() || b"/_-.:{}<>*[]()\\+?@~".contains(&byte);
    let path = path.trim_end_matches('/');
    (path.starts_with('/') && !path.starts_with("//") && letters > 1 && path.bytes().all(allowed)).then(|| path.into())
}

fn is_parameter(segment: &str) -> bool {
    segment.contains([':', '{', '<', '*', '[', '('])
}

/// The route without the names of its parameters.
pub fn shape(route: &str) -> String {
    let segments = route.split('/').map(|segment| if is_parameter(segment) { "*" } else { segment });
    segments.collect::<Vec<_>>().join("/")
}

/// Finds the calls of a route in the code of another repository.
pub struct Pattern {
    /// A part of the path without parameters. It is in all the lines that the expression accepts.
    pub needle: String,
    expression: Regex,
}

impl Pattern {
    pub fn new(route: &str) -> Option<Self> {
        let mut expression = String::new();
        let mut fixed: Vec<String> = vec![String::new()];
        for segment in route.split('/').skip(1) {
            let last = fixed.last_mut()?;
            last.push('/');
            expression.push('/');
            if is_parameter(segment) {
                expression.push_str(r#"[^/\s"'`?#]+"#);
                fixed.push(String::new());
            } else {
                last.push_str(segment);
                expression.push_str(&regex::escape(segment));
            }
        }
        expression.push_str(r#"/?(?:["'`?#\s),;$]|$)"#);
        let needle = fixed.into_iter().max_by_key(String::len)?;
        Some(Self { needle, expression: Regex::new(&expression).ok()? })
    }

    pub fn is_in(&self, line: &str) -> bool {
        self.expression.is_match(line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_only_paths() {
        assert_eq!(clean("/pages/:id").as_deref(), Some("/pages/:id"));
        assert_eq!(clean("/pages/").as_deref(), Some("/pages"));
        assert_eq!(clean("GET /pages/{id}").as_deref(), Some("/pages/{id}"));
        assert_eq!(clean("/"), None);
        assert_eq!(clean("//cdn.test/x"), None);
        assert_eq!(clean("pages"), None);
        assert_eq!(clean("/a b"), None);
    }

    #[test]
    fn a_client_call_is_not_a_route() {
        assert!(is_server_call("app", "get", 2));
        assert!(is_server_call("http", "HandleFunc", 2));
        assert!(is_server_call("r", "POST", 2));
        assert!(!is_server_call("app", "get", 1));
        assert!(!is_server_call("axios", "get", 2));
        assert!(!is_server_call("this.http", "get", 2));
        assert!(!is_server_call("httpClient", "Get", 2));
    }

    #[test]
    fn the_shape_hides_the_names_of_the_parameters() {
        assert_eq!(shape("/pages/:id/lines"), shape("/pages/{page}/lines"));
        assert_ne!(shape("/pages/:id/lines"), shape("/pages/:id"));
    }

    #[test]
    fn finds_a_route_with_its_parameters() {
        let pattern = Pattern::new("/pages/:id/summary").unwrap();
        assert_eq!(pattern.needle, "/summary");
        for line in [
            "fetch(`${base}/pages/${page.id}/summary`)",
            "url = f\"/pages/{id}/summary?full=1\"",
            "GET /api/v1/pages/12/summary/",
        ] {
            assert!(pattern.is_in(line), "{line}");
        }
        for line in ["fetch('/pages/12')", "fetch('/pages/12/summary/lines')", "fetch('/pages/summary')"] {
            assert!(!pattern.is_in(line), "{line}");
        }
    }
}
