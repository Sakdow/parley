//! The people that a comment calls: `@Name` for the user, and a sign with the identifier for the tracker.

use protocol::Person;

/// The names of the people in the sign that the tracker reads.
pub(super) fn with_calls(text: &str, people: &[Person]) -> String {
    let mut people: Vec<&Person> = people.iter().collect();
    // A name can start another one.
    people.sort_by_key(|person| std::cmp::Reverse(person.name.len()));
    people.dedup();
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('@') {
        let (before, after) = (&rest[..at], &rest[at + 1..]);
        out.push_str(before);
        let is_called = |person: &&&Person| {
            let rest = after.strip_prefix(person.name.as_str());
            rest.is_some_and(|rest| !rest.starts_with(char::is_alphanumeric))
        };
        match people.iter().find(is_called) {
            Some(person) => {
                out.push_str(&format!("@[{}]({})", person.name, person.id));
                rest = &after[person.name.len()..];
            }
            None => {
                out.push('@');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The text that the user wrote, from the one that the tracker reads.
pub(super) fn without_calls(text: &str, people: &[Person]) -> String {
    people.iter().fold(text.to_string(), |text, person| {
        text.replace(&format!("@[{}]({})", person.name, person.id), &format!("@{}", person.name))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tracker_knows_the_person_that_a_comment_calls() {
        let person = |name: &str| Person { id: format!("id-{}", name.len()), name: name.into() };
        let people = [person("Wren"), person("Wren Ash"), person("Heron")];
        let sent = with_calls("@Wren Ash, see me@home and @Heron", &people);
        assert_eq!(sent, "@[Wren Ash](id-8), see me@home and @[Heron](id-5)");
        assert_eq!(without_calls(&sent, &people), "@Wren Ash, see me@home and @Heron");
        assert_eq!(with_calls("@nobody", &people), "@nobody");
        assert_eq!(with_calls("@Herons, @Heron.", &people), "@Herons, @[Heron](id-5).");
    }
}
