use std::{cmp::Ordering, iter::Peekable, str::Chars};

/// Puts `file2` before `file10` and ignores the case. The case decides only between equal names.
pub(crate) fn compare(a: &str, b: &str) -> Ordering {
    let (mut left, mut right) = (a.chars().peekable(), b.chars().peekable());
    loop {
        let order = match (left.peek(), right.peek()) {
            (None, None) => return a.cmp(b),
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let (x, y) = (number(&mut left), number(&mut right));
                x.len().cmp(&y.len()).then(x.cmp(&y))
            }
            (Some(x), Some(y)) => {
                let order = x.to_lowercase().cmp(y.to_lowercase());
                left.next();
                right.next();
                order
            }
        };
        if order != Ordering::Equal {
            return order;
        }
    }
}

/// The digits without the zeros in front, so a longer text is a larger number.
fn number(chars: &mut Peekable<Chars>) -> String {
    let mut digits = String::new();
    while let Some(digit) = chars.next_if(char::is_ascii_digit) {
        if digit != '0' || !digits.is_empty() {
            digits.push(digit);
        }
    }
    digits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_sort_by_value_and_case_does_not_count() {
        let mut names = ["file10", "File2", "a", "B", "file2", "file02", "file", "10", "9", "é", "z"];
        names.sort_by(|a, b| compare(a, b));
        assert_eq!(names, ["9", "10", "a", "B", "file", "File2", "file02", "file2", "file10", "z", "é"]);
    }

    #[test]
    fn a_number_longer_than_an_integer_still_sorts() {
        let (small, large) = ("1".repeat(40), "1".repeat(41));
        assert_eq!(compare(&small, &large), Ordering::Less);
        assert_eq!(compare(&large, &large), Ordering::Equal);
    }
}
