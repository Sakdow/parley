use protocol::{Gauge, Limits, Share, Timestamp};
use serde_json::Value;

/// The label of the extra credits in `Limits::others`. The other labels are names of models.
pub const EXTRA_USAGE: &str = "extra_usage";

/// Habits that come from a named agent, skill, plugin or server. The second name is the list with the names.
const NAMED: [(&str, &str); 4] =
    [("agent", "agents"), ("skill", "skills"), ("plugin", "plugins"), ("mcp_server", "mcp_servers")];

/// The answer to `get_usage`.
pub(crate) fn from_usage(reply: &Value, at: Timestamp) -> Limits {
    let windows = &reply["rate_limits"];
    let mut others: Vec<(String, Gauge)> = Vec::new();
    for model in windows["model_scoped"].as_array().into_iter().flatten() {
        if let (Some(name), Some(gauge)) = (model["display_name"].as_str(), gauge(model)) {
            others.push((name.to_owned(), gauge));
        }
    }
    for (key, name) in [("seven_day_opus", "Opus"), ("seven_day_sonnet", "Sonnet")] {
        if let Some(gauge) = gauge(&windows[key]).filter(|_| others.iter().all(|(n, _)| n != name)) {
            others.push((name.to_owned(), gauge));
        }
    }
    let extra = &windows["extra_usage"];
    if extra["is_enabled"] == true
        && let Some(gauge) = gauge(extra)
    {
        others.push((EXTRA_USAGE.to_owned(), gauge));
    }
    Limits {
        five_hours: gauge(&windows["five_hour"]),
        week: gauge(&windows["seven_day"]),
        others,
        heavy: heavy(&reply["behaviors"]["week"]),
        at,
    }
}

/// The `rate_limit_info` of a turn. It knows only the two windows of the plan, as fractions and seconds.
pub(crate) fn from_event(info: &Value, at: Timestamp) -> Limits {
    let gauge = |percent: &Value, resets: &Value| {
        percent
            .as_f64()
            .map(|p| Gauge { percent: (p * 100.0) as f32, resets_at: resets.as_i64().map(Timestamp::from_secs) })
    };
    let window = |name: &str| {
        let window = &info["unifiedWindows"][name];
        gauge(&window["utilization"], &window["resetsAt"])
            .or_else(|| gauge(&info["utilization"], &info["resetsAt"]).filter(|_| info["rateLimitType"] == name))
    };
    Limits { five_hours: window("five_hour"), week: window("seven_day"), at, ..Limits::default() }
}

fn gauge(window: &Value) -> Option<Gauge> {
    let percent = window["utilization_precise"].as_f64().or_else(|| window["utilization"].as_f64())?;
    let resets_at = window["resets_at"].as_str().and_then(|text| text.parse::<jiff::Timestamp>().ok());
    Some(Gauge { percent: percent as f32, resets_at: resets_at.map(|t| Timestamp(t.as_millisecond())) })
}

fn heavy(week: &Value) -> Vec<Share> {
    let mut shares: Vec<Share> = Vec::new();
    for advice in week["recommendations"].as_array().into_iter().flatten() {
        let (Some(key), Some(percent)) = (advice["key"].as_str(), advice["pct"].as_f64()) else { continue };
        let text = [advice["title"].as_str(), advice["detail"].as_str()];
        shares.push(Share {
            label: label(key, percent, week),
            percent: percent as f32,
            advice: text.into_iter().flatten().collect::<Vec<_>>().join(", "),
        });
    }
    for habit in week["behaviors"].as_array().into_iter().flatten() {
        if let (Some(key), Some(percent)) = (habit["key"].as_str(), habit["pct"].as_f64())
            && shares.iter().all(|s| s.label != key)
        {
            shares.push(Share { label: key.to_owned(), percent: percent as f32, advice: String::new() });
        }
    }
    shares.sort_by(|a, b| b.percent.total_cmp(&a.percent));
    shares
}

