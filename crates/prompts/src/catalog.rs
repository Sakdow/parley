//! The original texts, with the title and the description that the settings page shows.

use protocol::PromptGroup;

pub struct Original {
    pub key: &'static str,
    pub group: PromptGroup,
    pub title: &'static str,
    pub about: &'static str,
    pub values: &'static [Value],
    pub text: &'static str,
}

pub struct Value {
    pub name: &'static str,
    pub about: &'static str,
    /// Without it, the text asks for something and does not say what.
    pub needed: bool,
}

const fn value(name: &'static str, about: &'static str) -> Value {
    Value { name, about, needed: false }
}

const fn needed(name: &'static str, about: &'static str) -> Value {
    Value { name, about, needed: true }
}

macro_rules! originals {
    ($($name:ident $key:literal $group:ident $title:literal $about:literal [$($value:expr),* $(,)?])*) => {
        $(pub static $name: Original = Original {
            key: $key,
            group: PromptGroup::$group,
            title: $title,
            about: $about,
            values: &[$($value),*],
            text: include_str!(concat!("../texts/", $key, ".md")),
        };)*

        /// In the order of the settings page.
        pub static ALL: &[&Original] = &[$(&$name),*];
    };
}

originals! {
    SYSTEM "system" Threads
    "Thread instructions"
    "Added to the Claude Code system prompt when a thread starts."
    [
        value("config", "Folder of the settings and prompts"),
        value("name_thread", "Present if Claude names the thread"),
        value("propose_rule", "Present if Claude can propose a rule"),
        value("report_turn", "Present if Claude reports each turn"),
        value("finish_step", "Present in the work on a ticket"),
        value("team", "Present if Claude and its agents have the team"),
    ]

    MESSAGE "message" Threads
    "Your message"
    "What Claude gets when you send a message."
    [
        needed("text", "Your message"),
        value("skills", "Skills you picked after the first. The first one starts the message as its command"),
        value("attached", "Attached files and lines"),
    ]

    POST "post" Threads
    "Post to the agents"
    "Sent when you post to the agents and none of them reads it."
    [
        needed("text", "Your post"),
        value("to", "Agent that ended, which the post goes to"),
        value("all", "Present if the post goes to all the agents"),
        value("question", "Question that the post answers"),
    ]

    REFUSED "refused" Threads
    "Refused call"
    "What Claude gets when you refuse a call or a plan."
    [value("reason", "What you write. Absent if you write nothing")]

    UNANSWERED "unanswered" Threads
    "Message without an answer"
    "Sent between two steps when you write during the work and Claude goes on without an answer."
    []

    ANSWER_CHANGED "answer_changed" Threads
    "Changed answer"
    "Sent when you change your answer to an old question of Claude."
    [
        needed("question", "Question"),
        value("before", "Your old answer. Absent if you gave none"),
        needed("after", "Your new answer"),
    ]

    NOTE "note" Threads
    "Changes between messages"
    "Sent before your message when a review joins or leaves the thread, when you restore files or blocks, or in a copy of a thread."
    [
        value("joined", "PR that joins the thread"),
        value("detached", "PR that leaves the thread"),
        value("restored", "Number of restored files"),
        value("blocks", "Reverted blocks, with their file and line"),
        value("unseen", "Files that changed in messages you took out"),
        value("unread", "PR whose comments the app could not read"),
        value("copy", "Present in the first message of a copy"),
        value("copied_review", "PR of the review that the thread copies"),
        value("copied_ticket", "Ticket of the work that the thread copies"),
    ]

    RECAP "recap" Threads
    "Resume without history"
    "Sent before your message when Claude Code lost the conversation, for example after the repo moved."
    [
        needed("turns", "Last turns of the thread"),
        value("cut", "Present if earlier turns are not there"),
    ]

    TURN_REPORT "turn_report" Threads
    "Ask for the turn report"
    "Sent when Claude ends a turn that changed files and did not call `report_turn`."
    []

    SUMMARIZE "summarize" Threads
    "Summarize a long thread"
    "Sent when you start fresh."
    []

    FRESH "fresh" Threads
    "Resume from a summary"
    "First message of the new thread."
    [needed("summary", "Summary of the old thread")]

    PULL "pull" Review
    "What Claude knows of a PR"
    "The whole PR, in each pass, in the first question about it and in the answer of `read_review`."
    [
        needed("pull_request", "Facts, people, title and description"),
        needed("checks", "Each check, with its log"),
        needed("files", "Changed files, in the order of the diff"),
        needed("talks", "Comments and reviews on the PR"),
        needed("unread", "Parts that the app could not read, and why"),
        value("silent", "Present if nobody wrote on the PR"),
        value("pull", "Repo and number"),
        value("commits", "Commits, with their messages"),
        value("tickets", "Tickets that the PR names, with their comments"),
        value("base", "Base commit"),
        value("head", "PR commit"),
        value("before", "Commit that Claude read before, if it is another one"),
        value("git", "Start of a Git command that reads the commits. Empty without a clone"),
        value("intent", "What must hold, in your words"),
        value("focus", "What Claude looks at first"),
        value("here", "Present if the current folder has the files"),
        value("clone", "Clone that has the commits, if it is another folder"),
        value("patch", "File with the whole diff, if no clone is on the disk"),
        value("submodules", "Submodules, with their commit and the way to read them"),
        value("map", "Modules, imports and removed names"),
        value("points", "Points of the earlier passes"),
    ]

    REVIEW "review" Review
    "Start review"
    "Sent at the start of each pass of a review."
    [
        needed("about", "What Claude knows of a PR, from the text above"),
        value("pull_request", "Facts, people, title and description"),
        value("files", "Changed files, in the order of the diff"),
        value("pull", "Repo and number"),
        value("checks", "State of the checks"),
        value("base", "Base commit"),
        value("head", "PR commit"),
        value("intent", "What must hold, in your words"),
        value("focus", "What Claude looks at first"),
        value("map", "Modules, imports and removed names"),
        value("talks", "Comments and reviews on the PR"),
        value("points", "Points of the earlier passes"),
        value("since", "Parts that changed since the last pass"),
        value("repos", "Other repos to read"),
        value("copy", "Throwaway copy where Claude runs code"),
        value("short", "Present if “Short messages” is on"),
        value("language", "Language of the messages"),
    ]

    REVIEW_TALK "review_talk" Review
    "Question about a PR"
    "Sent before your message in the conversation of a review: the whole PR the first time, then what changed."
    [
        needed("about", "What Claude knows of a PR. Empty if the conversation has it"),
        needed("before", "Commit that Claude read before, if it is another one"),
        needed("into", "Target branch, if it changed"),
        needed("facts", "Facts and people, if they changed"),
        needed("words", "Title and description, if they changed"),
        needed("checks", "Checks, if they changed"),
        needed("talks", "Comments and reviews that are new or changed"),
        value("gone", "Number of discussions that are gone"),
        needed("points", "Points that you wrote, changed, sent or discarded"),
        value("deleted", "Points that are gone"),
        needed("unread", "Parts that the app could not read, and why"),
        value("changed", "Present if something changed"),
        value("back", "Present if the app can read all the parts again"),
        value("tickets", "Tickets of the PR that changed"),
        value("base", "Base commit"),
        value("head", "PR commit"),
        value("pull", "Repo and number"),
        value("git", "Start of a Git command that reads the commits. Empty without a clone"),
        value("patch", "File with the whole diff, if no clone is on the disk"),
        value("here", "Present if the current folder has the files"),
    ]

    PLACE "place" Review
    "Where the code of a PR is"
    "In the messages that ask to correct a PR."
    [
        needed("path", "Folder with the code. Empty if the conversation has none"),
        needed("folder", "Branch or commit of this folder"),
        needed("has", "Present if the folder has the last commit of the PR"),
        value("why", "Why the app could not get this commit"),
        value("own", "Present if the PR branch cannot be the main branch of your clone"),
        value("apart", "Present if the folder is not on the PR branch"),
        value("pull", "Repo and number"),
        value("branch", "PR branch"),
        value("base", "Base commit"),
        value("head", "PR commit"),
    ]

    FIX "fix" Review
    "Fix a review message"
    "Sent by the Fix button."
    [
        needed("message", "Review message"),
        needed("folder", "Where the code of the PR is, from the text above"),
        value("pull", "Repo and number"),
        value("branch", "PR branch"),
        value("place", "File and line"),
        value("line", "Text of the line"),
        value("proof", "Line that the review read, and how sure it is"),
        value("kind", "Message type"),
        value("question", "Present if the message is a question"),
    ]

    SHORTEN "shorten" Review
    "Shorten a review message"
    "Sent by the Shorten button."
    [needed("message", "Review message")]

    TREAT "treat" Review
    "Finish my PR"
    "First message of a thread opened from your own PR."
    [
        needed("pull_request", "Title, author, branches and description"),
        needed("checks", "Checks and the log of each one that failed"),
        value("remarks", "Comments that wait for an answer"),
        value("open", "Comments that are still open and where you wrote last"),
        value("resolved", "Lines with the mark “resolved” where someone else wrote last"),
        value("ask", "Present if you asked to finish the PR. Without it, the text only says where the PR is"),
        value("pull", "Repo and number"),
        value("branch", "PR branch"),
        value("base", "Target branch"),
        value("conflict", "Present if the PR has a conflict"),
    ]

    WORK "work" Work
    "What Claude knows of a ticket"
    "The whole ticket and the work on it, in the first message of the work and in the answer of `read_ticket`. Also sent when the ticket changed."
    [
        needed("ticket", "The ticket: fields, description, comments and files"),
        needed("note", "What you said at the start"),
        needed("answers", "Your answers to the questions of Claude"),
        needed("said", "What you wrote in the conversation, by step. Only for `read_ticket`"),
        needed("steps", "Result of each step"),
        needed("pulls", "PRs of the ticket, with their words"),
        needed("unread", "Parts that the app could not read, and why"),
        value("folders", "Folder of each repo, and the commit where the work starts"),
        value("key", "Ticket key"),
        value("again", "Present if Claude read the ticket before and something is new"),
        value("failed", "Present if the app could not read the ticket again"),
        value("moved", "New status, priority or person, and who changed it"),
        value("over", "Present if the ticket is closed or not yours any more, and Claude read it before"),
        value("changed", "Names of the parts that someone changed"),
        value("came", "Names of the parts that the app can read for the first time"),
        value("old", "Names of the parts that the app cannot read any more"),
        value("comments", "Comments that are new or different"),
    ]

    TICKET "ticket" Work
    "Another ticket"
    "The answer of `read_ticket` for the parent, a child or a linked ticket."
    [
        needed("ticket", "The ticket: fields, description, comments and files"),
        needed("unread", "Parts that the app could not read, and why"),
        value("key", "Ticket key"),
        value("work", "Set in a conversation that works on another ticket"),
    ]

    STEP "step" Work
    "Start a step"
    "Sent at the start of each step of the work on a ticket."
    [
        needed("task", "What the step does"),
        value("name", "Step name"),
        needed("key", "Name of the step for `finish_step`"),
        value("ticket", "Ticket key"),
        value("note", "What you add"),
        value("wrong", "Problems that a later step found"),
        value("agent", "Agent that does it. Empty if Claude does it"),
        value("no_shell", "Present if this agent cannot run commands"),
        value("workers", "Number of agents, if you chose it"),
        value("many", "Present if Claude chooses the number of agents"),
        value("again", "Present if the step ran before"),
        value("steps", "Steps that Claude can choose. Only for the step that chooses"),
        value("open", "Open PRs of the work, with their words"),
        value("ships", "Present if the step opens PRs"),
    ]

    STEP_END "step_end" Work
    "Ask for the result of a step"
    "Sent when Claude ends a turn and did not call `finish_step`."
    [needed("key", "Name of the step")]

    STEP_TALK "step_talk" Work
    "Talk about an earlier step"
    "Sent when you write on the page of a step that ended."
    [
        needed("text", "Your message"),
        value("name", "Step name"),
        needed("key", "Name of the step for `finish_step`"),
    ]

    WORKER "worker" Work
    "What an agent of a work knows"
    "The prompt of a profile, then how its agent reads the ticket. It is the start of each agent of a work."
    [
        needed("prompt", "The prompt of the profile"),
        value("key", "Ticket key"),
        value("run", "Present if the agent can run commands"),
    ]

    STEP_PLAN "step_plan" Work
    "Step: plan"
    "What the step does, if you do not change it in Agents."
    []

    STEP_CODE "step_code" Work
    "Step: code"
    "What the step does, if you do not change it in Agents."
    []

    STEP_TESTS "step_tests" Work
    "Step: tests"
    "What the step does, if you do not change it in Agents."
    []

    STEP_REVIEW "step_review" Work
    "Step: review"
    "What the step does, if you do not change it in Agents."
    []

    STEP_PR "step_pr" Work
    "Step: PR"
    "What the step does, if you do not change it in Agents."
    []

    STEP_RESEARCH "step_research" Work
    "Step: research"
    "What the step does, if you do not change it in Agents."
    []

    STEP_SPEC "step_spec" Work
    "Step: spec"
    "What the step does, if you do not change it in Agents."
    []

    STEP_CHOOSE "step_choose" Work
    "Step: choose steps"
    "What the step does, if you do not change it in Agents."
    []

    PROFILE_CLAUDE "profile_claude" Work
    "Agent: Claude"
    "Prompt of the agent, if you do not change it in Agents."
    []

    PROFILE_PLANNER "profile_planner" Work
    "Agent: Planner"
    "Prompt of the agent, if you do not change it in Agents."
    []

    PROFILE_WRITER "profile_writer" Work
    "Agent: Writer"
    "Prompt of the agent, if you do not change it in Agents."
    []

    PROFILE_TESTER "profile_tester" Work
    "Agent: Tester"
    "Prompt of the agent, if you do not change it in Agents."
    []

    PROFILE_REVIEWER "profile_reviewer" Work
    "Agent: Reviewer"
    "Prompt of the agent, if you do not change it in Agents."
    []

    PROFILE_READER "profile_reader" Work
    "Agent: Reader"
    "Prompt of the agent, if you do not change it in Agents."
    []

    BRANCH "branch" Delivery
    "Branch name"
    "Used for a worktree, and to ship from the main branch."
    [
        needed("slug", "Thread title in lowercase, with an id"),
        value("repo", "Repo name"),
    ]

    COMMIT "commit" Delivery
    "Commit message"
    "Proposed in Ship. You can edit it before sending."
    [
        value("title", "Thread title"),
        value("done", "What Claude says it did"),
        value("repo", "Repo name"),
        value("branch", "Branch"),
    ]

    PULL_TITLE "pull_request_title" Delivery
    "PR title"
    "Proposed in Ship."
    [
        value("title", "Thread title"),
        value("repo", "Repo name"),
        value("branch", "Branch"),
    ]

    PULL_BODY "pull_request_body" Delivery
    "PR description"
    "Proposed in Ship."
    [
        value("done", "What Claude says it did"),
        value("not_done", "What is left to do"),
        value("title", "Thread title"),
        value("repo", "Repo name"),
        value("branch", "Branch"),
    ]

    SUBMODULE_COMMIT "submodule_commit" Delivery
    "Parent repo commit"
    "Used when shipping moves a submodule."
    [
        value("name", "Submodule name"),
        value("commit", "Start of the commit"),
    ]

    CHECKS "checks" Delivery
    "Fix CI"
    "Sent by Fix with Claude on a PR with failing CI."
    [
        needed("failed", "Failing checks, what the forge says and the URL of their log"),
        needed("folder", "Where the code of the PR is, from the text above"),
        value("pull", "Repo and number"),
        value("branch", "PR branch"),
    ]

    STUDY "study" Maintainer
    "Study an app error"
    "Sent to the session that watches the errors."
    [
        needed("report", "Error report"),
        value("crash", "Present if the app stopped"),
        value("memory", "Present if the app memory is not normal"),
        value("slow", "Present if the app made the user wait"),
    ]

    CURE "cure" Maintainer
    "Apply an app fix"
    "First message of the thread that fixes an error."
    [
        needed("change", "Accepted fix"),
        value("code", "Error code"),
        value("cause", "Cause"),
        value("test", "Test that shows the error"),
        value("diff", "Proposed diff"),
    ]
}

/// The text of the app for a key made from an id, such as `step_plan`.
pub fn original(key: &str) -> Option<&'static Original> {
    ALL.iter().find(|original| original.key == key).copied()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::template;

    #[test]
    fn each_original_uses_only_the_values_that_it_declares() {
        for original in ALL {
            let known: Vec<&str> = original.values.iter().map(|value| value.name).collect();
            let used =
                template::check(original.text, &known).unwrap_or_else(|problem| panic!("{}: {problem}", original.key));
            for value in original.values.iter().filter(|value| value.needed) {
                assert!(used.contains(&value.name), "{} does not use {}", original.key, value.name);
            }
            assert!(!original.text.contains(['—', ';']), "{}", original.key);
        }
    }

    #[test]
    fn each_key_is_the_name_of_one_file() {
        let mut keys: Vec<&str> = ALL.iter().map(|original| original.key).collect();
        keys.sort_unstable();
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/texts");
        let mut files: Vec<String> = std::fs::read_dir(folder)
            .unwrap()
            .map(|file| file.unwrap().path().file_stem().unwrap().to_string_lossy().into_owned())
            .collect();
        files.sort_unstable();
        assert_eq!(keys, files);
    }
}
