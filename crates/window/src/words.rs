//! The sentences that more than one screen uses: times, sizes, counts and the names of the states.

use jiff::{ZonedDateTime, tz::TimeZone};
use protocol::{replica::Replica, *};
use std::{path::Path, time::Duration};

/// The name of a thread in the lists and the title bar. A thread that continues another one starts with a mark that
/// stays when a list cuts the end of a long title.
pub fn thread_title(thread: &Thread) -> String {
    match thread.branched_from {
        Some(_) => format!("Follow-up: {}", thread.title),
        None => thread.title.clone(),
    }
}

pub fn count(number: usize, one: &str) -> String {
    format!("{} {}", thousands(number as u64), plural(number, one))
}

/// What a decision asks, in one line.
pub fn question_of(decision: &Decision) -> String {
    match &decision.kind {
        DecisionKind::Question { text, .. } => first_line(text),
        DecisionKind::Permission { target, tool, .. } => {
            let what = if target.is_empty() { tool } else { target };
            format!("Allow “{}”?", first_line(what))
        }
        DecisionKind::Rule(rule) => format!("Keep a new rule for {}?", rule.folder),
        DecisionKind::Stale(line) => format!("Correct {}, line {}?", line.path, line.line),
        DecisionKind::Conflict { path, .. } => format!("Which version of {}?", file_name(path)),
        DecisionKind::MessagesReady { count: ready, .. } => ready_messages(*ready),
        DecisionKind::Withdraw { title, .. } => format!("Remove “{title}”?"),
        DecisionKind::Rewrite { title, .. } => format!("Replace your text of “{title}”?"),
        DecisionKind::PullArrived { .. } => "A new PR to review".into(),
        DecisionKind::FaultStudied { .. } => "An app error to read".into(),
    }
}

/// What a review that ended left to read. Claude can find nothing.
pub fn ready_messages(ready: u32) -> String {
    if ready == 0 { "The review is done".into() } else { format!("{} to review", count(ready as usize, "message")) }
}

/// The first line of a text that is not empty.
pub fn first_line(text: &str) -> String {
    text.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or_default().to_string()
}

/// The regular English plural of `one`, for any number but 1.
fn plural(number: usize, one: &str) -> String {
    if number == 1 {
        return one.into();
    }
    if one.ends_with(['s', 'x', 'z']) || one.ends_with("ch") || one.ends_with("sh") {
        return format!("{one}es");
    }
    match one.strip_suffix('y') {
        Some(stem) if !stem.ends_with(['a', 'e', 'i', 'o', 'u']) => format!("{stem}ies"),
        _ => format!("{one}s"),
    }
}

pub use ui::thousands;

/// The kind of an image, its size in pixels and its weight. `None` if the engine cannot read it.
pub fn image(info: &ImageInfo) -> Option<[String; 3]> {
    let (width, height) = info.size?;
    Some([info.kind.name().into(), format!("{width} × {height}"), bytes(info.bytes)])
}

/// A size in units of 1 024, like the settings and the system.
pub fn bytes(bytes: u64) -> String {
    const KILO: u64 = 1 << 10;
    const MEGA: u64 = 1 << 20;
    const GIGA: u64 = 1 << 30;
    let (value, unit) = match bytes {
        0..KILO => return format!("{bytes} B"),
        KILO..MEGA => (bytes as f64 / KILO as f64, "KB"),
        MEGA..GIGA => (bytes as f64 / MEGA as f64, "MB"),
        _ => (bytes as f64 / GIGA as f64, "GB"),
    };
    let text = if value < 10. { format!("{value:.1}") } else { format!("{value:.0}") };
    format!("{} {unit}", text.trim_end_matches(".0"))
}

pub fn duration(time: Duration) -> String {
    match time.as_secs() {
        0..=1 => "1 second".into(),
        secs @ 2..=59 => format!("{secs} seconds"),
        secs @ 60..=3599 => count((secs / 60) as usize, "minute"),
        secs => match (secs / 3600, secs % 3600 / 60) {
            (hours, 0) => format!("{hours}h"),
            (hours, minutes) => format!("{hours}h {minutes:02}m"),
        },
    }
}

