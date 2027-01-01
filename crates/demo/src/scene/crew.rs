//! The questions that Claude asked in the threads and in a review, with the answers of the user. Then the agents of a
//! work, with a profile, a step and a list of the user.

use super::{
    DAY, HOUR, MINUTE, ago,
    threads::{Script, repo, thread},
};
use crate::Demo;
use protocol::*;

struct Asked {
    id: &'static str,
    thread: &'static str,
    text: &'static str,
    choices: &'static [(&'static str, &'static str)],
    many: bool,
    /// Before now.
    asked: i64,
}

const WAITS: [Asked; 2] = [
    Asked {
        id: "ask_licence",
        thread: "th_readme",
        text: "Which licence does the README name?",
        choices: &[
            ("The one of the stack (Recommended)", "The node ships inside the stack, so one licence covers both."),
            ("MIT", "The node has its own licence. The stack keeps its own."),
        ],
        many: false,
        asked: 3 * MINUTE,
    },
    Asked {
        id: "ask_screens",
        thread: "th_spec",
        text: "Which screens go in the first version?",
        choices: &[
            ("The list of the pages", "The user finds a page and opens it."),
            ("The search", "It needs the new index, which is not ready."),
            ("The settings", "One screen, for the token and the address."),
        ],
        many: true,
        asked: 26 * HOUR,
    },
];

/// The question, the choices that the user took, their own words, and when.
const ANSWERED: [(Asked, &[u32], &str, i64); 8] = [
    (
        Asked {
            id: "ask_parts",
            thread: "th_bug",
            text: "Does the search return the whole page, or the part that matches?",
            choices: &[
                ("The whole page (Recommended)", "The bot reads all of it. A long page costs more tokens."),
                ("The part and its neighbours", "Shorter, but a table can lose its title."),
                ("Only the part", "The bot answers with what it has now."),
            ],
            many: false,
            asked: 80 * MINUTE,
        },
        &[0],
        "",
        78 * MINUTE,
    ),
    (
        Asked {
            id: "ask_severity",
            thread: "th_review",
            text: "The lock has no timeout. Does it block the merge?",
            choices: &[
                ("It blocks", "A stopped import keeps the lock until a restart."),
                ("Only a remark", "The import runs one time each night."),
            ],
            many: false,
            asked: 3 * HOUR,
        },
        &[0],
        "",
        2 * HOUR,
    ),
    (
        Asked {
            id: "ask_order",
            thread: "th_upgrade",
            text: "In which order do the services restart?",
            choices: &[
                ("The database first", "The others wait for it and start with the new schema."),
                ("All together", "Two minutes less, with errors in the logs."),
            ],
            many: false,
            asked: 5 * HOUR,
        },
        &[0],
        "",
        5 * HOUR,
    ),
    (
        Asked {
            id: "ask_language",
            thread: "th_spec",
            text: "In which languages does the app start?",
            choices: &[("English", ""), ("French", ""), ("German", "The help pages are not translated.")],
            many: true,
            asked: 27 * HOUR,
        },
        &[0, 1],
        "",
        26 * HOUR,
    ),
    (
        Asked {
            id: "ask_offline",
            thread: "th_spec",
            text: "What does the app show without a network?",
            choices: &[
                ("The last pages", "It keeps the twenty last ones on the phone."),
                ("A message", "Nothing to store, and nothing to read."),
            ],
            many: false,
            asked: 28 * HOUR,
        },
        &[],
        "The last pages, and the list of the others in grey",
        28 * HOUR,
    ),
    (
        Asked {
            id: "ask_page_size",
            thread: "th_moved",
            text: "How many results does one page of the search hold?",
            choices: &[("20", "The limit of today."), ("50", "Fewer requests, and a slower first answer.")],
            many: false,
            asked: 2 * DAY + 3 * HOUR,
        },
        &[0],
        "",
        2 * DAY + 3 * HOUR,
    ),
    (
        Asked {
            id: "ask_retry",
            thread: "th_failed",
            text: "Do we try again when the copy of an answer fails?",
            choices: &[
                ("Three times (Recommended)", "With a longer wait each time."),
                ("Never", "The user sees the error at once."),
            ],
            many: false,
            asked: 2 * DAY + 5 * HOUR,
        },
        &[],
        "",
        2 * DAY + 5 * HOUR,
    ),
    (
        Asked {
            id: "ask_folder",
            thread: "th_plan",
            text: "Do the old paths still work after the move?",
            choices: &[
                ("Yes, for one release", "Each old path sends to the new one."),
                ("No", "All the callers change in the same PR."),
            ],
            many: false,
            asked: 6 * DAY,
        },
        &[1],
        "",
        6 * DAY,
    ),
];

