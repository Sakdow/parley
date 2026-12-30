//! What the map lights: the part of the user and what it touches, a change, a way, or what the user looks for.

use super::Way;
use protocol::{MapLevel, MapPart, Touched};

/// The places in the level of the parts and of the links that show in full. `None` lights everything.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Light {
    parts: Option<Vec<usize>>,
    links: Option<Vec<usize>>,
}

/// What the user does with the map. The first that is there decides.
#[derive(Default)]
pub struct Wish<'a> {
    pub way: Option<&'a Way>,
    pub text: &'a str,
    pub change: Option<Touched>,
    /// The part that the user picked, or the one under the pointer.
    pub near: Option<usize>,
}

impl Light {
    pub fn of(level: &MapLevel, wish: &Wish) -> Self {
        let place = |id: &str| level.parts.iter().position(|part| part.id == id);
        if let Some(way) = wish.way {
            let parts = way.path.steps.iter().filter_map(|step| place(&step.part)).collect();
            let links = level.links.iter().enumerate().filter(|(_, link)| way.path.takes(&link.from, &link.to));
            return Self { parts: Some(parts), links: Some(links.map(|(at, _)| at).collect()) };
        }
        if !wish.text.is_empty() {
            let parts = (0..level.parts.len()).filter(|at| matches(&level.parts[*at], wish.text)).collect();
            return Self { parts: Some(parts), links: Some(Vec::new()) };
        }
        if let Some(change) = wish.change.clone().filter(|change| !change.parts.is_empty()) {
            return Self { parts: Some(change.parts), links: Some(change.links) };
        }
        let Some(near) = wish.near else { return Self::default() };
        let Some(id) = level.parts.get(near).map(|part| &part.id) else { return Self::default() };
        let links = level.links.iter().enumerate().filter(|(_, link)| link.from == *id || link.to == *id);
        let links: Vec<usize> = links.map(|(at, _)| at).collect();
        let ends = links.iter().flat_map(|at| [&level.links[*at].from, &level.links[*at].to]);
        let parts = std::iter::once(near).chain(ends.filter_map(|id| place(id))).collect();
        Self { parts: Some(parts), links: Some(links) }
    }

    pub fn has_part(&self, at: usize) -> bool {
        self.parts.as_ref().is_none_or(|parts| parts.contains(&at))
    }

    pub fn has_link(&self, at: usize) -> bool {
        self.links.as_ref().is_none_or(|links| links.contains(&at))
    }
}

/// The text is in the name or in the path of the part, in any case.
pub fn matches(part: &MapPart, text: &str) -> bool {
    let text = text.trim().to_lowercase();
    part.name.to_lowercase().contains(&text) || part.path.to_lowercase().contains(&text)
}

#[cfg(test)]
mod tests {
    use super::super::layout::tests::{level, link};
    use super::*;
    use protocol::Change3::Same;
    use std::prelude::v1::test;

    fn lit(light: &Light) -> (Vec<usize>, Vec<usize>) {
        ((0..4).filter(|at| light.has_part(*at)).collect(), (0..2).filter(|at| light.has_link(*at)).collect())
    }

    #[test]
    fn the_first_wish_decides() {
        let level =
            level(&["cli", "query", "store", "text"], vec![link("cli", "query", Same), link("query", "store", Same)]);
        let near = |at| Light::of(&level, &Wish { near: Some(at), ..Wish::default() });
        assert_eq!(lit(&Light::of(&level, &Wish::default())), (vec![0, 1, 2, 3], vec![0, 1]), "nothing is dark");
        assert_eq!(lit(&near(0)), (vec![0, 1], vec![0]));
        assert_eq!(lit(&near(3)), (vec![3], vec![]));
        let change = Some(Touched { parts: vec![1, 2], links: vec![1] });
        let wish = Wish { near: Some(0), change: change.clone(), ..Wish::default() };
        assert_eq!(lit(&Light::of(&level, &wish)), (vec![1, 2], vec![1]));
        let wish = Wish { text: "ST", change, ..Wish::default() };
        assert_eq!(lit(&Light::of(&level, &wish)), (vec![2], vec![]));
        let nowhere = Wish { change: Some(Touched::default()), ..Wish::default() };
        assert_eq!(lit(&Light::of(&level, &nowhere)).0.len(), 4, "a change without a place darkens nothing");
    }
}