/// A short time that runs: `41s`, `2m 14s`, `1h 03m`.
pub fn elapsed(time: Duration) -> String {
    match time.as_secs() {
        secs @ 0..=59 => format!("{secs}s"),
        secs @ 60..=3599 if secs % 60 == 0 => format!("{}m", secs / 60),
        secs @ 60..=3599 => format!("{}m {}s", secs / 60, secs % 60),
        secs => format!("{}h {:02}m", secs / 3600, secs % 3600 / 60),
    }
}

/// How long something took, in a narrow place: `40 s`, `7 min`, `1h 05m`.
pub fn brief(time: Duration) -> String {
    match time.as_secs() {
        secs @ 0..=59 => format!("{} s", secs.max(1)),
        secs @ 60..=3599 => format!("{} min", secs / 60),
        _ => elapsed(time),
    }
}

/// The time from `at` to `now`, never below zero.
pub fn between(at: Timestamp, now: Timestamp) -> Duration {
    Duration::from_millis(u64::try_from(now.0 - at.0).unwrap_or(0))
}

pub fn ago(now: Timestamp, at: Timestamp, zone: &TimeZone) -> String {
    let minutes = now.since(at).as_secs() / 60;
    match minutes {
        0 => "just now".into(),
        1..=59 => format!("{minutes}m ago"),
        60..=1439 if same_day(now, at, zone) => format!("{}h ago", minutes / 60),
        _ => match days(now, at, zone) {
            0 | 1 => "yesterday".into(),
            days @ 2..=13 => format!("{days}d ago"),
            _ => date(at, zone),
        },
    }
}

/// The age of a thing in a list where each one has the same short form: `now`, `5m`, `3h`, `2d`, `5w`, `4mo`.
pub fn age(now: Timestamp, at: Timestamp) -> String {
    let minutes = now.since(at).as_secs() / 60;
    let (hours, days) = (minutes / 60, minutes / 1440);
    match (minutes, hours, days) {
        (0, ..) => "now".into(),
        (_, 0, _) => format!("{minutes}m"),
        (.., 0) => format!("{hours}h"),
        (.., 1..=13) => format!("{days}d"),
        (.., 14..=59) => format!("{}w", days / 7),
        _ => format!("{}mo", days / 30),
    }
}

/// The age of a thing in a list that has room for it: `now`, `18 min`, `9 h`, `26 days`, `5 weeks`, `3 months`.
pub fn long_age(now: Timestamp, at: Timestamp) -> String {
    let minutes = now.since(at).as_secs() / 60;
    match (minutes, minutes / 60, (minutes / 1440) as usize) {
        (0, ..) => "now".into(),
        (_, 0, _) => format!("{minutes} min"),
        (_, hours, 0) => format!("{hours} h"),
        (.., days @ 1..=29) => count(days, "day"),
        (.., days @ 30..=59) => count(days / 7, "week"),
        (.., days) => count(days / 30, "month"),
    }
}

/// The same text with a capital letter first.
pub fn sentence(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

/// How long a piece of work lasts until `now`, in a few letters.
pub fn lasted(since: Timestamp, now: Timestamp) -> String {
    match now.since(since).as_secs() / 60 {
        0 => "now".into(),
        minutes @ 1..=59 => format!("{minutes}m"),
        minutes => format!("{}h {:02}m", minutes / 60, minutes % 60),
    }
}

fn zoned(at: Timestamp, zone: &TimeZone) -> ZonedDateTime {
    jiff::Timestamp::from_millisecond(at.0).unwrap_or_default().to_zoned_datetime(zone.clone())
}

/// The day of a moment where the user is.
pub fn local_day(at: Timestamp, zone: &TimeZone) -> Day {
    Day::at(at, zoned(at, zone).offset().seconds())
}

pub fn same_day(a: Timestamp, b: Timestamp, zone: &TimeZone) -> bool {
    zoned(a, zone).date() == zoned(b, zone).date()
}

/// The days of the calendar from `at` to `now`. It is below zero for a time that comes.
pub fn days(now: Timestamp, at: Timestamp, zone: &TimeZone) -> i32 {
    (zoned(now, zone).date() - zoned(at, zone).date()).get_days()
}

pub const WEEK: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// The name of a month from 1 to 12.
pub fn month(month: u32) -> &'static str {
    MONTHS.get(month as usize - 1).copied().unwrap_or_default()
}

/// 08:50
pub fn time(at: Timestamp, zone: &TimeZone) -> String {
    let at = zoned(at, zone);
    format!("{:02}:{:02}", at.hour(), at.minute())
}

