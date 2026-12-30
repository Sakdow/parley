//! What a conversation learns of a pull request between two messages, and the folder where a correction works.

use super::*;
use std::{fs, path::PathBuf};

const QUIET: &str = "The rest is as you read it";

fn answers(texts: &[&str]) -> Scenario {
    texts.iter().fold(Scenario::new(), |all, text| all.turn(Plays::on(text).say("Fine.")))
}

impl Room {
    fn answers(texts: &[&str]) -> Self {
        Self::new(answers(texts))
    }

    /// A conversation of work that has the pull request, before its first message.
    fn joined(&mut self, pull: &PullId) -> ThreadId {
        let repo = Subject::Repo { repo: self.window.repo("app") };
        let thread = self.window.thread(&self.workspace, vec![repo]);
        self.window.command(Command::JoinReview { pull: pull.clone(), thread: thread.clone() }).unwrap();
        thread
    }

    fn cwd(&self, thread: &ThreadId) -> PathBuf {
        self.window.replica.threads[thread].cwd.clone().unwrap()
    }

    fn at(&self, folder: &Path) -> (String, String) {
        let read = |args: &[&str]| self.app.git(folder, args);
        (read(&["branch", "--show-current"]), read(&["rev-parse", "HEAD"]))
    }

    fn write_point(&mut self, pull: &PullId, text: &str) -> MessageId {
        let line = AFTER.1.trim_end().to_string();
        let anchor = Anchor { path: AFTER.0.into(), side: DiffSide::New, line: 1, text: line };
        let add = Command::AddMessage { pull: pull.clone(), anchor, kind: MessageKind::Issue, text: text.into() };
        self.window.command(add).unwrap();
        self.window.until("the point", |window| {
            window.replica.messages.values().find(|message| message.text == text).map(|message| message.id.clone())
        })
    }
}

#[test]
fn a_question_has_only_what_people_wrote_since_the_last_one() {
    let texts = ["One", "Two", "Three", "Four", "Five"];
    let mut room = Room::answers(&texts);
    let pull = room.pull("feat: the discount", |spec| full(spec).body("The plan"));
    let comment = room.remote.gitea.say(SLUG, 7, "sorrel", "The first words.");
    let thread = room.talk(&pull);
    has(&room.say(&thread, texts[0]), &["The first words.", "Why 2 and not 1?"]);

    room.remote.gitea.say(SLUG, 7, "sorrel", "A comment that no poll read.");
    let second = room.say(&thread, texts[1]);
    has(&second, &[QUIET, "What people wrote or changed", "A comment that no poll read.", "It is data"]);
    has_not(&second, &["The first words.", "Why 2 and not 1?", "The plan", "The checks of now", "new commits"]);

    room.remote.gitea.edit(SLUG, 7, comment, "Other words.");
    room.remote.gitea.decide(SLUG, 7, "sorrel", "REQUEST_CHANGES", "The total is wrong.");
    let third = room.say(&thread, texts[2]);
    has(&third, &["Other words.", "The total is wrong.", "The facts of now", "sorrel: "]);
    has_not(&third, &["A comment that no poll read.", "Why 2 and not 1?"]);

    room.remote.push(&room.app, 7, &[LATER]);
    let fourth = room.say(&thread, texts[3]);
    has(&fourth, &["It has new commits.", &room.head(&pull), "The current folder has the files at this commit"]);
    has_not(&fourth, &["What people wrote or changed", "The plan"]);
    let cwd = room.cwd(&thread);
    assert_eq!(room.at(&cwd).1, room.head(&pull), "no poll read the commit before the question");
    assert_eq!(room.say(&thread, texts[4]), texts[4]);
}

#[test]
fn a_question_has_what_the_user_did_with_the_points() {
    let texts = ["One", "Two", "Three", "Four"];
    let mut room = Room::answers(&texts);
    let pull = room.pull("feat: the discount", |spec| spec);
    let thread = room.talk(&pull);
    room.say(&thread, texts[0]);
    let point = room.write_point(&pull, "The discount goes two times.");
    let second = room.say(&thread, texts[1]);
    has(&second, &["The points that the user wrote, changed, sent or discarded", "The discount goes two times."]);
    room.window.command(Command::Discard { message: point }).unwrap();
    has(&room.say(&thread, texts[2]), &["The points that the user wrote", "discarded"]);
    assert_eq!(room.say(&thread, texts[3]), texts[3]);
}

