use crate::Event;
use std::time::Duration;
use tokio::time::Instant;

/// The shortest time between two pieces of live text.
pub const TEXT_EVERY: Duration = Duration::from_millis(50);

/// Groups the live text. The first piece goes out at once, so the user sees the answer start.
#[derive(Default)]
pub(crate) struct Coalescer {
    held: String,
    parent: Option<String>,
    last: Option<Instant>,
}

impl Coalescer {
    pub fn push(&mut self, text: &str, parent: Option<String>, now: Instant) -> Option<Event> {
        let other = if parent != self.parent { self.flush() } else { None };
        self.parent = parent;
        self.held.push_str(text);
        if other.is_some() {
            return other;
        }
        self.tick(now)
    }

    pub fn due(&self) -> Option<Instant> {
        if self.held.is_empty() { None } else { self.last.map(|last| last + TEXT_EVERY) }
    }

    pub fn tick(&mut self, now: Instant) -> Option<Event> {
        if self.last.is_some_and(|last| now < last + TEXT_EVERY) {
            return None;
        }
        let event = self.flush()?;
        self.last = Some(now);
        Some(event)
    }

    pub fn flush(&mut self) -> Option<Event> {
        if self.held.is_empty() {
            return None;
        }
        Some(Event::TextDelta { text: std::mem::take(&mut self.held), parent: self.parent.clone() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(event: Option<Event>) -> Option<String> {
        match event {
            Some(Event::TextDelta { text, .. }) => Some(text),
            None => None,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_first_piece_is_immediate_and_the_next_ones_wait() {
        let (mut c, t) = (Coalescer::default(), Instant::now());
        assert_eq!(text(c.push("a", None, t)).as_deref(), Some("a"));
        assert_eq!(c.due(), None);
        assert_eq!(text(c.push("b", None, t + Duration::from_millis(10))), None);
        assert_eq!(text(c.push("c", None, t + Duration::from_millis(20))), None);
        assert_eq!(c.due(), Some(t + TEXT_EVERY));
        assert_eq!(text(c.tick(t + Duration::from_millis(49))), None);
        assert_eq!(text(c.tick(t + TEXT_EVERY)).as_deref(), Some("bc"));
        assert_eq!(text(c.tick(t + TEXT_EVERY * 3)), None);
    }

    #[test]
    fn a_flush_gives_what_is_held() {
        let (mut c, t) = (Coalescer::default(), Instant::now());
        c.push("a", None, t);
        c.push("b", None, t);
        assert_eq!(text(c.flush()).as_deref(), Some("b"));
        assert_eq!(text(c.flush()), None);
    }

    #[test]
    fn two_speakers_never_mix() {
        let (mut c, t) = (Coalescer::default(), Instant::now());
        c.push("a", None, t);
        c.push("b", None, t);
        let first = c.push("sub", Some("call".into()), t);
        assert_eq!(first, Some(Event::TextDelta { text: "b".into(), parent: None }));
        assert_eq!(c.flush(), Some(Event::TextDelta { text: "sub".into(), parent: Some("call".into()) }));
    }
}