/// 12 December
pub fn date(at: Timestamp, zone: &TimeZone) -> String {
    let at = zoned(at, zone);
    format!("{} {}", at.day(), month(at.month().unsigned_abs().into()))
}

/// Two dates of a period: `8 to 24 December`, `21 December to 8 January`.
pub fn span(from: Timestamp, to: Timestamp, zone: &TimeZone) -> String {
    let (start, end) = (zoned(from, zone), zoned(to, zone));
    let is_one_month = (start.year(), start.month()) == (end.year(), end.month());
    let first = if is_one_month { start.day().to_string() } else { date(from, zone) };
    format!("{first} to {}", date(to, zone))
}

/// When a thing of a list came last: `16:12`, `yesterday`, `Sunday`, then the date.
pub fn day(now: Timestamp, at: Timestamp, zone: &TimeZone) -> String {
    match days(now, at, zone) {
        0 => time(at, zone),
        1 => "yesterday".into(),
        2..=6 => {
            let place = zoned(at, zone).weekday().to_monday_zero_offset() as usize;
            WEEK.get(place).copied().unwrap_or_default().into()
        }
        _ => date(at, zone),
    }
}

/// When a thing comes, in a sentence: `at 20:00`, `on Thursday at 08:00`.
pub fn comes(now: Timestamp, at: Timestamp, zone: &TimeZone) -> String {
    match comes_on(now, at, zone) {
        Some(day) => format!("{day} at {}", time(at, zone)),
        None => format!("at {}", time(at, zone)),
    }
}

/// The same in a narrow place: `at 20:00`, `on Thursday`.
pub fn comes_short(now: Timestamp, at: Timestamp, zone: &TimeZone) -> String {
    comes_on(now, at, zone).unwrap_or_else(|| comes(now, at, zone))
}

/// The day of a thing that comes. An hour of the next 24 hours needs none.
fn comes_on(now: Timestamp, at: Timestamp, zone: &TimeZone) -> Option<String> {
    let days = at.since(now).as_secs() / (24 * 3600);
    let place = |at| zoned(at, zone).weekday().to_monday_zero_offset() as usize;
    match days {
        0 => None,
        1..=6 if place(at) != place(now) => Some(format!("on {}", WEEK.get(place(at)).copied().unwrap_or_default())),
        _ => Some(format!("on {}", date(at, zone))),
    }
}

/// An amount of the account: `€12.40`. A currency without a known sign shows its code.
pub fn money(amount: u64, credits: &Credits) -> String {
    let unit = 10_u64.pow(credits.decimals.into());
    let decimals = usize::from(credits.decimals);
    let number = match decimals {
        0 => thousands(amount),
        _ => format!("{}.{:0decimals$}", thousands(amount / unit), amount % unit),
    };
    match credits.currency.to_uppercase().as_str() {
        "" => number,
        "EUR" => format!("€{number}"),
        "USD" => format!("${number}"),
        "GBP" => format!("£{number}"),
        "JPY" => format!("¥{number}"),
        code => format!("{number} {code}"),
    }
}

/// When a limit starts again from zero.
pub fn reset(now: Timestamp, at: Timestamp, zone: &TimeZone) -> String {
    let left = at.since(now);
    if same_day(now, at, zone) {
        format!("Resets at {}, in {}", time(at, zone), duration(left))
    } else {
        format!("Resets {}", comes(now, at, zone))
    }
}

pub fn activity(thread: &Thread) -> String {
    match (&thread.status, &thread.activity) {
        (ThreadStatus::Idle, _) if thread.launched > 0 => working(thread),
        (ThreadStatus::Waiting, Activity::ReadyToShip { .. }) | (ThreadStatus::Idle, Activity::ReadyToShip { .. }) => {
            "ready to ship".into()
        }
        (ThreadStatus::Waiting, _) => "needs your answer".into(),
        (ThreadStatus::Interrupted { .. }, _) => "interrupted".into(),
        (status, _) if status.is_signed_out() => "signed out".into(),
        (status, _) if status.is_limited() => "stopped by the limit".into(),
        (ThreadStatus::Failed { .. }, _) => "failed".into(),
        (ThreadStatus::Idle, Activity::Shipped) => "shipped".into(),
        (ThreadStatus::Idle, _) => "waiting for you".into(),
        (ThreadStatus::Working, activity) => doing(activity),
    }
}