#[test]
fn a_forge_that_stops_answering_is_said_one_time() {
    let texts = ["One", "Two", "Three", "Four", "Five"];
    let mut room = Room::answers(&texts);
    let pull = room.pull("feat: the discount", full);
    let thread = room.talk(&pull);
    room.say(&thread, texts[0]);
    let down = || Fault::new("GET", "/repos/", Effect::Status(403, "no right".into())).times(100_000);
    room.remote.gitea.fail(down());
    let second = room.say(&thread, texts[1]);
    has(&second, &["What the app could not read", "The state of now", "you do not have its state of now"]);
    has(&second, &["The app sees no change of the pull request team/app#7 since your last answer."]);
    has_not(&second, &["Number of discussions", "Nobody wrote", "THE LAST LINE OF THE COMMENT", QUIET]);
    assert_eq!(room.say(&thread, texts[2]), texts[2], "the same silence is not new");
    room.remote.gitea.heal();
    let fourth = room.say(&thread, texts[3]);
    has(&fourth, &["The app sees no change", "The app can read all the parts of the pull request again."]);
    has_not(&fourth, &["THE LAST LINE OF THE COMMENT", "What the app could not read"]);
    room.remote.gitea.say(SLUG, 7, "sorrel", "The forge is back.");
    let fifth = room.say(&thread, texts[4]);
    has(&fifth, &["The forge is back.", QUIET]);
    has_not(&fifth, &["The app can read all the parts", "The app sees no change"]);
}

#[test]
fn a_folder_that_cannot_follow_the_pull_request_is_not_called_current() {
    let texts = ["One", "Two"];
    let mut room = Room::answers(&texts);
    let pull = room.pull("feat: the discount", |spec| spec);
    let thread = room.talk(&pull);
    has(&room.say(&thread, texts[0]), &["The current folder has the files"]);
    let cwd = room.cwd(&thread);
    fs::write(cwd.join(AFTER.0), "a note of the user\n").unwrap();
    room.remote.push(&room.app, 7, &[LATER]);
    let second = room.say(&thread, texts[1]);
    has(&second, &["It has new commits.", "The files of the pull request in the current folder"]);
    has(&second, &[&format!("git -C {} diff", room.remote.clone.display())]);
    has_not(&second, &["The current folder has the files"]);
}

#[test]
fn a_computer_without_a_clone_has_the_whole_diff_in_a_file() {
    let texts = ["One", "Two", "Three"];
    let mut room = Room::on_a_computer(answers(&texts), false);
    let pull = room.pull("feat: the discount", |spec| spec.commits(2));
    let thread = room.talk(&pull);
    let first = room.say(&thread, texts[0]);
    let file = |text: &str| -> PathBuf {
        let rest = text.split("The whole diff ").nth(1).unwrap_or_else(|| panic!("no file in\n{text}"));
        rest.split('`').nth(1).unwrap().into()
    };
    has(&first, &["does not have the files of this commit. The whole diff is in", "`src/total.ts`: changed, +1 -1"]);
    has_not(&first, &["The current folder has the files", "git -C", "git diff", "- The commits: "]);
    has(&first, &["- The clone on this computer, with the map of the change: no clone of team/app"]);
    assert!(place(&first, "feat: part 1\n\nWhy part 1.") < place(&first, "feat: part 2\n\nWhy part 2."), "{first}");
    let old = file(&first);
    has(&fs::read_to_string(&old).unwrap(), &["-export const total = 1;", "+export const total = 2;"]);
    let flags = room.app.claude.starts().concat();
    assert!(flags.iter().any(|flag| Path::new(flag) == old.parent().unwrap()), "Claude can read it: {flags:?}");

    assert_eq!(room.say(&thread, texts[1]), texts[1]);
    room.remote.push(&room.app, 7, &[LATER]);
    let third = room.say(&thread, texts[2]);
    has(&third, &["It has new commits.", "The whole diff of now is in"]);
    has_not(&third, &["git diff", "git -C"]);
    has(&fs::read_to_string(file(&third)).unwrap(), &["+export const total = 3;"]);
}

