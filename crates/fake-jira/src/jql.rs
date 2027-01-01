//! The part of JQL that the server understands: `AND`, `OR`, `NOT`, the parentheses, the comparisons and `ORDER BY`.

use crate::{SprintSpec, server::account, state::Ticket};
use std::{cmp::Ordering, iter::Peekable, vec::IntoIter};

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Word(String),
    Text(String),
    Sign(String),
}

#[derive(Debug, Clone, PartialEq)]
enum Rule {
    All(Vec<Rule>),
    Any(Vec<Rule>),
    Not(Box<Rule>),
    Test { field: String, sign: String, values: Vec<String> },
}

#[derive(Debug)]
pub struct Search {
    rule: Rule,
    /// The fields, and `true` for the largest first.
    order: Vec<(String, bool)>,
}

/// Who asks, and when.
pub struct Now<'a> {
    pub by: &'a str,
    pub at: i64,
    /// A ticket has the names of its sprints, and a query has their ids.
    pub sprints: &'a [SprintSpec],
}

const FIELDS: [&str; 14] = [
    "project",
    "key",
    "statuscategory",
    "status",
    "updated",
    "created",
    "assignee",
    "reporter",
    "watcher",
    "labels",
    "issuetype",
    "priority",
    "parent",
    "sprint",
];

type Tokens = Peekable<IntoIter<Token>>;

fn wrong(what: &str) -> String {
    format!("Error in the JQL Query: {what}")
}

fn tokens(text: &str) -> Result<Vec<Token>, String> {
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(first) = chars.next() {
        match first {
            c if c.is_whitespace() => {}
            '"' | '\'' => {
                let mut text = String::new();
                loop {
                    match chars.next() {
                        Some('\\') => text.extend(chars.next()),
                        Some(c) if c == first => break,
                        Some(c) => text.push(c),
                        None => return Err(wrong("The quoted string has not been completed.")),
                    }
                }
                out.push(Token::Text(text));
            }
            '(' | ')' | ',' => out.push(Token::Sign(first.into())),
            '=' | '!' | '>' | '<' => {
                let two = first != '=' && chars.next_if_eq(&'=').is_some();
                out.push(Token::Sign(if two { format!("{first}=") } else { first.into() }));
            }
            _ => {
                let mut word = String::from(first);
                while let Some(c) = chars.next_if(|c| !c.is_whitespace() && !"\"'(),=!<>".contains(*c)) {
                    word.push(c);
                }
                out.push(Token::Word(word));
            }
        }
    }
    Ok(out)
}

fn takes(tokens: &mut Tokens, word: &str) -> bool {
    tokens.next_if(|t| matches!(t, Token::Word(w) if w.eq_ignore_ascii_case(word))).is_some()
}

fn sign(tokens: &mut Tokens, sign: &str) -> bool {
    tokens.next_if(|t| matches!(t, Token::Sign(s) if s == sign)).is_some()
}

pub fn parse(text: &str) -> Result<Search, String> {
    let mut tokens = tokens(text)?.into_iter().peekable();
    if tokens.peek().is_none_or(|t| matches!(t, Token::Word(w) if w.eq_ignore_ascii_case("order"))) {
        return Err("Unbounded JQL queries are not allowed here. Add a search restriction to your query.".into());
    }
    let rule = any(&mut tokens)?;
    let mut order = Vec::new();
    if takes(&mut tokens, "order") {
        if !takes(&mut tokens, "by") {
            return Err(wrong("Expecting 'by' after 'order'."));
        }
        loop {
            let field = field(&mut tokens)?;
            let down = takes(&mut tokens, "desc") || !takes(&mut tokens, "asc");
            order.push((field, down));
            if !sign(&mut tokens, ",") {
                break;
            }
        }
    }
    match tokens.next() {
        None => Ok(Search { rule, order }),
        Some(token) => Err(wrong(&format!("Expecting an operator before {token:?}."))),
    }
}

fn any(tokens: &mut Tokens) -> Result<Rule, String> {
    let mut rules = vec![all(tokens)?];
    while takes(tokens, "or") {
        rules.push(all(tokens)?);
    }
    Ok(Rule::Any(rules))
}

fn all(tokens: &mut Tokens) -> Result<Rule, String> {
    let mut rules = vec![one(tokens)?];
    while takes(tokens, "and") {
        rules.push(one(tokens)?);
    }
    Ok(Rule::All(rules))
}

