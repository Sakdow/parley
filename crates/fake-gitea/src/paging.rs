use percent_encoding::percent_decode_str;

/// The largest page that Gitea returns, whatever the client asks.
pub const MAX_PAGE: usize = 50;

/// The query string of a request.
#[derive(Debug, Default)]
pub struct Query(Vec<(String, String)>);

impl Query {
    pub fn parse(text: &str) -> Self {
        let decode = |s: &str| decode(&s.replace('+', " "));
        Self(
            text.split('&')
                .filter(|p| !p.is_empty())
                .map(|p| p.split_once('=').unwrap_or((p, "")))
                .map(|(k, v)| (decode(k), decode(v)))
                .collect(),
        )
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }

    pub fn is_true(&self, key: &str) -> bool {
        matches!(self.get(key), Some("true" | "1"))
    }

    fn number(&self, key: &str) -> usize {
        self.get(key).and_then(|v| v.parse().ok()).unwrap_or(0)
    }
}

pub fn decode(text: &str) -> String {
    percent_decode_str(text).decode_utf8_lossy().into_owned()
}

pub struct Page<T> {
    pub items: Vec<T>,
    pub total: usize,
    pub next: Option<usize>,
}

pub fn page<T>(items: Vec<T>, query: &Query, default: usize) -> Page<T> {
    let size = match query.number("limit") {
        0 => default,
        asked => asked.min(MAX_PAGE),
    };
    let number = query.number("page").max(1);
    let total = items.len();
    let items = items.into_iter().skip((number - 1) * size).take(size).collect();
    Page { items, total, next: (number * size < total).then_some(number + 1) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_never_holds_more_than_the_maximum() {
        let first = page((0..120).collect(), &Query::parse("limit=500"), 20);
        assert_eq!((first.items.len(), first.total, first.next), (50, 120, Some(2)));
        let last = page((0..120).collect::<Vec<_>>(), &Query::parse("limit=50&page=3"), 20);
        assert_eq!((last.items.len(), last.next), (20, None));
    }

    #[test]
    fn the_query_is_decoded() {
        let query = Query::parse("q=a+b%2Fc&created=true&empty");
        assert_eq!(query.get("q"), Some("a b/c"));
        assert!(query.is_true("created"));
        assert_eq!(query.get("empty"), Some(""));
    }
}