#[test]
fn commits_that_do_not_come_are_said() {
    let mut room = Room::on_a_computer(Scenario::new().turn(pass()), false);
    let pull = room.pull("feat: the discount", |spec| spec);
    let down = Fault::new("GET", "/pulls/7/commits", Effect::Status(403, "no right".into()));
    room.remote.gitea.fail(down.times(1000));
    room.talk(&pull);
    let thread = room.window.replica.pulls[&pull].review.thread.clone().unwrap();
    room.app.play(&answers(&["One"]));
    has(&room.say(&thread, "One"), &["What the app could not read", "- The commits: "]);
}

#[test]
fn the_submodules_of_a_pull_request_have_their_commit_and_a_way_to_read_them() {
    let mut room = Room::new(Scenario::new().turn(pass()));
    let module = room.app.repo("desk/libs/near", &[("near.ts", "export const near = 1;\n")]);
    let near = room.app.git(&module, &["rev-parse", "HEAD"]);
    room.app.repo("desk/libs/far", &[("far.ts", "export const far = 1;\n")]);
    let source = module.display().to_string();
    room.app.git(&room.remote.clone, &["clone", "-q", &source, "libs/near"]);
    let list = "[submodule \"near\"]\n\tpath = libs/near\n\turl = ../near\n[submodule \"far\"]\n\tpath = libs/far\n\turl = ../far\n";
    room.remote.pull(&room.app, 7, "feat: two modules", &[AFTER, (".gitmodules", list)]);
    room.remote.poll(&mut room.window);
    let pull = room.window.until("the pull request", |window| window.replica.pulls.keys().next().cloned());
    room.launch(&pull);
    let asked = room.last();
    let folder = room.remote.clone.join("libs/near").display().to_string();
    let read =
        format!("- `libs/near` at the commit {near}. Read a file of it with `git -C {folder} show {near}:<file>`");
    has(&asked, &["These folders are submodules", &read, "- `libs/far` at the commit"]);
    let far = asked.lines().find(|line| line.starts_with("- `libs/far` at")).unwrap();
    has(far, &["Its files are not on this computer."]);
}

#[test]
fn a_correction_works_on_the_branch_of_the_pull_request() {
    let mut room = Room::answers(&["discount goes two times", "Go on"]);
    let pull = room.pull("feat: the discount", |spec| spec);
    let point = room.write_point(&pull, "The discount goes two times.");
    let thread = room.joined(&pull);
    room.window.command(Command::Fix { message: point.clone(), thread: FixTarget::Joined }).unwrap();
    let origin = Origin::Fix { message: point };
    let turn = room.window.until("the correction", |window| {
        window.replica.open[&thread].turns.values().find(|turn| turn.origin == origin).map(|turn| turn.id.clone())
    });
    room.window.end(&thread, &turn);
    let (cwd, head) = (room.cwd(&thread), room.head(&pull));
    assert_ne!(cwd, room.remote.clone);
    assert_eq!(room.at(&cwd), ("topic-7".to_string(), head.clone()));
    assert_eq!(room.at(&room.remote.clone).0, "main", "the clone of the user does not move");
    let asked = room.last();
    let place = format!("The folder `{}` has the last commit of the pull request team/app#7, {head}", cwd.display());
    has(&asked, &["The discount goes two times.", &place, "It is on the branch `topic-7`."]);
    assert_eq!(asked.matches("has the last commit").count(), 1, "{asked}");
    has_not(&asked, &["CAUTION"]);
    assert_eq!(room.say(&thread, "Go on"), "Go on");
}

/// A pull request of the user, with a check that failed and a remark that waits for an answer.
fn mine(room: &mut Room) -> PullId {
    room.remote.mine(&room.app, 7, &[AFTER], |spec| {
        spec.check("unit tests", "failure", "2 of 40 tests fail")
            .remark(RemarkSpec::new("sorrel", AFTER.0, 1, "Rename this."))
            .remark(RemarkSpec::new("juniper", AFTER.0, 1, "Round it.").on_old_line().reply(ME, "I will do it."))
    });
    room.remote.poll(&mut room.window);
    room.window.until("my pull request", |window| {
        window.replica.pulls.values().find(|pull| pull.mine && pull.remarks > 0).map(|pull| pull.id.clone())
    })
}