fn one(tokens: &mut Tokens) -> Result<Rule, String> {
    if takes(tokens, "not") {
        return Ok(Rule::Not(Box::new(one(tokens)?)));
    }
    if sign(tokens, "(") {
        let rule = any(tokens)?;
        return if sign(tokens, ")") { Ok(rule) } else { Err(wrong("Expecting ')' before the end of the query.")) };
    }
    let field = field(tokens)?;
    let compare = match tokens.next() {
        Some(Token::Sign(sign)) if !"(),".contains(&sign) => sign,
        Some(Token::Word(word)) if word.eq_ignore_ascii_case("in") => "=".into(),
        Some(Token::Word(word)) if word.eq_ignore_ascii_case("not") && takes(tokens, "in") => "!=".into(),
        _ => return Err(wrong(&format!("Expecting an operator after '{field}'."))),
    };
    let mut values = Vec::new();
    if sign(tokens, "(") {
        while !sign(tokens, ")") {
            values.push(value(tokens)?);
            sign(tokens, ",");
        }
    } else {
        values.push(value(tokens)?);
    }
    Ok(Rule::Test { field, sign: compare, values })
}

fn field(tokens: &mut Tokens) -> Result<String, String> {
    let name = match tokens.next() {
        Some(Token::Word(name) | Token::Text(name)) => name,
        _ => return Err(wrong("Expecting a field name.")),
    };
    let known = FIELDS.iter().find(|f| f.eq_ignore_ascii_case(&name));
    let unknown = || format!("Field '{name}' does not exist or you do not have permission to view it.");
    known.map(|f| f.to_string()).ok_or_else(unknown)
}

fn value(tokens: &mut Tokens) -> Result<String, String> {
    match tokens.next() {
        Some(Token::Word(word)) if sign(tokens, "(") => {
            let known = sign(tokens, ")") && word == "currentUser";
            if known { Ok("currentUser()".into()) } else { Err(wrong(&format!("Unable to find function '{word}'."))) }
        }
        Some(Token::Word(text) | Token::Text(text)) => Ok(text),
        _ => Err(wrong("Expecting a value.")),
    }
}

impl Search {
    /// The values that the query names for a field. Jira refuses a query with a project that does not exist.
    pub fn values(&self, of: &str) -> Vec<&str> {
        fn walk<'a>(rule: &'a Rule, of: &str, out: &mut Vec<&'a str>) {
            match rule {
                Rule::All(rules) | Rule::Any(rules) => rules.iter().for_each(|r| walk(r, of, out)),
                Rule::Not(rule) => walk(rule, of, out),
                Rule::Test { field, values, .. } if field == of => out.extend(values.iter().map(String::as_str)),
                Rule::Test { .. } => {}
            }
        }
        let mut out = Vec::new();
        walk(&self.rule, of, &mut out);
        out
    }

    pub fn holds(&self, ticket: &Ticket, now: &Now) -> bool {
        holds(&self.rule, ticket, now)
    }

    pub fn compare(&self, a: &Ticket, b: &Ticket) -> Ordering {
        let by = |(field, down): &(String, bool)| {
            let order = match field.as_str() {
                "updated" => a.updated.cmp(&b.updated),
                "created" => a.created.cmp(&b.created),
                _ => a.id.cmp(&b.id),
            };
            if *down { order.reverse() } else { order }
        };
        self.order.iter().map(by).find(|o| o.is_ne()).unwrap_or(Ordering::Equal)
    }
}

fn holds(rule: &Rule, ticket: &Ticket, now: &Now) -> bool {
    match rule {
        Rule::All(rules) => rules.iter().all(|r| holds(r, ticket, now)),
        Rule::Any(rules) => rules.iter().any(|r| holds(r, ticket, now)),
        Rule::Not(rule) => !holds(rule, ticket, now),
        Rule::Test { field, sign, values } => match field.as_str() {
            "updated" => date(ticket.updated, sign, values, now.at),
            "created" => date(ticket.created, sign, values, now.at),
            _ => {
                let has = facts(ticket, field, now.sprints);
                let same = |value: &String| {
                    let value = if value == "currentUser()" { account(now.by) } else { value.clone() };
                    has.iter().any(|h| h.eq_ignore_ascii_case(&value))
                };
                let found = values.iter().any(same);
                if sign == "!=" { !has.is_empty() && !found } else { found }
            }
        },
    }
}