/// What a thread at work does: Claude itself, or what it launched and goes on after its turn.
pub fn working(thread: &Thread) -> String {
    if thread.status == ThreadStatus::Working {
        return doing(&thread.activity);
    }
    let agents = thread.agents.len();
    match (agents, (thread.launched as usize).saturating_sub(agents)) {
        (0, commands) => count(commands, "background command"),
        (agents, 0) => count(agents, "agent"),
        (agents, commands) => format!("{}, {}", count(agents, "agent"), count(commands, "command")),
    }
}

/// What a thread waits for after its turn: "a command", "2 agents and a command".
pub fn launched(agents: usize, commands: usize) -> String {
    let some = |number: usize, one: &str, article: &str| match number {
        1 => format!("{article} {one}"),
        _ => count(number, one),
    };
    match (agents, commands) {
        (0, _) => some(commands, "command", "a"),
        (_, 0) => some(agents, "agent", "an"),
        _ => format!("{} and {}", some(agents, "agent", "an"), some(commands, "command", "a")),
    }
}

/// What Claude does at this moment.
pub fn doing(activity: &Activity) -> String {
    match activity {
        Activity::Quiet | Activity::Thinking | Activity::ReadyToShip { .. } | Activity::Shipped => "thinking".into(),
        Activity::Reading { files } => format!("reading {}", count(*files as usize, "file")),
        Activity::Editing { files: 0 } => "writing a file".into(),
        Activity::Editing { files } => format!("editing {}", count(*files as usize, "file")),
        Activity::Running { command } => format!("running {command}"),
        Activity::Searching => "searching".into(),
        Activity::Using { tool } => format!("using {tool}"),
        Activity::Asking => "asking a question".into(),
        Activity::Hook { event } => format!("running the {event} hook"),
    }
}

pub fn mode(mode: Mode) -> &'static str {
    match mode {
        Mode::Auto => "Auto",
        Mode::Plan => "Plan",
    }
}

pub fn mode_detail(mode: Mode) -> &'static str {
    match mode {
        Mode::Auto => "Edits files. Asks before risky commands.",
        Mode::Plan => "Proposes a plan. Edits nothing until you approve.",
    }
}

pub fn effort(effort: Option<Effort>) -> &'static str {
    match effort {
        None => "Default effort",
        Some(Effort::Low) => "Low effort",
        Some(Effort::Medium) => "Medium effort",
        Some(Effort::High) => "High effort",
        Some(Effort::Xhigh) => "Extra high effort",
        Some(Effort::Max) => "Max effort",
    }
}

pub fn effort_detail(effort: Option<Effort>) -> &'static str {
    match effort {
        None => "From Claude Code settings",
        Some(Effort::Low) => "Fast, little thinking",
        Some(Effort::Medium) => "Everyday work",
        Some(Effort::High) => "Thinks longer",
        Some(Effort::Xhigh) => "Hard problems",
        Some(Effort::Max) => "Slowest, most costly",
    }
}

/// The model and its effort on one button: “Opus 5.5 · high”.
pub fn model_and_effort(model: String, effort: Option<Effort>) -> String {
    match effort {
        None => model,
        Some(effort) => {
            let level = self::effort(Some(effort)).trim_end_matches(" effort").to_lowercase();
            format!("{model} · {level}")
        }
    }
}

/// `claude-opus-5-5` gives “Opus 5.5”.
pub fn model(id: Option<&str>) -> String {
    let Some(id) = id else { return "Default model".into() };
    let mut parts = id.trim_start_matches("claude-").split('-');
    let name = parts.next().unwrap_or(id);
    let version: Vec<_> = parts.take_while(|part| part.len() < 4 && part.parse::<u8>().is_ok()).collect();
    let name = sentence(name);
    if version.is_empty() { name } else { format!("{name} {}", version.join(".")) }
}

/// What a refusal of the engine means for the user, then what to do.
pub fn refusal(refusal: &Refusal) -> (&'static str, String) {
    let advice = match refusal.code {
        RefusalCode::NotFound => "No longer exists",
        RefusalCode::WrongState => "Not possible in this state",
        RefusalCode::Expired => "Question expired",
        RefusalCode::Changed => "File changed on disk",
        RefusalCode::NotConfigured => "A setting is missing",
        RefusalCode::Offline => "Engine not responding",
        RefusalCode::ClaudeMissing => "Claude Code not found",
        RefusalCode::Invalid => "Invalid request",
        RefusalCode::TooLarge => "File too large",
        RefusalCode::NoClone => "PR code not on this computer. Clone the repo into a folder the app scans",
        RefusalCode::Failed => "Action failed",
    };
    (advice, refusal.detail.clone())
}