pub fn fill(demo: &mut Demo) {
    for (asked, picked, text, at) in &ANSWERED {
        let own = Some(text.to_string()).filter(|text| !text.is_empty());
        let answer = if picked.is_empty() && own.is_none() {
            Answer::Dismiss
        } else {
            Answer::Choose { picked: picked.to_vec(), text: own }
        };
        let before = match asked.id {
            "ask_page_size" => {
                let first = Answer::Choose { picked: vec![1], text: None };
                vec![PastAnswer { answer: first, at: ago(at + 40 * MINUTE) }]
            }
            _ => Vec::new(),
        };
        demo.put(Change::Decision(Decision {
            answer: Some(answer),
            answered_at: Some(ago(*at)),
            before,
            ..decision(asked)
        }));
    }
}

/// Two questions that wait for the user.
pub fn asks(demo: &mut Demo) {
    WAITS.iter().for_each(|asked| demo.put(Change::Decision(decision(asked))));
}

/// A profile of the user, the step that it does, and the list that has this step.
pub(super) fn own(demo: &mut Demo) {
    let mut settings = demo.state.settings.clone();
    let rights = Rights { edit: true, run: true, ..Rights::default() };
    settings.crew.keep_profile(Profile {
        id: "qa-writer".into(),
        name: "QA writer".into(),
        face: Face::Ghost,
        hue: Some(2),
        does: "Writes the guide of the manual tests".into(),
        prompt: "You write for a person who does not read code. Each check has one action and one result to see. \
                 Never write a step that you did not try."
            .into(),
        rights,
        workspace: Some("ws_support".into()),
        ..Profile::default()
    });
    settings.crew.keep_step(StepModel {
        id: "qa-guide".into(),
        name: "QA guide".into(),
        sign: Sign::Flag,
        profile: "qa-writer".into(),
        prompt: "Read the change and the ticket. Write the checks that a person does by hand, in their order.".into(),
        ..StepModel::default()
    });
    let base = settings.crew.first_list();
    settings.crew.keep_list(StepList { id: "with-a-guide".into(), name: "With a QA guide".into(), ..base });
    if let Some(step) = settings.crew.step("qa-guide") {
        settings.crew.enlist("with-a-guide", &step);
    }
    demo.put(Change::Settings(settings.into()));
}

