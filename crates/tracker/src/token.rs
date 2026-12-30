/// The API token of the account. It does not show in a log.
#[derive(Clone, PartialEq, Eq)]
pub struct Token(String);

impl Token {
    pub fn new(text: &str) -> Self {
        Self(text.trim().to_string())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Token(hidden)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_loses_its_spaces_and_hides_itself() {
        let token = Token::new("  secret\n");
        assert_eq!((token.expose(), token.is_empty()), ("secret", false));
        assert_eq!(format!("{token:?}"), "Token(hidden)");
        assert!(Token::new(" \n").is_empty());
    }
}