/// A refusal in one line. A code that says all gives its own words. The others keep the words of the engine.
pub fn refusal_line(refused: &Refusal) -> String {
    match refused.code {
        RefusalCode::NoClone | RefusalCode::ClaudeMissing => refusal(refused).0.to_string(),
        _ => refused.detail.clone(),
    }
}

/// One step of a delivery, then its result or the reason of its failure.
pub fn step(step: &DeliveryStep, replica: &Replica) -> (String, String) {
    let known = replica.repos.get(&step.repo);
    let repo = known.map(|repo| repo.name.as_str()).unwrap_or_default();
    let done = step.state == DeliveryState::Done;
    let failed = matches!(step.state, DeliveryState::Failed { .. });
    let title = match step.kind {
        DeliveryKind::Commit if done => format!("Committed in {repo}"),
        DeliveryKind::Commit => format!("Commit in {repo}"),
        DeliveryKind::Push if done => format!("Pushed {repo}"),
        DeliveryKind::Push => format!("Push {repo}"),
        DeliveryKind::Pull if done => format!("PR {} opened", pull_name(&step.detail)),
        DeliveryKind::Pull => "Open PR".into(),
        DeliveryKind::Parent => {
            let parent = known.and_then(|repo| replica.repos.get(repo.parent.as_ref()?));
            let parent = parent.map(|repo| repo.name.as_str()).unwrap_or_default();
            if done { format!("Updated {parent}") } else { format!("Update {parent}") }
        }
        DeliveryKind::Follow if step.detail == NO_CHECK => "No CI for this commit".into(),
        DeliveryKind::Follow if failed => "CI failing".into(),
        DeliveryKind::Follow if done => match step.detail.parse() {
            Ok(number) => format!("{} passed", count(number, "check")),
            Err(_) => "Checks passed".into(),
        },
        DeliveryKind::Follow => "CI checks".into(),
    };
    let detail = match &step.state {
        DeliveryState::Failed { reason } => reason.clone(),
        DeliveryState::Running if step.kind == DeliveryKind::Follow => "Checks running…".into(),
        _ if matches!(step.kind, DeliveryKind::Pull | DeliveryKind::Follow) => String::new(),
        _ => step.detail.clone(),
    };
    (title, detail)
}

/// What the engine says if the forge has no check for a commit.
const NO_CHECK: &str = "no_check";

pub fn check_state(state: CheckState) -> &'static str {
    match state {
        CheckState::Failure => "Failed",
        CheckState::Pending => "Running",
        CheckState::Warning => "Warning",
        CheckState::Success => "Passed",
        CheckState::Skipped => "Skipped",
    }
}

/// Where a pull request is in its life, under its checks.
pub fn pull_life(pull: &Pull) -> String {
    match (pull.state, &pull.merged_by) {
        (PullState::Open, _) => "Tracked until merge".into(),
        (PullState::Merged, Some(by)) => format!("Merged by {by}"),
        (PullState::Merged, None) => "Merged".into(),
        (PullState::Closed, _) => "Closed unmerged".into(),
    }
}

/// `#4` from the address of a pull request.
fn pull_name(url: &str) -> String {
    let number = url.trim_end_matches('/').rsplit('/').next().filter(|part| part.parse::<u32>().is_ok());
    number.map(|number| format!("#{number}")).unwrap_or_default()
}

/// A path on the computer, with `~` for the home folder.
pub fn path(path: &Path) -> String {
    let short = std::env::home_dir().and_then(|home| Some(Path::new("~").join(path.strip_prefix(home).ok()?)));
    short.as_deref().unwrap_or(path).display().to_string()
}

/// The last part of a path.
pub fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// What goes with a message, such as `main.rs, lines 4–9`.
pub fn attached(attachment: &Attachment) -> String {
    match attachment {
        Attachment::File { path, .. } => file_name(path).to_string(),
        Attachment::Lines { path, from, to, comment, .. } => {
            let lines = if from == to { format!("line {from}") } else { format!("lines {from}–{to}") };
            let what = if comment.is_some() { "Comment on " } else { "" };
            format!("{what}{}, {lines}", file_name(path))
        }
        Attachment::Skill { name } => name.clone(),
        Attachment::Image { path } | Attachment::Path { path } => {
            path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
        }
    }
}