/// Four agents share a task, another thread waits for a command, and two agents ended in a third one.
pub fn at_work(demo: &mut Demo) {
    own(demo);
    done(demo);
    super::waits(demo);
    let offline = Thread {
        status: ThreadStatus::Working,
        activity: Activity::Thinking,
        launched: 3,
        agents: ["Keep the last pages", "Prove it without a network", "Write the guide of the checks"]
            .map(String::from)
            .into(),
        ..thread("th_offline", "Read the pages without a network", vec![repo("repo_pages")], MINUTE)
    };
    let (reader, writer, tester, qa) = ("call_reader", "call_writer", "call_tester", "call_qa");
    let agent = |call: &str| Member::Agent(call.into());
    let task = |text: &str| {
        format!(
            "{text}\n\nThe app shows an empty screen without a network. It must keep the twenty last pages. Do not change a file that another agent owns."
        )
    };
    Script::new(demo, offline)
        .ask(Origin::You, "The app must show the last pages without a network. Split the work.", 14 * MINUTE, None)
        .say("I start four agents. One finds what the app keeps today, one writes the code, one proves it, one writes the guide.")
        .agent(reader, "Find what the app keeps", "reader", &task("Find what the app keeps on the phone after a page closes."),
            Some("Nothing stays on the phone. `pages/open.ts` asks the server each time, line 42."))
        .agent(writer, "Keep the last pages", "writer", &task("Keep the twenty last pages on the phone, the newest first."), None)
        .agent(tester, "Prove it without a network", "tester", &task("Prove that a page opens without a network."), None)
        .agent(qa, "Write the guide of the checks", "qa-writer", &task("Write the checks that a person does on a phone."), None)
        .by(reader, ToolVerb::Search, "fetchPage", Some("6 matches"))
        .by(reader, ToolVerb::Read, "pages/open.ts", Some("118 lines"))
        .says(reader, "The app asks the server each time a page opens.")
        .by(writer, ToolVerb::Read, "pages/open.ts", Some("118 lines"))
        .by(writer, ToolVerb::Read, "pages/store.ts", Some("74 lines"))
        .by(writer, ToolVerb::Search, "openDatabase", Some("2 matches"))
        .says(writer, "The app has a store for the drafts. The pages can use the same one, with a limit of twenty.")
        .by(writer, ToolVerb::Edit, "pages/store.ts", Some("+38 -4"))
        .by(tester, ToolVerb::Write, "pages/offline.test.ts", Some("52 lines"))
        .says(tester, "The test cuts the network, then opens a page that was read before.")
        .by(tester, ToolVerb::Run, "npm test -- offline", None)
        .by(qa, ToolVerb::Read, "docs/checks.md", Some("61 lines"))
        .post(agent(reader), None, PostKind::Fact, "Only the drafts stay on the phone. The pages do not.", None)
        .post(agent(tester), Some(agent(writer)), PostKind::Question, "Does a page with a picture count as one page?", None)
        .post(agent(writer), Some(agent(tester)), PostKind::Answer, "Yes. The picture goes with its page.", Some(1))
        .says(writer, "Now the page opens from the store first, then the server sends the new version.")
        .by(writer, ToolVerb::Edit, "pages/open.ts", None)
        .post(agent(qa), Some(Member::You), PostKind::Question, "Which phones must the guide name?", None);
}

/// Two agents that ended this morning.
fn done(demo: &mut Demo) {
    let index = thread("th_index", "A smaller search index", vec![repo("repo_pages")], 3 * HOUR);
    Script::new(demo, index)
        .ask(Origin::You, "The index takes 2 GB. Make it smaller.", 4 * HOUR, Some(3 * HOUR))
        .say("One agent measures the index, one reads the change.")
        .agent(
            "call_measure",
            "Measure the index",
            "reader",
            "Say which fields take the most place in the index.",
            Some("The text of the old versions takes 1.4 GB."),
        )
        .agent(
            "call_check",
            "Read the change",
            "reviewer",
            "Read the change. Say only what blocks it.",
            Some("Nothing blocks the change."),
        )
        .by("call_measure", ToolVerb::Run, "npm run index:sizes", Some("14 fields"))
        .by("call_check", ToolVerb::Read, "search/index.ts", Some("203 lines"))
        .say("The index has 600 MB now. The old versions left it.");
}

fn decision(asked: &Asked) -> Decision {
    let choices = asked.choices.iter();
    Decision {
        id: asked.id.into(),
        workspace: "ws_support".into(),
        thread: Some(asked.thread.into()),
        turn: None,
        kind: DecisionKind::Question {
            text: asked.text.into(),
            choices: choices
                .map(|(label, detail)| Choice { label: (*label).into(), detail: (*detail).into() })
                .collect(),
            many: asked.many,
        },
        created_at: ago(asked.asked),
        answer: None,
        answered_at: None,
        expired: false,
        before: Vec::new(),
        next: None,
    }
}