const ORDERS: [&str; 4] = ["Get my pull request", "First say in one line", "change the code", "Do not commit"];

#[test]
fn a_message_in_the_thread_of_my_pull_request_has_its_state_and_no_order() {
    let mut room = Room::answers(&["What is left?"]);
    let pull = mine(&mut room);
    let thread = room.joined(&pull);
    let asked = room.say(&thread, "What is left?");
    has(&asked, &["The pull request team/app#7 of the user, as the app reads it now:", "`unit tests`: failed"]);
    let wait = place(&asked, "These remarks wait for an answer:");
    let open = place(&asked, "These remarks are still open, and the user wrote after them.");
    assert!(wait < place(&asked, "Rename this.") && place(&asked, "Rename this.") < open, "{asked}");
    assert!(open < place(&asked, "Round it.") && open < place(&asked, "I will do it."), "{asked}");
    has_not(&asked, &ORDERS);
    assert!(asked.ends_with("What is left?"), "{asked}");
}

#[test]
fn my_pull_request_without_a_remark_has_its_checks_and_its_conflict() {
    let mut room = Room::answers(&["What is left?", "And then?"]);
    room.remote.mine(&room.app, 7, &[AFTER], |spec| spec.check("unit tests", "failure", "2 of 40 tests fail"));
    room.remote.gitea.set_conflict("team/app", 7, true);
    room.remote.poll(&mut room.window);
    let pull = room.window.until("my pull request", |window| {
        window.replica.pulls.values().find(|pull| pull.mine && pull.conflict).map(|pull| pull.id.clone())
    });
    let thread = room.joined(&pull);
    let asked = room.say(&thread, "What is left?");
    has(&asked, &["The pull request team/app#7 of the user, as the app reads it now:", "`unit tests`: failed"]);
    has(&asked, &["The branch `topic-7` has a conflict with `main`.", "No open remark waits for an answer."]);
    has_not(&asked, &ORDERS);
    assert_eq!(room.say(&thread, "And then?"), "And then?");
}

#[test]
fn the_review_that_the_user_did_not_publish_is_there() {
    let mut room = Room::new(Scenario::new().turn(pass()));
    let pull = room.pull("feat: the discount", |spec| spec);
    room.remote.gitea.draft("team/app", 7, ME, "MY GENERAL DOUBT", (AFTER.0, 1, "MY DOUBT ON THE TOTAL"));
    room.launch(&pull);
    let asked = room.last();
    let title = place(&asked, "The user wrote these remarks in a review on the forge and did not publish it.");
    assert!(title < place(&asked, "MY GENERAL DOUBT") && title < place(&asked, "MY DOUBT ON THE TOTAL"), "{asked}");
    has(&asked[title..], &["Only the user sees them", "`src/total.ts`, line 1"]);
    has_not(&asked, &["Nobody wrote"]);
}

#[test]
fn a_point_whose_line_is_gone_is_not_a_sent_one() {
    let reads = Plays::on("Which points are left?").mcp("app", "read_review", json!({})).say("One.");
    let mut room = Room::new(Scenario::new().turn(reads));
    let pull = room.pull("feat: the discount", |spec| spec);
    let thread = room.talk(&pull);
    let point = room.write_point(&pull, "The discount goes two times.");
    room.remote.push(&room.app, 7, &[LATER]);
    room.remote.poll(&mut room.window);
    room.window
        .until("the lost line", |window| (window.replica.messages[&point].state == MessageState::Lost).then_some(()));
    has(&room.say(&thread, "Which points are left?"), &["state=\"its line is gone\"", "The discount goes two times."]);
    has(&room.app.claude.answers("read_review").pop().unwrap(), &["its line is gone"]);
}