pub fn size_of(files: usize, added: u32, removed: u32) -> String {
    format!("{}, +{added} −{removed}", count(files, "file"))
}

pub fn join(items: impl IntoIterator<Item = String>) -> String {
    items.into_iter().filter(|item| !item.is_empty()).collect::<Vec<_>>().join(", ")
}

/// `the forge, Git and Claude Code`
pub fn and(items: impl IntoIterator<Item = String>) -> String {
    let mut items: Vec<String> = items.into_iter().filter(|item| !item.is_empty()).collect();
    match items.pop() {
        Some(last) if !items.is_empty() => format!("{} and {last}", items.join(", ")),
        last => last.unwrap_or_default(),
    }
}

/// Markdown that shows a text as the user typed it. No sign takes a meaning, each line stays a line, and the spaces at
/// the start of a line stay, because four of them would make a block of code.
pub fn literal(text: &str) -> String {
    let lines: Vec<String> = text.lines().map(literal_line).collect();
    let mut markdown = String::with_capacity(text.len() * 5 / 4);
    for (index, line) in lines.iter().enumerate() {
        if index > 0 {
            let both = !line.is_empty() && !lines[index - 1].is_empty();
            markdown.push_str(if both { "\\\n" } else { "\n" });
        }
        markdown.push_str(line);
    }
    markdown
}