/// Claude Code gives the kind of a named source in the key and its name only in a sentence. The lists have both.
fn label(key: &str, percent: f64, week: &Value) -> String {
    let Some((_, list)) = NAMED.iter().find(|(kind, _)| *kind == key) else { return key.to_owned() };
    let names = week[*list].as_array().into_iter().flatten();
    let name = names.filter(|n| n["pct"].as_f64() == Some(percent)).find_map(|n| n["name"].as_str());
    name.map_or_else(|| key.to_owned(), |name| format!("{key}: {name}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_usage_gives_the_windows_the_models_and_the_habits() {
        let reply = json!({
            "rate_limits": {
                "five_hour": {"utilization": 20, "utilization_precise": 20.4, "resets_at": "2026-12-17T18:20:00+00:00"},
                "seven_day": {"utilization": 6, "resets_at": null},
                "seven_day_opus": {"utilization": 40, "resets_at": null},
                "seven_day_sonnet": null,
                "model_scoped": [{"display_name": "Fable", "utilization": 3, "resets_at": null}],
                "extra_usage": {"is_enabled": true, "utilization": 12.5},
            },
            "behaviors": {"week": {
                "recommendations": [
                    {"key": "agent", "pct": 30, "title": "Check the model"},
                    {"key": "long_context", "pct": 82, "title": "Start fresh", "detail": "run /clear"},
                ],
                "behaviors": [{"key": "long_context", "pct": 82}, {"key": "cron", "pct": 62}],
                "agents": [{"name": "Plan", "pct": 2}, {"name": "Explore", "pct": 30}],
            }},
        });
        let limits = from_usage(&reply, Timestamp(7));
        assert_eq!(limits.at, Timestamp(7));
        let five = limits.five_hours.unwrap();
        assert_eq!((five.percent, five.resets_at), (20.4, Some(Timestamp(1_797_531_600_000))));
        assert_eq!(limits.week.unwrap(), Gauge { percent: 6.0, resets_at: None });
        let others: Vec<_> = limits.others.iter().map(|(n, g)| (n.as_str(), g.percent)).collect();
        assert_eq!(others, [("Fable", 3.0), ("Opus", 40.0), (EXTRA_USAGE, 12.5)]);
        let heavy: Vec<_> = limits.heavy.iter().map(|s| (s.label.as_str(), s.percent, s.advice.as_str())).collect();
        assert_eq!(
            heavy,
            [
                ("long_context", 82.0, "Start fresh, run /clear"),
                ("cron", 62.0, ""),
                ("agent: Explore", 30.0, "Check the model")
            ]
        );
    }

    #[test]
    fn an_account_without_a_plan_has_no_limit() {
        let reply = json!({"rate_limits": null, "rate_limits_available": false, "behaviors": null});
        assert_eq!(from_usage(&reply, Timestamp(1)), Limits { at: Timestamp(1), ..Limits::default() });
    }

    #[test]
    fn the_event_of_a_turn_gives_both_windows_or_the_one_it_names() {
        let both = json!({"rateLimitType": "five_hour", "unifiedWindows": {
            "five_hour": {"utilization": 0.14, "resetsAt": 10}, "seven_day": {"utilization": 0.07, "resetsAt": 20}}});
        let limits = from_event(&both, Timestamp(1));
        assert_eq!(limits.five_hours, Some(Gauge { percent: 14.0, resets_at: Some(Timestamp(10_000)) }));
        assert_eq!(limits.week.unwrap().percent.round(), 7.0);
        let one = json!({"rateLimitType": "seven_day", "utilization": 0.5, "resetsAt": 20});
        let limits = from_event(&one, Timestamp(1));
        assert_eq!(limits.five_hours, None);
        assert_eq!(limits.week, Some(Gauge { percent: 50.0, resets_at: Some(Timestamp(20_000)) }));
        assert_eq!(from_event(&json!({"status": "allowed"}), Timestamp(1)).week, None);
    }
}