#[test]
fn a_correction_in_the_thread_of_my_pull_request_has_one_problem_only() {
    let mut room = Room::answers(&["The discount goes two times"]);
    let pull = mine(&mut room);
    let thread = room.joined(&pull);
    let point = room.write_point(&pull, "The discount goes two times.");
    room.window.command(Command::Fix { message: point.clone(), thread: FixTarget::Joined }).unwrap();
    let origin = Origin::Fix { message: point };
    let turn = room.window.until("the correction", |window| {
        window.replica.open[&thread].turns.values().find(|turn| turn.origin == origin).map(|turn| turn.id.clone())
    });
    room.window.end(&thread, &turn);
    let asked = room.last();
    has(&asked, &["Correct a problem of the pull request team/app#7. Its branch is `topic-7`.", "has the last commit"]);
    has_not(&asked, &["Rename this.", "Round it.", "as the app reads it now", "Get my pull request"]);
    assert_eq!(asked.matches("The discount goes two times.").count(), 1, "{asked}");
}

#[test]
fn a_pull_request_of_a_fork_says_whose_branch_it_is() {
    let texts = ["Correct it"];
    let mut room = Room::answers(&texts);
    let pull = room.pull("feat: the discount", |spec| spec.branches("main", "main").fork("sorrel/app"));
    let thread = room.joined(&pull);
    let clone = room.remote.clone.clone();
    let before = room.at(&clone);
    let asked = room.say(&thread, texts[0]);
    has(&asked, &["team/app#7"]);
    has_not(&asked, &["git merge --ff-only"]);
    assert_eq!(room.at(&clone), before, "the main branch of the user stays where it was");

    let mut room = Room::new(Scenario::new().turn(pass()));
    let pull = room.pull("feat: the discount", |spec| spec.branches("main", "main").fork("sorrel/app"));
    room.launch(&pull);
    has(&room.last(), &["- Branches: `main` of the fork sorrel/app into `main`"]);
}

#[test]
fn a_correction_takes_the_folder_that_has_the_branch() {
    let mut room = Room::answers(&["Correct it"]);
    let pull = room.pull("feat: the discount", |spec| spec);
    let clone = room.remote.clone.clone();
    room.app.git(&clone, &["fetch", "-q", "origin"]);
    room.app.git(&clone, &["checkout", "-q", "topic-7"]);
    room.remote.push(&room.app, 7, &[LATER]);
    room.remote.poll(&mut room.window);
    let old = room.at(&clone).1;
    room.window.until("the new commit", |window| (window.replica.pulls[&pull].head.sha != old).then_some(()));
    let thread = room.joined(&pull);
    let asked = room.say(&thread, "Correct it");
    assert_eq!(room.cwd(&thread), clone);
    assert_eq!(room.at(&clone), ("topic-7".to_string(), room.head(&pull)), "it has the new commit");
    has(&asked, &["has the last commit of the pull request team/app#7", "joined the review of team/app#7"]);
}

#[test]
fn a_branch_with_other_commits_stays_and_claude_asks_before_a_change() {
    let mut room = Room::answers(&["Correct it"]);
    let pull = room.pull("feat: the discount", |spec| spec);
    let clone = room.remote.clone.clone();
    room.app.git(&clone, &["checkout", "-q", "-b", "topic-7"]);
    fs::write(clone.join(BEFORE.0), "export const total = 9;\n").unwrap();
    room.app.git(&clone, &["commit", "-q", "-a", "-m", "feat: mine"]);
    let mine = room.at(&clone);
    let thread = room.joined(&pull);
    let asked = room.say(&thread, "Correct it");
    assert_eq!(room.at(&room.cwd(&thread)), mine);
    let head = room.head(&pull);
    has(&asked, &["CAUTION: The folder", "does not have the last commit", &head, "ask the user with `ask_decision`"]);
}

#[test]
fn a_correction_leaves_the_branch_to_the_thread_that_works_on_it() {
    let slow = Plays::on("Work long").edit_file("src/total.ts", "2", "5").say("Changed.");
    let mut room = Room::new(Scenario::new().turn(slow).turn(Plays::on("Correct it").say("Done.")));
    let pull = room.pull("feat: the discount", |spec| spec);
    let first = room.joined(&pull);
    room.say(&first, "Work long");
    let held = room.cwd(&first);
    assert_eq!(room.at(&held).0, "topic-7");
    room.window.until("the work to ship", |window| {
        matches!(window.replica.threads[&first].activity, Activity::ReadyToShip { .. }).then_some(())
    });
    let second = room.joined(&pull);
    let asked = room.say(&second, "Correct it");
    let cwd = room.cwd(&second);
    assert!(cwd != held && cwd != room.remote.clone, "{cwd:?}");
    let (branch, head) = room.at(&cwd);
    assert!(head == room.head(&pull) && branch != "topic-7", "{branch} {head}");
    has(&asked, &["has the last commit of the pull request"]);
    has(&fs::read_to_string(held.join("src/total.ts")).unwrap(), &["total = 5"]);
}

