//! The French sentences that more than one screen uses: times, sizes, counts and the names of the states.

use jiff::{ZonedDateTime, tz::TimeZone};
use protocol::{replica::Replica, *};
use std::{path::Path, time::Duration};

/// The name of a thread in the lists and the title bar. A thread that continues another one starts with a mark that
/// stays when a list cuts the end of a long title.
pub fn thread_title(thread: &Thread) -> String {
    match thread.branched_from {
        Some(_) => format!("Suite : {}", thread.title),
        None => thread.title.clone(),
    }
}

pub fn count(number: usize, one: &str) -> String {
    let plural = number > 1 && !one.ends_with(['s', 'x']);
    format!("{} {one}{}", thousands(number as u64), if plural { "s" } else { "" })
}

/// A narrow space between the thousands: 12 000.
pub fn thousands(number: u64) -> String {
    let digits = number.to_string();
    let mut text = String::with_capacity(digits.len() + 4);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            text.push('\u{202f}');
        }
        text.push(digit);
    }
    text
}

/// A size in units of 1 024, like the settings and the system.
pub fn bytes(bytes: u64) -> String {
    const KILO: u64 = 1 << 10;
    const MEGA: u64 = 1 << 20;
    const GIGA: u64 = 1 << 30;
    let (value, unit) = match bytes {
        0..KILO => return format!("{bytes} octets"),
        KILO..MEGA => (bytes as f64 / KILO as f64, "Ko"),
        MEGA..GIGA => (bytes as f64 / MEGA as f64, "Mo"),
        _ => (bytes as f64 / GIGA as f64, "Go"),
    };
    let text = if value < 10. { format!("{value:.1}") } else { format!("{value:.0}") };
    format!("{} {unit}", text.trim_end_matches(".0").replace('.', ","))
}

pub fn duration(time: Duration) -> String {
    match time.as_secs() {
        0..=1 => "1 seconde".into(),
        secs @ 2..=59 => format!("{secs} secondes"),
        secs @ 60..=3599 => count((secs / 60) as usize, "minute"),
        secs => match (secs / 3600, secs % 3600 / 60) {
            (hours, 0) => format!("{hours} h"),
            (hours, minutes) => format!("{hours} h {minutes:02}"),
        },
    }
}

/// A short time that runs: `41 s`, `2 min 14 s`, `1 h 03`.
pub fn elapsed(time: Duration) -> String {
    match time.as_secs() {
        secs @ 0..=59 => format!("{secs} s"),
        secs @ 60..=3599 => format!("{} min {} s", secs / 60, secs % 60),
        secs => format!("{} h {:02}", secs / 3600, secs % 3600 / 60),
    }
}

/// The time from `at` to `now`, never below zero.
pub fn between(at: Timestamp, now: Timestamp) -> Duration {
    Duration::from_millis(u64::try_from(now.0 - at.0).unwrap_or(0))
}

pub fn ago(now: Timestamp, at: Timestamp, zone: &TimeZone) -> String {
    let minutes = now.since(at).as_secs() / 60;
    match minutes {
        0 => "à l’instant".into(),
        1..=59 => format!("il y a {minutes} min"),
        60..=1439 if same_day(now, at, zone) => format!("il y a {} h", minutes / 60),
        _ => match days(now, at, zone) {
            0 | 1 => "hier".into(),
            days @ 2..=13 => format!("il y a {days} jours"),
            _ => date(at, zone),
        },
    }
}

fn zoned(at: Timestamp, zone: &TimeZone) -> ZonedDateTime {
    jiff::Timestamp::from_millisecond(at.0).unwrap_or_default().to_zoned_datetime(zone.clone())
}

pub fn same_day(a: Timestamp, b: Timestamp, zone: &TimeZone) -> bool {
    zoned(a, zone).date() == zoned(b, zone).date()
}

fn days(now: Timestamp, at: Timestamp, zone: &TimeZone) -> i32 {
    (zoned(now, zone).date() - zoned(at, zone).date()).get_days()
}

