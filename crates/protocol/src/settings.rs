use crate::{CrewSettings, Effort, Maintainer, MemoryLimit, Mode, TicketStage, TicketStatus};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};

/// What the user can choose. The engine keeps it in the database and in `settings.json`, which has only the changes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: ThemeChoice,
    /// From 0.8 to 1.3. It spreads the greys of the theme.
    pub contrast: f32,
    /// From 0.85 to 1.2. It changes the text and not the place of things.
    pub text_size: f32,
    pub colors: Colors,
    pub fonts: Fonts,
    pub detail: Detail,
    /// The tools between two texts of Claude show in one line that opens.
    pub group_tools: bool,
    /// The lines of a tool output before it opens with a click. The chat is the only part that scrolls.
    pub output_lines: u32,
    /// The keys of an action, by the name of the action. An empty text leaves the action without keys.
    pub shortcuts: BTreeMap<String, String>,
    pub notify: Notify,
    pub alerts: Alerts,
    pub forge: Forge,
    pub tracker: TrackerSettings,
    pub crew: CrewSettings,
    pub claude: ClaudeSettings,
    pub review: ReviewSettings,
    pub delivery: DeliverySettings,
    pub code: CodeSettings,
    pub rules: RulesSettings,
    pub keep: Keep,
    pub memory: MemoryWatch,
    pub slow: SlowWatch,
    pub update: UpdateSettings,
    /// Folders where the engine looks for repositories.
    pub roots: Vec<PathBuf>,
    pub trace: bool,
    /// Seconds that the engine waits after the user closes the last window. Then it stops with the `claude` processes
    /// and the language servers. A window that crashes stops nothing.
    pub stop_secs: u32,
    pub maintainer: Option<Maintainer>,
    /// The editor formats a file before it saves it.
    pub format_on_save: bool,
    /// The needs of the app that the user puts off, by `Need::key`. The app does not ask for them at start.
    pub setup_later: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemeChoice::Dark,
            contrast: 1.0,
            text_size: 1.0,
            colors: Colors::default(),
            fonts: Fonts::default(),
            detail: Detail::Normal,
            group_tools: false,
            output_lines: 12,
            shortcuts: BTreeMap::new(),
            notify: Notify::default(),
            alerts: Alerts::default(),
            forge: Forge::default(),
            tracker: TrackerSettings::default(),
            crew: CrewSettings::default(),
            claude: ClaudeSettings::default(),
            review: ReviewSettings::default(),
            delivery: DeliverySettings::default(),
            code: CodeSettings::default(),
            rules: RulesSettings::default(),
            keep: Keep::default(),
            memory: MemoryWatch::default(),
            slow: SlowWatch::default(),
            update: UpdateSettings::default(),
            roots: Vec::new(),
            trace: false,
            stop_secs: 30,
            maintainer: None,
            format_on_save: false,
            setup_later: Vec::new(),
        }
    }
}

impl Settings {
    /// A file can have any number. Each one goes to the nearest value that works.
    #[must_use]
    pub fn bounded(mut self) -> Self {
        let within = |value: &mut u32, low: u32, high: u32| *value = (*value).clamp(low, high);
        self.contrast = if self.contrast.is_finite() { self.contrast.clamp(0.8, 1.3) } else { 1.0 };
        self.text_size = if self.text_size.is_finite() { self.text_size.clamp(0.85, 1.2) } else { 1.0 };
        within(&mut self.output_lines, 3, 200);
        within(&mut self.alerts.context, 10, 100);
        within(&mut self.alerts.limits, 10, 100);
        within(&mut self.forge.poll_secs, 15, 24 * 3600);
        within(&mut self.tracker.poll_secs, 30, 24 * 3600);
        within(&mut self.stop_secs, 0, 3600);
        within(&mut self.claude.idle_mins, 1, 24 * 60);
        within(&mut self.claude.limits_mins, 0, 24 * 60);
        within(&mut self.review.hold_secs, 0, 60);
        within(&mut self.delivery.check_every_secs, 5, 3600);
        within(&mut self.delivery.check_limit_mins, 1, 24 * 60);
        within(&mut self.delivery.title_chars, 20, 200);
        within(&mut self.code.test_limit_mins, 1, 24 * 60);
        within(&mut self.rules.check_hours, 1, 24 * 30);
        within(&mut self.rules.questions, 0, 50);
        within(&mut self.rules.tree_secs, 1, 3600);
        within(&mut self.keep.outputs_days, 1, 3650);
        within(&mut self.keep.checkpoints_days, 1, 3650);
        within(&mut self.keep.checkpoints_per_thread, 1, 1000);
        within(&mut self.keep.checkpoint_file_mb, 1, 1000);
        within(&mut self.keep.checkpoint_total_mb, 1, 10_000);
        within(&mut self.memory.rise_mins, 8, 120);
        within(&mut self.update.check_hours, 0, 24 * 30);
        for limit in [&mut self.claude.memory, &mut self.code.program_memory, &mut self.code.language_memory] {
            *limit = limit.bounded();
        }
        self
    }

