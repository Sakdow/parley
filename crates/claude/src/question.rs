use protocol::Choice;
use serde_json::{Map, Value};

/// The tool that Claude Code uses to ask the user. It arrives as an interactive [`crate::Permission`].
pub const ASK_TOOL: &str = "AskUserQuestion";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    pub text: String,
    pub choices: Vec<Choice>,
    pub many: bool,
}

/// The questions in the input of [`ASK_TOOL`].
pub fn questions(input: &Value) -> Vec<Question> {
    let text = |value: &Value, key: &str| value.get(key).and_then(Value::as_str).unwrap_or_default().to_owned();
    let list = |value: &Value, key: &str| value.get(key).and_then(Value::as_array).cloned().unwrap_or_default();
    list(input, "questions")
        .iter()
        .map(|q| Question {
            text: text(q, "question"),
            choices: list(q, "options")
                .iter()
                .map(|o| Choice { label: text(o, "label"), detail: text(o, "description") })
                .collect(),
            many: q.get("multiSelect").and_then(Value::as_bool).unwrap_or(false),
        })
        .collect()
}

/// The input to allow with, so that Claude reads the answers. `answers` has one text for each question, in order. For
/// many choices, the text is their labels with ", " between them.
pub fn answered(input: &Value, answers: &[String]) -> Value {
    let pairs = questions(input).into_iter().zip(answers).map(|(q, a)| (q.text, Value::String(a.clone())));
    let answers: Map<String, Value> = pairs.collect();
    let mut input = input.clone();
    if let Some(fields) = input.as_object_mut() {
        fields.insert("answers".into(), answers.into());
    }
    input
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_question_keeps_its_choices_and_takes_an_answer() {
        let input = json!({"questions": [{
            "question": "Tea or coffee?", "header": "Drink", "multiSelect": false,
            "options": [{"label": "Tea", "description": "Hot"}, {"label": "Coffee", "description": "Hotter"}],
        }]});
        let asked = questions(&input);
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].text, "Tea or coffee?");
        assert_eq!(asked[0].choices[1], Choice { label: "Coffee".into(), detail: "Hotter".into() });
        assert!(!asked[0].many);
        let reply = answered(&input, &["Coffee".into()]);
        assert_eq!(reply["answers"], json!({"Tea or coffee?": "Coffee"}));
        assert_eq!(reply["questions"], input["questions"]);
    }

    #[test]
    fn a_bad_input_has_no_question() {
        assert!(questions(&json!({"questions": "what"})).is_empty());
        assert!(questions(&Value::Null).is_empty());
    }
}