const DAYS: [&str; 7] = ["lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche"];
const MONTHS: [&str; 12] = [
    "janvier",
    "février",
    "mars",
    "avril",
    "mai",
    "juin",
    "juillet",
    "août",
    "septembre",
    "octobre",
    "novembre",
    "décembre",
];

/// 08:50
pub fn time(at: Timestamp, zone: &TimeZone) -> String {
    let at = zoned(at, zone);
    format!("{:02}:{:02}", at.hour(), at.minute())
}

/// 12 décembre
pub fn date(at: Timestamp, zone: &TimeZone) -> String {
    let at = zoned(at, zone);
    format!("{} {}", at.day(), MONTHS[(at.month() - 1) as usize])
}

/// When a limit starts again from zero.
pub fn reset(now: Timestamp, at: Timestamp, zone: &TimeZone) -> String {
    let left = at.since(now);
    if same_day(now, at, zone) {
        format!("Remise à zéro à {}, dans {}", time(at, zone), duration(left))
    } else {
        let day = DAYS[zoned(at, zone).weekday().to_monday_zero_offset() as usize];
        format!("Remise à zéro {day} {} à {}", date(at, zone), time(at, zone))
    }
}

pub fn activity(thread: &Thread) -> String {
    match (&thread.status, &thread.activity) {
        (ThreadStatus::Waiting, Activity::ReadyToShip { .. }) | (ThreadStatus::Idle, Activity::ReadyToShip { .. }) => {
            "prêt à livrer".into()
        }
        (ThreadStatus::Waiting, _) => "attend ta réponse".into(),
        (ThreadStatus::Interrupted { .. }, _) => "interrompu".into(),
        (ThreadStatus::Failed { .. }, _) => "arrêté par une erreur".into(),
        (ThreadStatus::Idle, Activity::Shipped) => "livré".into(),
        (ThreadStatus::Idle, _) => "attend ton message".into(),
        (ThreadStatus::Working, activity) => doing(activity),
    }
}

/// What Claude does at this moment.
pub fn doing(activity: &Activity) -> String {
    match activity {
        Activity::Quiet | Activity::Thinking | Activity::ReadyToShip { .. } | Activity::Shipped => "réfléchit".into(),
        Activity::Reading { files } => format!("lit {}", count(*files as usize, "fichier")),
        Activity::Editing { files } => format!("modifie {}", count(*files as usize, "fichier")),
        Activity::Running { command } => format!("lance {command}"),
        Activity::Searching => "cherche".into(),
        Activity::Using { tool } => format!("utilise {tool}"),
        Activity::Asking => "pose une question".into(),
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
        Mode::Auto => "Modifie les fichiers. Demande avant une commande risquée.",
        Mode::Plan => "Propose un plan. Ne modifie rien avant ton accord.",
    }
}

pub fn effort(effort: Option<Effort>) -> &'static str {
    match effort {
        None => "Effort par défaut",
        Some(Effort::Low) => "Effort bas",
        Some(Effort::Medium) => "Effort moyen",
        Some(Effort::High) => "Effort haut",
        Some(Effort::Xhigh) => "Effort très haut",
        Some(Effort::Max) => "Effort max",
    }
}

pub fn effort_detail(effort: Option<Effort>) -> &'static str {
    match effort {
        None => "Celui des réglages de Claude Code",
        Some(Effort::Low) => "Répond vite et réfléchit peu",
        Some(Effort::Medium) => "Pour le travail courant",
        Some(Effort::High) => "Réfléchit plus longtemps",
        Some(Effort::Xhigh) => "Pour un problème difficile",
        Some(Effort::Max) => "Le plus lent et le plus coûteux",
    }
}

/// The model and its effort on one button: « Opus 5.5 · haut ».
pub fn model_and_effort(model: Option<&str>, effort: Option<Effort>) -> String {
    match effort {
        None => self::model(model),
        Some(effort) => {
            let level = self::effort(Some(effort)).trim_start_matches("Effort ");
            format!("{} · {level}", self::model(model))
        }
    }
}