    /// What the user chose, with the parts of `now` that only the engine writes.
    #[must_use]
    pub fn over(&self, now: &Self) -> Self {
        let maintainer = match (&self.maintainer, &now.maintainer) {
            (Some(own), Some(now)) => Some(Maintainer { on: own.on, per_hour: own.per_hour, ..now.clone() }),
            (_, now) => now.clone(),
        };
        let forge = Forge { has_token: now.forge.has_token, ..self.forge.clone() };
        let tracker = TrackerSettings { has_token: now.tracker.has_token, ..self.tracker.clone() };
        Self { forge, tracker, maintainer, ..self.clone() }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeChoice {
    #[default]
    Dark,
    Light,
    System,
}

/// Two colors make a theme: the base gives the greys and the accent gives the rest. `None` takes the one of the app.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Colors {
    pub dark: ThemeColors,
    pub light: ThemeColors,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeColors {
    /// `#rrggbb`.
    pub base: Option<String>,
    pub accent: Option<String>,
}

/// The names of fonts that the system has. `None` takes the one of the app.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Fonts {
    pub text: Option<String>,
    pub code: Option<String>,
}

/// How much of the work of Claude a thread shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Detail {
    #[default]
    Normal,
    Detailed,
    Full,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Notify {
    pub pull_arrived: bool,
    pub messages_ready: bool,
    /// Someone wrote on a pull request of the user.
    pub remarks: bool,
    pub decisions: bool,
    /// A thread finished the work that the user asked for.
    pub turns: bool,
    /// Once a day, the todos of the day.
    pub todos: bool,
}

impl Default for Notify {
    fn default() -> Self {
        Self { pull_arrived: true, messages_ready: true, remarks: true, decisions: true, turns: true, todos: true }
    }
}

/// The percentages from which a gauge becomes orange.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Alerts {
    /// The context of a thread.
    pub context: u32,
    /// The limits of the plan of Claude.
    pub limits: u32,
}

impl Default for Alerts {
    fn default() -> Self {
        Self { context: 80, limits: 75 }
    }
}

/// The token is not here. It is in the keyring of the system.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Forge {
    pub url: Option<String>,
    pub poll_secs: u32,
    pub has_token: bool,
    /// Slugs the user does not want to see in Reviews.
    pub muted: Vec<String>,
}

impl Default for Forge {
    fn default() -> Self {
        Self { url: None, poll_secs: 60, has_token: false, muted: Vec::new() }
    }
}