#[test]
fn each_repository_of_a_work_has_a_folder_of_its_own() {
    let mut room = Room::new(Scenario::new().turn(gives("Plan", plan())));
    let other = room.app.repo("other", &[("readme.md", "The other one.\n")]);
    let add = Command::AddRepo { workspace: room.workspace.clone(), path: other.clone() };
    room.window.command(add).unwrap();
    room.window.until("the second repository", |window| {
        window.replica.repos.values().any(|repo| repo.name == "other").then_some(())
    });
    let repos = vec![room.window.repo("app"), room.window.repo("other")];
    let thread = room.start_in(&["plan", "code"], "", repos.clone());
    room.wait("plan", StepState::Asks);
    let folders: Vec<PathBuf> = {
        let thread = &room.window.replica.threads[&thread];
        repos.iter().map(|repo| thread.folder_of(repo).cloned().unwrap()).collect()
    };
    let under = room.app.state().join("worktrees");
    assert!(folders.iter().all(|folder| folder.starts_with(&under)), "{folders:?}");
    let asked = room.of_step("Plan");
    for (name, folder) in ["app", "other"].iter().zip(&folders) {
        has(&asked, &[&format!("- {name} in `{}`", folder.display())]);
    }
    has_not(&asked, &[&format!("`{}`", other.display()), &format!("`{}`", room.remote.clone.display())]);
    let flags = room.app.claude.starts().concat();
    assert!(flags.iter().any(|flag| Path::new(flag) == folders[1]), "Claude can write in the second one: {flags:?}");
}

#[test]
fn an_agent_without_a_shell_knows_who_has_one() {
    let mut room = Room::new(Scenario::new().turn(gives("Plan", plan())));
    room.start(&["plan"], "");
    room.wait("plan", StepState::Asks);
    let starts = room.app.claude.starts().concat();
    let agents = starts.iter().find(|flag| flag.contains("\"reviewer\"")).unwrap();
    let agents: Value = serde_json::from_str(agents).unwrap();
    let crew = room.window.replica.settings.crew.clone();
    let mut without = 0;
    for (name, agent) in agents.as_object().unwrap() {
        let runs = crew.profile(name).unwrap().rights.run;
        without += usize::from(!runs);
        assert_eq!(agent["prompt"].as_str().unwrap().contains("You have no shell"), !runs, "{name}");
    }
    assert!(without > 0);
    let planner = crew.steps().into_iter().find(|step| step.id == "plan").unwrap().profile;
    let said = room.of_step("Plan").contains("It has no shell. Give it the history");
    assert_eq!(said, planner != LEAD && !crew.profile(&planner).unwrap().rights.run);
}

#[test]
fn the_text_of_the_app_names_only_the_tools_that_the_conversation_has() {
    let mut room = Room::new(Scenario::new().turn(gives("Plan", plan())).turn(Plays::on("Hello").say("Hello.")));
    let names = ["name_thread", "propose_rule", "report_turn", "finish_step", "read_team"];
    let mut read = 0;
    let mut told = |room: &Room| {
        let starts = room.app.claude.starts();
        let last = starts.last().unwrap().clone();
        let text = last.iter().find(|flag| flag.contains("You run in a desktop app")).unwrap().clone();
        let tools: Vec<String> = room
            .app
            .claude
            .tools()
            .iter()
            .skip(read)
            .filter_map(|tool| tool["name"].as_str().map(String::from))
            .collect();
        read += tools.len();
        for name in names {
            let has = tools.iter().any(|tool| tool.ends_with(name));
            assert_eq!(text.contains(&format!("`{name}`")), has, "{name} in {tools:?}\n{text}");
        }
    };
    room.start(&["plan"], "");
    room.wait("plan", StepState::Asks);
    told(&room);
    let thread = room.window.thread(&room.workspace, Vec::new());
    room.say(&thread, "Hello");
    told(&room);
}
