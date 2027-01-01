use protocol::{Credits, Gauge, Limits, PlanLimit, Reached, Share, Timestamp};
use serde_json::Value;

/// The label of the extra credits in `Limits::others`. The other labels are names of models.
pub const EXTRA_USAGE: &str = "extra_usage";

/// The status of a limit with nothing left.
const REFUSED: &str = "rejected";
/// The decimals of an amount without its number of decimals.
const CENTS: u8 = 2;
const MOST_DECIMALS: u64 = 6;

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
    let limits = Limits {
        five_hours: gauge(&windows["five_hour"]),
        week: gauge(&windows["seven_day"]),
        others,
        heavy: heavy(&reply["behaviors"]["week"]),
        reached: None,
        credits: credits(extra),
        at,
    };
    Limits { reached: limits.full(), ..limits }
}

/// The credits of the account. The amounts can be absent, and an account without credits has none of it.
fn credits(extra: &Value) -> Option<Credits> {
    let is_on = extra["is_enabled"].as_bool()?;
    let amount = |key: &str| Some(extra.get(key)?.as_f64()?.max(0.).round() as u64);
    Some(Credits {
        on: is_on && extra["disabled_reason"].is_null(),
        used: amount("used_credits"),
        max: amount("monthly_limit"),
        currency: extra["currency"].as_str().unwrap_or_default().to_owned(),
        decimals: extra["decimal_places"].as_u64().map_or(CENTS, |places| places.min(MOST_DECIMALS) as u8),
    })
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
    let limits = Limits { five_hours: window("five_hour"), week: window("seven_day"), at, ..Limits::default() };
    Limits { reached: reached(info, &limits), ..limits }
}

/// The limit that refuses the plan. The credits can still pay for the work.
fn reached(info: &Value, limits: &Limits) -> Option<Reached> {
    let is_paid = info["isUsingOverage"].as_bool();
    if info["status"] != REFUSED && is_paid != Some(true) {
        return None;
    }
    let paid = is_paid.unwrap_or_else(|| matches!(info["overageStatus"].as_str(), Some("allowed" | "allowed_warning")));
    let both = [("five_hour", PlanLimit::FiveHours, limits.five_hours), ("seven_day", PlanLimit::Week, limits.week)];
    let stops = both.into_iter().filter_map(|(name, limit, gauge)| {
        let window = &info["unifiedWindows"][name];
        let is_named = info["rateLimitType"] == name;
        let ends = [&window["resetsAt"], if is_named { &info["resetsAt"] } else { &Value::Null }];
        let ends_at = ends.into_iter().find_map(Value::as_i64).map(Timestamp::from_secs);
        let is_full = gauge.is_some_and(|gauge| gauge.percent >= 100.);
        let stops = is_named || window["status"] == REFUSED || is_full;
        stops.then_some(Reached { limit, since: limits.at, ends_at, paid })
    });
    stops.max_by_key(|reached| reached.ends_at)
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
    fn the_usage_gives_the_credits_and_whether_they_pay() {
        let end = "2026-12-17T18:20:00+00:00";
        let read = |percent: f64, extra: Value| {
            let windows = json!({"five_hour": {"utilization": percent, "resets_at": end}, "extra_usage": extra});
            from_usage(&json!({"rate_limits": windows}), Timestamp(7))
        };
        let extra = json!({"is_enabled": true, "used_credits": 1240.0, "monthly_limit": 10_000, "currency": "EUR",
                           "decimal_places": 2, "disabled_reason": null, "utilization": 12.4});
        let known = Credits { on: true, used: Some(1240), max: Some(10_000), currency: "EUR".into(), decimals: 2 };
        assert_eq!(read(40., extra.clone()).credits.as_ref(), Some(&known));
        assert_eq!(read(40., extra.clone()).reached, None);
        let paid = read(100., extra).reached.unwrap();
        assert_eq!((paid.limit, paid.paid, paid.since), (PlanLimit::FiveHours, true, Timestamp(7)));
        assert_eq!(paid.ends_at, Some(Timestamp(1_797_531_600_000)));

        let bare = read(100., json!({"is_enabled": true}));
        let none = Credits { on: true, used: None, max: None, currency: String::new(), decimals: 2 };
        assert_eq!((bare.credits, bare.reached.unwrap().paid), (Some(none), true));
        for off in [json!({"is_enabled": false}), json!({"is_enabled": true, "disabled_reason": "out_of_credits"})] {
            let limits = read(100., off);
            assert_eq!((limits.credits.unwrap().on, limits.reached.unwrap().paid), (false, false));
        }
        assert_eq!(read(100., Value::Null).credits, None);
    }

    #[test]
    fn the_event_of_a_refusal_names_the_limit_its_end_and_who_pays() {
        let event = |status: &str, more: Value| {
            let mut info = json!({"status": status, "rateLimitType": "five_hour", "resetsAt": 30, "utilization": 1.0});
            info.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            from_event(&info, Timestamp(1)).reached.map(|reached| (reached.limit, reached.ends_at, reached.paid))
        };
        let end = |secs: i64| Some(Timestamp::from_secs(secs));
        assert_eq!(event("allowed", json!({"isUsingOverage": false, "overageStatus": "allowed"})), None);
        assert_eq!(event("allowed_warning", json!({})), None);
        let five = PlanLimit::FiveHours;
        assert_eq!(event("rejected", json!({})), Some((five, end(30), false)));
        assert_eq!(event("rejected", json!({"overageStatus": "rejected"})), Some((five, end(30), false)));
        assert_eq!(event("rejected", json!({"overageStatus": "allowed"})), Some((five, end(30), true)));
        assert_eq!(event("rejected", json!({"isUsingOverage": true})), Some((five, end(30), true)));
        assert_eq!(event("allowed", json!({"isUsingOverage": true})), Some((five, end(30), true)));
        let week = json!({"unifiedWindows": {"five_hour": {"utilization": 1.0, "resetsAt": 30, "status": "rejected"},
                                             "seven_day": {"utilization": 1.0, "resetsAt": 90, "status": "rejected"}}});
        assert_eq!(event("rejected", week), Some((PlanLimit::Week, end(90), false)));
        assert_eq!(event("rejected", json!({"rateLimitType": "seven_day_opus"})), None, "one model is not the plan");
        assert_eq!(event("rejected", json!({"resetsAt": null})), Some((five, None, false)));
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
