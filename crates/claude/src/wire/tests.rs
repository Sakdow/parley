use super::*;
use protocol::ToolVerb;
use serde_json::json;

fn read(message: Value) -> Vec<Wire> {
    decode(&message.to_string(), Path::new("/work/demo"))
}

fn event(message: Value) -> Event {
    match &read(message)[..] {
        [Wire::Event(event)] => event.clone(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_line_that_is_not_known_is_shown() {
    assert_eq!(event(json!({"type": "novelty", "a": 1})), {
        Event::Unknown { kind: "novelty".into(), json: json!({"type": "novelty", "a": 1}) }
    });
    let Event::Unknown { kind, .. } = event(json!({"type": "system", "subtype": "new"})) else { panic!() };
    assert_eq!(kind, "system.new");
    let Event::Unknown { kind, .. } =
        event(json!({"type": "assistant", "message": {"content": [{"type": "hologram"}]}}))
    else {
        panic!()
    };
    assert_eq!(kind, "assistant.hologram");
}

#[test]
fn the_notes_of_claude_code_for_itself_show_nothing() {
    let notes = [
        json!({"type": "system", "subtype": "permission_check_status", "tool_use_id": "c", "status": "checking"}),
        json!({"type": "system", "subtype": "session_metadata", "metadata": {"artifacts": [
            {"url": "https://claude.ai/artifact/a", "kind": "frame", "updated_at": "2026-12-23T21:05:48.383Z"}]}}),
        json!({"type": "system", "subtype": "vcs_state_changed", "kind": "push", "cwd": "/work"}),
    ];
    for note in notes {
        assert!(read(note.clone()).is_empty(), "{note}");
    }
}

#[test]
fn a_line_never_fails() {
    let at = Path::new("/");
    let shown = decode("not json {", at);
    assert_eq!(shown, [unknown("text", json!("not json {"))]);
    assert!(decode("  \n", at).is_empty());
    for line in ["null", "3", "[]", "{}", r#"{"type":3}"#] {
        assert_eq!(decode(line, at).len(), 1, "{line}");
    }
    for kind in ["assistant", "user", "result", "system", "stream_event", "control_request", "control_response"] {
        for body in [json!(null), json!([]), json!("x"), json!({"content": 3})] {
            read(json!({"type": kind, "message": body, "event": body, "request": body, "response": body}));
        }
    }
}

#[test]
fn a_text_block_and_an_empty_thinking() {
    let blocks = json!({"type": "assistant", "parent_tool_use_id": "call_1", "message": {"content": [
        {"type": "thinking", "thinking": "", "signature": "x"}, {"type": "text", "text": "Hello"}]}});
    assert_eq!(event(blocks), Event::Text { text: "Hello".into(), parent: Some("call_1".into()) });
}

#[test]
fn the_result_of_a_tool_says_who_refused() {
    let end = |error: bool, meta: Value| {
        let Event::ToolEnd(end) = event(json!({"type": "user", "tool_result_meta": [meta], "message": {"content": [
            {"type": "tool_result", "tool_use_id": "c", "is_error": error, "content": "out"}]}}))
        else {
            panic!()
        };
        end.state
    };
    assert_eq!(end(false, json!({"id": "c"})), ToolState::Done);
    assert_eq!(end(true, json!({"id": "c"})), ToolState::Failed);
    assert_eq!(end(true, json!({"id": "other", "non_execution_kind": "permission-rule"})), ToolState::Failed);
    assert_eq!(end(true, json!({"id": "c", "non_execution_kind": "permission-rule"})), ToolState::Refused);
    let stopped = json!({"id": "c", "non_execution_kind": "user-rejected", "call_ended": "stopped_during_run"});
    assert_eq!(end(true, stopped), ToolState::Failed);
}

#[test]
fn the_output_of_a_tool_is_text() {
    let text = |content: Value| {
        let (text, images) = output(&content);
        assert_eq!(images, Vec::<Vec<u8>>::new());
        text
    };
    assert_eq!(text(json!("a")), "a");
    assert_eq!(
        text(json!([{"type": "tool_reference", "tool_name": "Read"}, {"type": "document"}])),
        "Read\n[document]"
    );
    assert_eq!(text(Value::Null), "");
}

#[test]
fn the_output_of_a_tool_has_its_images() {
    let image = |source: Value| json!({"type": "image", "source": source});
    let sent = json!({"type": "base64", "media_type": "image/png", "data": "iVBORw=="});
    let (text, images) = output(&json!([{"type": "text", "text": "a"}, image(sent)]));
    assert_eq!((text.as_str(), images), ("a", vec![b"\x89PNG".to_vec()]));
    for lost in [json!({"type": "url", "url": "https://example.com/a.png"}), json!({"data": "?"}), json!({"data": ""})]
    {
        assert_eq!(output(&json!([image(lost)])), (Blob::LOST_IMAGE.to_string(), Vec::new()));
    }
}

#[test]
fn a_permission_gives_the_rule_of_always_only_if_it_is_allowed() {
    let ask = |extra: Value| {
        let rule =
            json!({"type": "addRules", "behavior": "allow", "rules": [{"toolName": "Bash", "ruleContent": "ls"}]});
        let mut request = json!({"subtype": "can_use_tool", "tool_name": "Bash", "input": {"command": "ls"},
            "tool_use_id": "c", "decision_reason": "\u{1b}[31mRisky\u{1b}[0m",
            "permission_suggestions": [{"type": "setMode", "mode": "acceptEdits"}, rule]});
        request.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        match read(json!({"type": "control_request", "request_id": "r", "request": request})).remove(0) {
            Wire::Ask { permission, .. } => *permission,
            other => panic!("{other:?}"),
        }
    };
    let permission = ask(json!({}));
    assert_eq!((permission.id.as_str(), permission.verb, permission.target.as_str()), ("r", ToolVerb::Run, "ls"));
    assert_eq!(permission.rule.unwrap()["rules"][0]["ruleContent"], "ls");
    assert_eq!(permission.reason.as_deref(), Some("Risky"));
    assert_eq!(ask(json!({"suppress_always_allow_rule": true})).rule, None);
    assert!(ask(json!({"requires_user_interaction": true})).interactive);
}

#[test]
fn another_request_keeps_its_name() {
    let asked = read(json!({"type": "control_request", "request_id": "r", "request": {"subtype": "elicitation"}}));
    let [Wire::Request { id, kind, .. }] = &asked[..] else { panic!() };
    assert_eq!((id.as_str(), kind.as_str()), ("r", "elicitation"));
}

#[test]
fn the_end_of_a_turn_separates_a_stop_from_an_error() {
    let end = |message: Value| match event(message) {
        Event::TurnEnd(end) => *end,
        other => panic!("{other:?}"),
    };
    let stopped = end(json!({"type": "result", "subtype": "error_during_execution", "is_error": true,
        "terminal_reason": "aborted_tools", "errors": ["[diagnostic]"], "duration_ms": 12}));
    assert!(stopped.interrupted && stopped.error.is_none() && !stopped.alone);
    assert_eq!(stopped.duration, Duration::from_millis(12));
    let failed = end(json!({"type": "result", "subtype": "success", "is_error": true, "result": "API Error: 529"}));
    assert_eq!(failed.error.as_deref(), Some("API Error: 529"));
    let failed = end(json!({"type": "result", "subtype": "error_max_turns", "is_error": true, "errors": []}));
    assert_eq!(failed.error.as_deref(), Some("error_max_turns"));
    let crash = |errors: &[&str]| {
        let end =
            end(json!({"type": "result", "subtype": "error_during_execution", "is_error": true, "errors": errors}));
        end.error.unwrap()
    };
    let facts = "[session_crash] error_name=AbortError api_error_status=none cause_name=none";
    assert_eq!(crash(&["", facts]), "Claude Code stopped by itself (AbortError)");
    assert_eq!(crash(&["[session_crash] error_name=none"]), "Claude Code stopped by itself");
    assert_eq!(crash(&["The disk is full", facts]), "The disk is full");
    let alone = end(json!({"type": "result", "subtype": "success", "origin": {"kind": "task-notification"}}));
    assert!(alone.alone);
}

#[test]
fn a_process_that_cannot_start_gives_its_cause() {
    let refused = read(json!({"type": "result", "subtype": "error_during_execution", "is_error": true,
        "errors": ["No conversation found"], "startup_failure_reason": "resume_target_not_found"}));
    let expected = Wire::Refused { cause: "resume_target_not_found".into(), text: "No conversation found".into() };
    assert_eq!(refused, [expected]);
}

#[test]
fn a_notice_is_a_sentence() {
    let retry = json!({"type": "system", "subtype": "api_retry", "attempt": 2, "max_retries": 10,
        "retry_delay_ms": 3200, "error_status": 529});
    let Event::Notice { text, .. } = event(retry) else { panic!() };
    assert_eq!(text, "Error 529. Attempt 2 of 10 in 4 s.");
    let compact = json!({"type": "system", "subtype": "compact_boundary",
        "compact_metadata": {"trigger": "auto", "pre_tokens": 900, "post_tokens": 80}});
    let Event::Notice { text, .. } = event(compact) else { panic!() };
    assert_eq!(text, "Context compacted from 900 to 80 tokens.");
}

#[test]
fn the_tools_of_a_server_are_counted_by_its_cleaned_name() {
    let init = json!({"type": "system", "subtype": "init", "tools": ["Read", "mcp__my_forge__a", "mcp__my_forge__b"],
        "mcp_servers": [{"name": "my forge", "status": "connected"}, {"name": "off", "status": "needs-auth"}]});
    let [Wire::Turn { ready, .. }] = &read(init)[..] else { panic!() };
    let servers: Vec<_> = ready.servers.iter().map(|s| (s.tools, s.status.clone())).collect();
    assert_eq!(servers, [(2, ServerStatus::Connected), (0, ServerStatus::NeedsAuth)]);
}

#[test]
fn the_start_leaves_the_account_out() {
    let event = started(&json!({"claude_code_version": "2.1.348", "account": {"email": "dev@example.com"},
        "commands": [{"name": "compact", "description": "Free up context", "argumentHint": "<text>"}],
        "models": [{"value": "opus", "displayName": "Opus", "description": "Big"}]}));
    assert!(!format!("{event:?}").contains("example.com"));
    let Event::Started { version, commands, models } = event else { panic!() };
    assert_eq!((version.as_str(), commands[0].hint.as_str(), models[0].name.as_str()), ("2.1.348", "<text>", "Opus"));
}

#[test]
fn the_models_keep_their_order_their_efforts_and_their_age() {
    let event = started(&json!({"models": [
        {"value": "default", "resolvedModel": "claude-opus-5-5", "displayName": "Default (recommended)"},
        {"value": "fable", "resolvedModel": "claude-fable-5-2", "displayName": "Fable 5.2",
            "description": "For your toughest challenges", "supportedEffortLevels": ["low", "xhigh", "turbo"]},
        {"value": "claude-haiku-4-5-20251001", "resolvedModel": "claude-haiku-4-5-20251001",
            "displayName": "Haiku 4.5", "overflow": true},
    ]}));
    let Event::Started { models, .. } = event else { panic!() };
    let fable = ClaudeModel {
        value: "fable".into(),
        name: "Fable 5.2".into(),
        text: "For your toughest challenges".into(),
        resolved: "claude-fable-5-2".into(),
        older: false,
        efforts: vec![Effort::Low, Effort::Xhigh],
    };
    assert_eq!(models[0], fable, "the default of Claude Code stays out: the app has its own");
    assert!(models[1].older && models[1].efforts.is_empty());
    assert!(fable.is("fable") && fable.is("claude-fable-5-2") && !fable.is("claude-fable-5-1"));
}

#[test]
fn a_call_in_the_background_ends_with_its_task_notification() {
    let launch = |result: Value| {
        event(json!({"type": "user", "tool_use_result": result, "message": {"content": [
            {"type": "tool_result", "tool_use_id": "c", "content": "Command running in background with ID: b1."}]}}))
    };
    let backgrounded = Event::Backgrounded { call: "c".into() };
    assert_eq!(launch(json!({"stdout": "", "backgroundTaskId": "b1"})), backgrounded);
    assert_eq!(launch(json!({"isAsync": true, "status": "async_launched", "agentId": "a1"})), backgrounded);
    assert!(matches!(launch(json!({"status": "completed", "agentId": "a1"})), Event::ToolEnd(_)));
    let resumed = json!({"success": true, "message": "Resuming agent a1", "resumedAgentId": "a1"});
    assert_eq!(launch(resumed), backgrounded, "a message to a subagent that stopped runs it again");
    assert!(matches!(launch(json!({"success": true, "message": "Queued"})), Event::ToolEnd(_)));

    let notification = |status: &str| {
        event(json!({"type": "system", "subtype": "task_notification", "task_id": "b1", "tool_use_id": "c",
            "status": status, "summary": "Background command \"Sleep\" completed (exit code 0)"}))
    };
    let Event::TaskEnd { call, state, summary } = notification("completed") else { panic!() };
    assert_eq!((call.as_str(), state), ("c", ToolState::Done));
    assert!(summary.starts_with("Background command"));
    assert!(matches!(notification("failed"), Event::TaskEnd { state: ToolState::Failed, .. }));
    assert!(matches!(notification("stopped"), Event::TaskEnd { state: ToolState::Failed, .. }));
    let alone = json!({"type": "system", "subtype": "task_notification", "task_id": "b1", "status": "completed"});
    assert!(read(alone).is_empty());
}

#[test]
fn a_message_typed_in_the_claude_app_comes_back_and_the_notes_of_claude_code_do_not() {
    let typed = json!({"type": "user", "isReplay": true, "uuid": "u1", "parent_tool_use_id": null,
        "origin": {"kind": "human"}, "message": {"role": "user", "content": [{"type": "text", "text": "Run the tests"}]}});
    assert_eq!(event(typed), Event::Prompted { id: "u1".into(), text: "Run the tests".into() });
    let plain = json!({"type": "user", "isReplay": true, "uuid": "u2", "message": {"role": "user", "content": "Go"}});
    assert_eq!(event(plain), Event::Prompted { id: "u2".into(), text: "Go".into() });
    let synthetic = json!({"type": "user", "isReplay": true, "isSynthetic": true, "uuid": "u3",
        "message": {"role": "user", "content": "A task ended"}});
    assert!(read(synthetic).is_empty());
    let peer = json!({"type": "user", "isReplay": true, "uuid": "u4", "origin": {"kind": "peer", "from": "x"},
        "message": {"role": "user", "content": "Hello"}});
    assert!(read(peer).is_empty());
}

#[test]
fn the_state_of_the_link_of_remote_control_is_shown() {
    let failed =
        json!({"type": "system", "subtype": "bridge_state", "state": "failed", "failure_kind": "ended_elsewhere"});
    assert_eq!(event(failed), Event::Bridge { state: "failed".into(), detail: Some("ended_elsewhere".into()) });
}

#[test]
fn a_thought_that_says_its_kind_is_narration_is_a_text_for_the_user() {
    let thought = |head: &[u8], indexes: Value| {
        let signature = BASE64_STANDARD.encode([head, &[7; 200]].concat());
        let block = json!({"type": "thinking", "thinking": " I found the cause. ", "signature": signature});
        event(json!({"type": "assistant", "message": {"content": [block]}, "narration_block_indexes": indexes}))
    };
    let said = Event::Text { text: "I found the cause.".into(), parent: None };
    let hidden = Event::Thinking { text: "I found the cause.".into(), parent: None };
    assert_eq!(thought(b"\x12\x0bmodel\x32\x09narration", json!(null)), said);
    assert_eq!(thought(b"\x12\x0bmodel\x32\x08thinking", json!(null)), hidden);
    assert_eq!(thought(b"\x12\x0bmodel", json!([0])), said, "the message lists it");
    assert_eq!(thought(b"\x12\x0bmodel", json!([1])), hidden);
    let without = json!({"type": "assistant", "message": {"content": [{"type": "thinking", "thinking": "Hm"}]}});
    assert_eq!(event(without), Event::Thinking { text: "Hm".into(), parent: None });
}