fn literal_line(line: &str) -> String {
    let line = line.trim_end();
    let body = line.trim_start_matches([' ', '\t']);
    let indent = line[..line.len() - body.len()].chars().map(|sign| if sign == '\t' { 4 } else { 1 }).sum();
    let mut out = "\u{a0}".repeat(indent);
    for sign in body.chars() {
        if sign.is_ascii_punctuation() {
            out.push('\\');
        }
        out.push(sign);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINUTE: i64 = 60_000;

    #[test]
    fn counts_and_sizes() {
        assert_eq!(count(1, "file"), "1 file");
        assert_eq!(count(0, "file"), "0 files");
        assert_eq!(count(12_000, "token"), "12,000 tokens");
        assert_eq!([count(2, "branch"), count(3, "study"), count(2, "day")], ["2 branches", "3 studies", "2 days"]);
        assert_eq!(bytes(1_900), "1.9 KB");
        assert_eq!(bytes(20_400), "20 KB");
        assert_eq!(bytes(1_536 << 20), "1.5 GB");
        assert_eq!(bytes(1 << 30), "1 GB", "a round size has no decimal");
        assert_eq!(bytes(512 << 20), "512 MB", "the same unit as the settings");
        assert_eq!(duration(Duration::from_secs(48)), "48 seconds");
        assert_eq!(duration(Duration::from_secs(60 * 130)), "2h 10m");
        assert_eq!(elapsed(Duration::from_secs(134)), "2m 14s");
        assert_eq!(elapsed(Duration::from_secs(180)), "3m");
    }

    #[test]
    fn a_day_of_this_week_has_its_name() {
        let now = Timestamp(1_798_534_800_000);
        let day = |minutes: i64| day(now, Timestamp(now.0 - minutes * MINUTE), &TimeZone::UTC);
        assert_eq!([day(30), day(1440), day(2 * 1440), day(9 * 1440)], ["08:30", "yesterday", "Sunday", "20 December"]);
    }

    #[test]
    fn what_comes_has_its_day_only_when_it_is_far() {
        // A Tuesday at 09:00.
        let now = Timestamp(1_798_534_800_000);
        let after = |hours: i64| Timestamp(now.0 + hours * 60 * MINUTE);
        let both = |at| [comes(now, at, &TimeZone::UTC), comes_short(now, at, &TimeZone::UTC)];
        assert_eq!(both(after(3)), ["at 12:00", "at 12:00"]);
        assert_eq!(both(after(23)), ["at 08:00", "at 08:00"], "one hour of the next day is clear alone");
        assert_eq!(both(after(47)), ["on Thursday at 08:00", "on Thursday"]);
        assert_eq!(both(after(6 * 24 + 20))[1], "on 5 January", "the same day of the next week needs its date");
    }

    #[test]
    fn an_amount_has_the_sign_and_the_decimals_of_its_currency() {
        let of = |currency: &str, decimals| Credits { currency: currency.into(), decimals, ..Credits::default() };
        assert_eq!(money(1_240, &of("EUR", 2)), "€12.40");
        assert_eq!(money(123_456_705, &of("usd", 2)), "$1,234,567.05");
        assert_eq!(money(900, &of("JPY", 0)), "¥900");
        assert_eq!(money(5, &of("CHF", 2)), "0.05 CHF");
        assert_eq!(money(1_000, &of("", 2)), "10.00");
    }

    #[test]
    fn a_list_ends_with_and() {
        let list = |items: &[&str]| and(items.iter().map(|item| item.to_string()));
        assert_eq!(list(&[]), "");
        assert_eq!(list(&["Git"]), "Git");
        assert_eq!(list(&["Git", "", "the forge"]), "Git and the forge");
        assert_eq!(list(&["Git", "the forge", "Go"]), "Git, the forge and Go");
    }

    #[test]
    fn a_time_is_relative_then_a_date() {
        let zone = TimeZone::UTC;
        let now = Timestamp(20_000 * 24 * 60 * MINUTE + 15 * 60 * MINUTE);
        assert_eq!(ago(now, now, &zone), "just now");
        assert_eq!(ago(now, Timestamp(now.0 - 5 * MINUTE), &zone), "5m ago");
        assert_eq!(ago(now, Timestamp(now.0 - 180 * MINUTE), &zone), "3h ago");
        assert_eq!(ago(now, Timestamp(now.0 - 20 * 60 * MINUTE), &zone), "yesterday");
        assert_eq!(ago(now, Timestamp(now.0 - 3 * 24 * 60 * MINUTE), &zone), "3d ago");
        assert_eq!(ago(now, Timestamp(now.0 - 40 * 24 * 60 * MINUTE), &zone), "25 August");
    }

    #[test]
    fn an_age_is_a_number_and_a_letter() {
        let now = Timestamp(20_000 * 24 * 60 * MINUTE);
        let said =
            [0, 5, 180, 26 * 60, 16 * 1440, 100 * 1440].map(|minutes| age(now, Timestamp(now.0 - minutes * MINUTE)));
        assert_eq!(said, ["now", "5m", "3h", "1d", "2w", "3mo"]);
        assert_eq!(sentence("editing 2 files"), "Editing 2 files");
    }

    #[test]
    fn a_long_age_has_its_unit() {
        let now = Timestamp(20_000 * 24 * 60 * MINUTE);
        let said = [0, 18, 9 * 60, 1440, 26 * 1440, 36 * 1440, 100 * 1440]
            .map(|minutes| long_age(now, Timestamp(now.0 - minutes * MINUTE)));
        assert_eq!(said, ["now", "18 min", "9 h", "1 day", "26 days", "5 weeks", "3 months"]);
    }

    #[test]
    fn a_limit_says_when_it_restarts() {
        let zone = TimeZone::UTC;
        let now = Timestamp(20_000 * 24 * 60 * MINUTE + 15 * 60 * MINUTE);
        assert_eq!(reset(now, Timestamp(now.0 + 3 * MINUTE), &zone), "Resets at 15:03, in 3 minutes");
        assert_eq!(reset(now, Timestamp(now.0 + 2 * 24 * 60 * MINUTE), &zone), "Resets on Sunday at 15:00");
    }

    #[test]
    fn a_message_of_the_user_shows_as_typed() {
        assert_eq!(literal("Read __init__.py"), "Read \\_\\_init\\_\\_\\.py");
        assert_eq!(literal("# not a title\n- not a list"), "\\# not a title\\\n\\- not a list");
        assert_eq!(literal("one\n\ntwo"), "one\n\ntwo", "a blank line stays a new paragraph");
        assert_eq!(literal("    code\n\tend"), "\u{a0}\u{a0}\u{a0}\u{a0}code\\\n\u{a0}\u{a0}\u{a0}\u{a0}end");
        assert_eq!(literal("é ✓ 42"), "é ✓ 42");
    }

    #[test]
    fn a_model_has_a_short_name() {
        assert_eq!(model(Some("claude-opus-5-5")), "Opus 5.5");
        assert_eq!(model(Some("claude-fable-5-2-20261101")), "Fable 5.2");
        assert_eq!(model(Some("haiku")), "Haiku");
    }
}