/// `claude-opus-5-5` gives « Opus 5.5 ».
pub fn model(id: Option<&str>) -> String {
    let Some(id) = id else { return "Modèle par défaut".into() };
    let mut parts = id.trim_start_matches("claude-").split('-');
    let name = parts.next().unwrap_or(id);
    let version: Vec<_> = parts.take_while(|part| part.len() < 4 && part.parse::<u8>().is_ok()).collect();
    let mut letters = name.chars();
    let name: String = letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default();
    if version.is_empty() { name } else { format!("{name} {}", version.join(".")) }
}

/// What a refusal of the engine means for the user, then what to do.
pub fn refusal(refusal: &Refusal) -> (&'static str, String) {
    let advice = match refusal.code {
        RefusalCode::NotFound => "Cet élément n’existe plus",
        RefusalCode::WrongState => "L’action n’est pas possible dans cet état",
        RefusalCode::Expired => "La question a expiré",
        RefusalCode::Changed => "Le fichier a changé sur le disque",
        RefusalCode::NotConfigured => "Il manque un réglage",
        RefusalCode::Offline => "Le moteur ne répond pas",
        RefusalCode::ClaudeMissing => "Claude Code est introuvable",
        RefusalCode::Invalid => "La demande est incorrecte",
        RefusalCode::TooLarge => "Ce fichier est trop gros",
        RefusalCode::NoClone => {
            "Le code de cette PR n’est pas sur ce poste. Clone le dépôt dans un dossier que l’app parcourt"
        }
        RefusalCode::Failed => "L’action a échoué",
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
        DeliveryKind::Commit if done => format!("Commit fait dans {repo}"),
        DeliveryKind::Commit => format!("Commit dans {repo}"),
        DeliveryKind::Push if done => format!("Push de {repo} fait"),
        DeliveryKind::Push => format!("Push de {repo}"),
        DeliveryKind::Pull if done => format!("PR {} ouverte", pull_name(&step.detail)),
        DeliveryKind::Pull => "Ouverture de la PR".into(),
        DeliveryKind::Parent => {
            let parent = known.and_then(|repo| replica.repos.get(repo.parent.as_ref()?));
            let parent = parent.map(|repo| repo.name.as_str()).unwrap_or_default();
            if done { format!("Repo {parent} mis à jour") } else { format!("Mise à jour du repo {parent}") }
        }
        DeliveryKind::Follow if step.detail == NO_CHECK => "Pas de CI pour ce commit".into(),
        DeliveryKind::Follow if failed => "La CI échoue".into(),
        DeliveryKind::Follow if done => match step.detail.parse() {
            Ok(1) => "1 check passé".into(),
            Ok(number) => format!("{} passés", count(number, "check")),
            Err(_) => "Checks passés".into(),
        },
        DeliveryKind::Follow => "Suivi de la CI".into(),
    };
    let detail = match &step.state {
        DeliveryState::Failed { reason } => reason.clone(),
        DeliveryState::Running if step.kind == DeliveryKind::Follow => "Les checks tournent".into(),
        _ if matches!(step.kind, DeliveryKind::Pull | DeliveryKind::Follow) => String::new(),
        _ => step.detail.clone(),
    };
    (title, detail)
}

/// What the engine says if the forge has no check for a commit.
const NO_CHECK: &str = "no_check";

pub fn check_state(state: CheckState) -> &'static str {
    match state {
        CheckState::Failure => "Échec",
        CheckState::Pending => "En cours",
        CheckState::Warning => "Avertissement",
        CheckState::Success => "Réussi",
        CheckState::Skipped => "Ignoré",
    }
}