fn facts(ticket: &Ticket, field: &str, sprints: &[SprintSpec]) -> Vec<String> {
    let spec = &ticket.spec;
    match field {
        "project" => vec![ticket.project().into()],
        "key" => vec![spec.key.clone()],
        "statuscategory" => match ticket.status.category {
            "new" => vec!["new".into(), "To Do".into()],
            "done" => vec!["done".into()],
            other => vec![other.into(), "In Progress".into()],
        },
        "status" => vec![ticket.status.name.into()],
        "assignee" => spec.assignee.iter().map(|n| account(n)).collect(),
        "reporter" => spec.reporter.iter().map(|n| account(n)).collect(),
        "watcher" => spec.watchers.iter().map(|n| account(n)).collect(),
        "labels" => spec.labels.clone(),
        "issuetype" => vec![spec.kind.clone()],
        "parent" => spec.parent.iter().cloned().collect(),
        "sprint" => {
            let of = |(at, one): (usize, &SprintSpec)| spec.sprints.contains(&one.name).then(|| (at + 1).to_string());
            sprints.iter().enumerate().filter_map(of).collect()
        }
        _ => vec![spec.priority.clone()],
    }
}

/// Only the dates from now, such as `-14d`.
fn date(at: i64, sign: &str, values: &[String], now: i64) -> bool {
    let span = |text: &str| {
        let (number, unit) = text.split_at_checked(text.len().checked_sub(1)?)?;
        let unit = match unit {
            "m" => 60_000,
            "h" => 3_600_000,
            "d" => 86_400_000,
            "w" => 604_800_000,
            _ => return None,
        };
        Some(number.parse::<i64>().ok()? * unit)
    };
    let Some(limit) = values.first().and_then(|v| span(v)).map(|s| now + s) else { return false };
    match sign {
        ">" => at > limit,
        ">=" => at >= limit,
        "<" => at < limit,
        "<=" => at <= limit,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{TicketSpec, state::State};

    fn found(jql: &str) -> Vec<String> {
        let mut state = State::default();
        for spec in [
            TicketSpec::new("SHOP-1", "Open").assignee("Wren").label("a \"b\""),
            TicketSpec::new("SHOP-2", "Old").status("Done").age_hours(24 * 30),
            TicketSpec::new("OPS-3", "Other")
                .status("In Progress")
                .watcher("Wren")
                .age_hours(48)
                .parent("SHOP-2")
                .sprint("Two"),
        ] {
            state.add(spec);
        }
        let search = parse(jql).unwrap();
        let sprints = [SprintSpec::closed("One", 1), SprintSpec::active("Two")];
        let now = Now { by: "Wren", at: state.tick(), sprints: &sprints };
        let mut tickets: Vec<_> = state.tickets.iter().filter(|t| search.holds(t, &now)).collect();
        tickets.sort_by(|a, b| search.compare(a, b));
        tickets.iter().map(|t| t.spec.key.clone()).collect()
    }

    #[test]
    fn the_rules_combine_as_in_jira() {
        for (jql, keys) in [
            ("project = SHOP", vec!["SHOP-1", "SHOP-2"]),
            ("project in (\"shop\", OPS) AND statusCategory != Done order by created desc", vec!["SHOP-1", "OPS-3"]),
            ("project = SHOP AND statusCategory = Done OR watcher = currentUser()", vec!["SHOP-2", "OPS-3"]),
            ("project = SHOP AND (updated >= -14d OR status = Done) AND NOT assignee = currentUser()", vec!["SHOP-2"]),
            ("labels = \"a \\\"b\\\"\"", vec!["SHOP-1"]),
            ("assignee not in (nobody)", vec!["SHOP-1"]),
            ("parent = \"SHOP-2\"", vec!["OPS-3"]),
            ("sprint in (1, 2)", vec!["OPS-3"]),
            ("sprint in (1)", vec![]),
        ] {
            assert_eq!(found(jql), keys, "{jql}");
        }
    }

    #[test]
    fn a_wrong_query_says_why() {
        for (jql, part) in [
            ("order by created", "Unbounded"),
            ("", "Unbounded"),
            ("strange = 1", "Field 'strange'"),
            ("project = \"SHOP", "quoted"),
            ("(project = SHOP", "')'"),
            ("project SHOP", "operator"),
            ("project = SHOP SHOP", "operator"),
            ("assignee = members()", "function"),
        ] {
            assert!(parse(jql).unwrap_err().contains(part), "{jql}");
        }
    }
}
