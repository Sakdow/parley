//! A line of `claude` that the app does not expect never stops the engine. The lines are random text, and random JSON
//! built from the words of the stream, so the decoder goes deep into the messages.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use proptest::{prelude::*, test_runner::RngSeed};
use serde_json::{Map, Value};
use std::path::Path;

const KEYS: [&str; 22] = [
    "type",
    "subtype",
    "message",
    "content",
    "event",
    "delta",
    "text",
    "thinking",
    "id",
    "name",
    "input",
    "tool_use_id",
    "is_error",
    "parent_tool_use_id",
    "session_id",
    "response",
    "request",
    "request_id",
    "usage",
    "error",
    "result",
    "content_block",
];
const WORDS: [&str; 22] = [
    "assistant",
    "user",
    "result",
    "system",
    "stream_event",
    "control_request",
    "control_response",
    "tool_use",
    "tool_result",
    "text",
    "thinking",
    "init",
    "content_block_delta",
    "content_block_start",
    "message_start",
    "text_delta",
    "rate_limit_event",
    "auth_status",
    "can_use_tool",
    "success",
    "error_during_execution",
    "Bash",
];

fn value() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::Bool),
        any::<i64>().prop_map(Value::from),
        prop::sample::select(WORDS.to_vec()).prop_map(Value::from),
        ".{0,12}".prop_map(Value::String),
    ];
    leaf.prop_recursive(5, 64, 6, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..4).prop_map(Value::Array),
            prop::collection::vec((prop::sample::select(KEYS.to_vec()), inner), 0..6).prop_map(|pairs| {
                Value::Object(pairs.into_iter().map(|(key, value)| (key.to_owned(), value)).collect::<Map<_, _>>())
            }),
        ]
    })
}

proptest! {
    // One seed, so a run on another computer finds the same stories. A new seed is a new search.
    #![proptest_config(ProptestConfig {
        cases: 2000,
        rng_seed: RngSeed::Fixed(1),
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn any_text_decodes_without_a_stop(line in ".{0,300}") {
        claude::wire::decode(&line, Path::new("/code/repo"));
    }

    #[test]
    fn any_message_of_the_stream_decodes_without_a_stop(message in value(), kind in prop::sample::select(WORDS.to_vec())) {
        let message = match message {
            Value::Object(mut fields) => {
                fields.insert("type".into(), kind.into());
                Value::Object(fields)
            }
            other => other,
        };
        claude::wire::decode(&message.to_string(), Path::new("/code/repo"));
    }
}