/// Where a pull request is in its life, under its checks.
pub fn pull_life(pull: &Pull) -> String {
    match (pull.state, &pull.merged_by) {
        (PullState::Open, _) => "Suivie jusqu’au merge".into(),
        (PullState::Merged, Some(by)) => format!("Mergée par {by}"),
        (PullState::Merged, None) => "Mergée".into(),
        (PullState::Closed, _) => "Fermée sans merge".into(),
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

/// `3 fichiers, +63 −2`
pub fn size_of(files: usize, added: u32, removed: u32) -> String {
    format!("{}, +{added} −{removed}", count(files, "fichier"))
}

pub fn join(items: impl IntoIterator<Item = String>) -> String {
    items.into_iter().filter(|item| !item.is_empty()).collect::<Vec<_>>().join(", ")
}

/// `la forge, Git et Claude Code`
pub fn and(items: impl IntoIterator<Item = String>) -> String {
    let mut items: Vec<String> = items.into_iter().filter(|item| !item.is_empty()).collect();
    match items.pop() {
        Some(last) if !items.is_empty() => format!("{} et {last}", items.join(", ")),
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
        assert_eq!(count(1, "fichier"), "1 fichier");
        assert_eq!(count(0, "fichier"), "0 fichier");
        assert_eq!(count(12_000, "token"), "12\u{202f}000 tokens");
        assert_eq!(bytes(1_900), "1,9 Ko");
        assert_eq!(bytes(20_400), "20 Ko");
        assert_eq!(bytes(1_536 << 20), "1,5 Go");
        assert_eq!(bytes(1 << 30), "1 Go", "a round size has no decimal");
        assert_eq!(bytes(512 << 20), "512 Mo", "the same unit as the settings");
        assert_eq!(duration(Duration::from_secs(48)), "48 secondes");
        assert_eq!(duration(Duration::from_secs(60 * 130)), "2 h 10");
    }

    #[test]
    fn a_list_ends_with_and() {
        let list = |items: &[&str]| and(items.iter().map(|item| item.to_string()));
        assert_eq!(list(&[]), "");
        assert_eq!(list(&["Git"]), "Git");
        assert_eq!(list(&["Git", "", "la forge"]), "Git et la forge");
        assert_eq!(list(&["Git", "la forge", "Go"]), "Git, la forge et Go");
    }

    #[test]
    fn a_time_is_relative_then_a_date() {
        let zone = TimeZone::UTC;
        let now = Timestamp(20_000 * 24 * 60 * MINUTE + 15 * 60 * MINUTE);
        assert_eq!(ago(now, now, &zone), "à l’instant");
        assert_eq!(ago(now, Timestamp(now.0 - 5 * MINUTE), &zone), "il y a 5 min");
        assert_eq!(ago(now, Timestamp(now.0 - 180 * MINUTE), &zone), "il y a 3 h");
        assert_eq!(ago(now, Timestamp(now.0 - 20 * 60 * MINUTE), &zone), "hier");
        assert_eq!(ago(now, Timestamp(now.0 - 3 * 24 * 60 * MINUTE), &zone), "il y a 3 jours");
        assert_eq!(ago(now, Timestamp(now.0 - 40 * 24 * 60 * MINUTE), &zone), "25 août");
    }

    #[test]
    fn a_limit_says_when_it_restarts() {
        let zone = TimeZone::UTC;
        let now = Timestamp(20_000 * 24 * 60 * MINUTE + 15 * 60 * MINUTE);
        assert_eq!(reset(now, Timestamp(now.0 + 3 * MINUTE), &zone), "Remise à zéro à 15:03, dans 3 minutes");
        assert_eq!(
            reset(now, Timestamp(now.0 + 2 * 24 * 60 * MINUTE), &zone),
            "Remise à zéro dimanche 6 octobre à 15:00"
        );
    }

    #[test]
    fn a_message_of_the_user_shows_as_typed() {
        assert_eq!(literal("Lis __init__.py"), "Lis \\_\\_init\\_\\_\\.py");
        assert_eq!(literal("# pas un titre\n- pas une liste"), "\\# pas un titre\\\n\\- pas une liste");
        assert_eq!(literal("un\n\ndeux"), "un\n\ndeux", "a blank line stays a new paragraph");
        assert_eq!(literal("    code\n\tfin"), "\u{a0}\u{a0}\u{a0}\u{a0}code\\\n\u{a0}\u{a0}\u{a0}\u{a0}fin");
        assert_eq!(literal("é ✓ 42"), "é ✓ 42");
    }

    #[test]
    fn a_model_has_a_short_name() {
        assert_eq!(model(Some("claude-opus-5-5")), "Opus 5.5");
        assert_eq!(model(Some("claude-fable-5-2-20261101")), "Fable 5.2");
        assert_eq!(model(Some("haiku")), "Haiku");
    }
}