/// The tracker of the tickets, such as Jira. The token is not here. It is in the keyring of the system.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TrackerSettings {
    pub url: Option<String>,
    /// The account that the token belongs to.
    pub email: String,
    pub has_token: bool,
    pub poll_secs: u32,
    /// The keys of the projects whose tickets show, such as `SHOP`. Empty shows only the tickets of the user.
    pub projects: Vec<String>,
    /// A condition in the language of the tracker that a ticket of the projects must meet. Empty adds none.
    pub query: String,
    /// The name of the field that says who answers for a ticket. `None` when the tracker has no such field.
    pub owner_field: Option<String>,
    /// Claude starts the first step of a ticket that arrives for the user, without a click.
    pub plan_new: bool,
    pub moves: WorkMoves,
    /// The teams that the user follows. The first one is the team of the user.
    pub teams: Vec<TrackerTeam>,
    /// The names of the statuses that end a ticket for the user, after the ones that the tracker counts as done.
    pub final_statuses: Vec<String>,
    /// The names of the statuses that the tracker counts as done and that do not end a ticket for the user.
    pub open_statuses: Vec<String>,
}

fn is_same_name(one: &str, other: &str) -> bool {
    one.trim().to_lowercase() == other.trim().to_lowercase()
}

/// A team that the user follows, by its board in the tracker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackerTeam {
    pub id: u64,
    pub name: String,
}

/// The name of the status that a ticket takes at each moment of the work. Without a name, the ticket stays as it is.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkMoves {
    pub start: Option<String>,
    pub open: Option<String>,
    pub merged: Option<String>,
}

impl Default for TrackerSettings {
    fn default() -> Self {
        Self {
            url: None,
            email: String::new(),
            has_token: false,
            poll_secs: 120,
            projects: Vec::new(),
            query: String::new(),
            owner_field: None,
            plan_new: false,
            moves: WorkMoves::default(),
            teams: Vec::new(),
            final_statuses: ["In Qualif", "In Preprod"].map(String::from).into(),
            open_statuses: Vec::new(),
        }
    }
}

impl TrackerSettings {
    /// The teams that a user can follow. The app asks the tracker for the sprints of each one at each read.
    pub const TEAMS: usize = 12;

    /// The tracker gives other tickets with `other`, or other fields, so the app reads them again.
    pub fn asks_other_tickets(&self, other: &Self) -> bool {
        let asked =
            |s: &Self| (s.url.clone(), s.email.clone(), s.projects.clone(), s.query.clone(), s.owner_field.clone());
        let teams = |s: &Self| s.teams.iter().map(|team| team.id).collect::<BTreeSet<_>>();
        asked(self) != asked(other) || teams(self) != teams(other)
    }

    /// The tracker says that the ticket is done, or the user counts the status as the end.
    pub fn is_final(&self, status: &TicketStatus) -> bool {
        let is_in = |names: &[String]| names.iter().any(|name| is_same_name(name, &status.name));
        (status.stage == TicketStage::Done || is_in(&self.final_statuses)) && !is_in(&self.open_statuses)
    }

    pub fn set_final(&mut self, status: &TicketStatus, on: bool) {
        for names in [&mut self.final_statuses, &mut self.open_statuses] {
            names.retain(|name| !is_same_name(name, &status.name));
        }
        // Another project can use the same name for another stage, so the choice always keeps the name.
        let names = if on { &mut self.final_statuses } else { &mut self.open_statuses };
        names.push(status.name.clone());
    }

    /// Reads another tracker, which has other boards.
    pub fn move_to(&mut self, url: Option<String>) {
        if self.url != url {
            self.teams.clear();
        }
        self.url = url;
    }

    pub fn is_full(&self) -> bool {
        self.teams.len() >= Self::TEAMS
    }

    /// Follows a team after the others. A team that the user follows already only takes its new name.
    pub fn follow_team(&mut self, team: TrackerTeam) {
        self.follow_team_at(self.teams.len(), team);
    }

    /// Follows a team at this place. The first one is the team of the user.
    pub fn follow_team_at(&mut self, place: usize, team: TrackerTeam) {
        let is_full = self.is_full();
        match self.teams.iter_mut().find(|known| known.id == team.id) {
            Some(known) => known.name = team.name,
            None if is_full => {}
            None => self.teams.insert(place.min(self.teams.len()), team),
        }
    }

    pub fn leave_team(&mut self, team: u64) {
        self.teams.retain(|known| known.id != team);
    }

    /// Makes a followed team the one of the user.
    pub fn own_team(&mut self, team: u64) {
        self.teams.sort_by_key(|known| known.id != team);
    }

    pub fn is_connected(&self) -> bool {
        self.has_token && self.url.is_some()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClaudeSettings {
    pub binary: Option<PathBuf>,
    pub model: Option<String>,
    /// The effort of a new thread. `None` leaves it to Claude Code.
    pub effort: Option<Effort>,
    pub mode: Mode,
    /// Arguments to add to the command `claude` of each thread.
    pub args: Vec<String>,
    /// Variables to add to the environment of `claude`.
    pub env: BTreeMap<String, String>,
    /// Claude keeps a task list, which the window shows. Claude Code gives the task tools only to some models by itself.
    pub tasks: bool,
    /// A process without work stops after this time. The next message starts it again.
    pub idle_mins: u32,
    /// The memory of each thread: Claude Code and the commands that it runs.
    pub memory: MemoryLimit,
    /// The gauges of the plan are read again after this time while a window is open. Claude Code used in another
    /// place changes them too. Zero reads them only after a turn.
    pub limits_mins: u32,
    /// The MCP servers that are off in a new thread. The tools of a server take room in each conversation.
    pub muted: Vec<String>,
}

impl Default for ClaudeSettings {
    fn default() -> Self {
        Self {
            binary: None,
            model: None,
            effort: None,
            mode: Mode::default(),
            args: Vec::new(),
            env: BTreeMap::new(),
            tasks: true,
            idle_mins: 10,
            memory: MemoryLimit::Percent(50),
            limits_mins: 5,
            muted: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReviewSettings {
    pub language: String,
    /// Write `issue (blocking):` in front of each message on the forge.
    pub conventional: bool,
    pub short: bool,
    /// Seconds during which the user can cancel a send.
    pub hold_secs: u32,
    /// The reviews show on the page Work with the tickets and the threads.
    pub on_work: bool,
    /// Names of folders or ends of file names that the map of a pull request leaves out, with the usual ones.
    pub map_skips: Vec<String>,
}

impl Default for ReviewSettings {
    fn default() -> Self {
        Self {
            language: "fr".into(),
            conventional: true,
            short: true,
            hold_secs: 5,
            on_work: true,
            map_skips: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DeliverySettings {
    /// Follow the checks of the forge after a delivery.
    pub follow: bool,
    pub check_every_secs: u32,
    pub check_limit_mins: u32,
    /// The longest title that the app proposes for a commit and for a pull request.
    pub title_chars: u32,
}

impl Default for DeliverySettings {
    fn default() -> Self {
        Self { follow: true, check_every_secs: 20, check_limit_mins: 60, title_chars: 72 }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CodeSettings {
    /// The path of a program in place of the one that the app finds, by its name: `gopls`, `prettier`, `node`. An
    /// empty path means that the app does not use this program.
    pub programs: BTreeMap<String, String>,
    /// The command that formats the files with this extension. It reads the text and writes the result. `$FILE` is the
    /// path.
    pub formatters: BTreeMap<String, String>,
    /// The extensions of the files that a link of a text opens in the app of the system, such as a page in the
    /// browser. The other files open in the panel.
    pub open_with_system: Vec<String>,
    pub test_limit_mins: u32,
    /// The memory of each test and of each program in the debugger.
    pub program_memory: MemoryLimit,
    /// The memory of each language server.
    pub language_memory: MemoryLimit,
}

impl Default for CodeSettings {
    fn default() -> Self {
        Self {
            programs: BTreeMap::new(),
            formatters: BTreeMap::new(),
            open_with_system: ["html", "htm", "pdf"].map(String::from).to_vec(),
            test_limit_mins: 10,
            program_memory: MemoryLimit::Percent(50),
            language_memory: MemoryLimit::Percent(30),
        }
    }
}

/// The search for rules of Claude Code that are no longer true.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RulesSettings {
    pub check_hours: u32,
    /// The questions that one search can ask. Zero stops the search.
    pub questions: u32,
    /// The time that the engine keeps the folders and the files of a repository. A change that the watcher sees ends
    /// it sooner. The watcher does not follow a repository inside another one.
    pub tree_secs: u32,
}

impl Default for RulesSettings {
    fn default() -> Self {
        Self { check_hours: 24, questions: 3, tree_secs: 60 }
    }
}

/// How long and how much the app keeps on the disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Keep {
    /// The long outputs of the tools and their images. The thread keeps the first lines.
    pub outputs_days: u32,
    pub checkpoints_days: u32,
    pub checkpoints_per_thread: u32,
    /// A larger file stays out of a checkpoint.
    pub checkpoint_file_mb: u32,
    pub checkpoint_total_mb: u32,
}

impl Default for Keep {
    fn default() -> Self {
        Self {
            outputs_days: 30,
            checkpoints_days: 14,
            checkpoints_per_thread: 50,
            checkpoint_file_mb: 10,
            checkpoint_total_mb: 500,
        }
    }
}

/// When the memory of the app itself is not normal. The app then reports an error, and the maintainer studies it. Each
/// value is a limit of memory, and `none` turns its check off.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MemoryWatch {
    /// The window process stays over it for some minutes.
    pub window: MemoryLimit,
    pub engine: MemoryLimit,
    /// A process rises by this much at least during `rise_mins`, and never goes back down.
    pub rise: MemoryLimit,
    pub rise_mins: u32,
}

impl Default for MemoryWatch {
    fn default() -> Self {
        Self {
            window: MemoryLimit::Megabytes(1024),
            engine: MemoryLimit::Megabytes(512),
            rise: MemoryLimit::Megabytes(256),
            rise_mins: 60,
        }
    }
}

/// When the app is slow enough to be an error of the app. Zero turns a check off.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SlowWatch {
    /// A frame of the window takes longer than this. The user sees the window stop.
    pub frame_ms: u32,
    /// The first image of a window comes later than this after the launch.
    pub start_ms: u32,
    /// The engine answers a question of a window later than this.
    pub answer_ms: u32,
    /// An operation of this version takes this share more time than in the version before, at the 95th percentile.
    pub slower_percent: u32,
}

impl Default for SlowWatch {
    fn default() -> Self {
        Self { frame_ms: 50, start_ms: 1000, answer_ms: 2000, slower_percent: 50 }
    }
}

/// Where the app finds its new versions. Only an app that its installer put in place updates itself. The engine puts a
/// new version beside the current one, and the next launch opens it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateSettings {
    /// The GitHub repository of the releases, as `owner/name`. The build gives the default. Empty turns the updates off.
    pub repo: String,
    /// The engine installs a new version by itself. Without it, the window offers the version.
    pub automatic: bool,
    /// The app also takes the experimental versions, before the other users.
    pub experimental: bool,
    /// Hours between two looks. Zero turns the updates off.
    pub check_hours: u32,
    /// The program that gives a GitHub token, for a private repository. Empty sends no token.
    pub token_command: Vec<String>,
}

impl Default for UpdateSettings {
    fn default() -> Self {
        Self {
            repo: option_env!("APP_UPDATE_REPO").unwrap_or_default().to_string(),
            automatic: true,
            experimental: false,
            check_hours: 1,
            token_command: vec!["gh".into(), "auth".into(), "token".into()],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_keeps_what_the_engine_wrote() {
        let link = |on, thread: Option<&str>| Maintainer {
            on,
            workspace: "w".into(),
            source: "/src".into(),
            repo: None,
            thread: thread.map(Into::into),
            per_hour: 6,
        };
        let mut now = Settings { maintainer: Some(link(true, Some("t"))), ..Settings::default() };
        now.forge.has_token = true;
        now.tracker.has_token = true;
        let wanted = Settings { text_size: 1.1, maintainer: Some(link(false, None)), ..Settings::default() };
        let merged = wanted.over(&now);
        assert!(merged.forge.has_token && merged.tracker.has_token);
        assert_eq!(merged.text_size, 1.1);
        assert_eq!(merged.maintainer, Some(link(false, Some("t"))));
    }

    #[test]
    fn the_settings_of_an_app_without_tickets_keep_the_forge() {
        let mut stored = serde_json::to_value(Settings::default()).unwrap();
        let fields = stored.as_object_mut().unwrap();
        assert!(fields.remove("tracker").is_some() && fields.remove("crew").is_some());
        fields["forge"]["url"] = "https://git.test".into();
        fields["forge"]["has_token"] = true.into();
        let read: Settings = serde_json::from_value(stored).unwrap();
        assert_eq!((read.forge.url.as_deref(), read.forge.has_token), (Some("https://git.test"), true));
        assert_eq!((read.tracker, read.crew), (TrackerSettings::default(), CrewSettings::default()));
    }

    #[test]
    fn the_updates_install_alone_until_the_user_says_no() {
        let read = |text: &str| serde_json::from_str::<Settings>(text).unwrap().update;
        assert!(read("{}").automatic && read(r#"{ "update": { "experimental": true } }"#).automatic);
        assert!(!read(r#"{ "update": { "automatic": false } }"#).automatic);
    }

    #[test]
    fn the_final_statuses_are_the_done_ones_and_the_names_of_the_user() {
        let status = |name: &str, stage| TicketStatus { id: String::new(), name: name.into(), stage };
        let mut tracker = TrackerSettings::default();
        let (done, check) = (status("Done", TicketStage::Done), status("in qualif ", TicketStage::Doing));
        let review = status("In Review", TicketStage::Doing);
        assert_eq!([&done, &check, &review].map(|one| tracker.is_final(one)), [true, true, false]);
        for (one, on) in [(&done, false), (&check, false), (&review, true)] {
            tracker.set_final(one, on);
            tracker.set_final(one, on);
        }
        assert_eq!([&done, &check, &review].map(|one| tracker.is_final(one)), [false, false, true]);
        assert_eq!((tracker.final_statuses.len(), tracker.open_statuses.len()), (2, 2));
        tracker.set_final(&done, true);
        assert!(tracker.is_final(&done));
        assert_eq!((tracker.final_statuses.len(), tracker.open_statuses.len()), (3, 1));
        let of_another_project = status("done", TicketStage::Doing);
        assert!(tracker.is_final(&of_another_project), "the two projects share the name");
    }

    #[test]
    fn the_first_team_is_the_one_of_the_user() {
        let team = |id| TrackerTeam { id, name: format!("Team {id}") };
        let mut tracker = TrackerSettings::default();
        for id in [1, 2, 3, 2] {
            tracker.follow_team(team(id));
        }
        let before = tracker.clone();
        tracker.own_team(3);
        assert_eq!(tracker.teams, [team(3), team(1), team(2)]);
        assert!(!before.asks_other_tickets(&tracker), "the order changes no question");
        tracker.leave_team(1);
        assert_eq!(tracker.teams, [team(3), team(2)]);
        assert!(before.asks_other_tickets(&tracker));
        tracker.follow_team_at(1, team(1));
        assert_eq!(tracker.teams, [team(3), team(1), team(2)]);
        (4..100).for_each(|id| tracker.follow_team(team(id)));
        assert_eq!(tracker.teams.len(), TrackerSettings::TEAMS);
    }

    #[test]
    fn a_number_out_of_range_goes_to_the_nearest_one() {
        let wild = Settings {
            contrast: f32::NAN,
            text_size: 9.0,
            forge: Forge { poll_secs: 0, ..Forge::default() },
            keep: Keep { outputs_days: 0, ..Keep::default() },
            ..Settings::default()
        };
        let sane = wild.bounded();
        assert_eq!((sane.contrast, sane.text_size), (1.0, 1.2));
        assert_eq!((sane.forge.poll_secs, sane.keep.outputs_days), (15, 1));
    }

    #[test]
    fn the_default_settings_are_in_range() {
        assert_eq!(Settings::default().bounded(), Settings::default());
    }
}
