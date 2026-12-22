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
    [value("config", "Folder of the settings and prompts")]

    MESSAGE "message" Threads
    "Your message"
    "What Claude gets when you send a message."
    [
        needed("text", "Your message"),
        value("skills", "Skills you picked after the first. The first one starts the message as its command"),
        value("attached", "Attached files and lines"),
    ]

    POST "post" Threads
    "Swarm post"
    "Sent when you post in the swarm and no working agent reads it."
    [
        needed("text", "Your post"),
        value("to", "Agent that ended, which the post goes to"),
        value("all", "Present if the post goes to all the agents"),
        value("question", "Question that the post answers"),
    ]

    NOTE "note" Threads
    "Changes between messages"
    "Sent before your message when a review joins or leaves the thread, or when you restore files or blocks."
    [
        value("joined", "PR that joins the thread"),
        value("detached", "PR that leaves the thread"),
        value("restored", "Number of restored files"),
        value("blocks", "Reverted blocks, with their file and line"),
    ]

    RECAP "recap" Threads
    "Resume without history"
    "Sent before your message when Claude Code lost the conversation, for example after the repo moved."
    [needed("turns", "Last turns of the thread")]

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

    REVIEW "review" Review
    "Start review"
    "Sent at the start of each pass of a review."
    [
        needed("pull_request", "Title, author, branches and description"),
        needed("files", "Changed files, in the order of the diff"),
        value("pull", "Repo and number"),
        value("checks", "State of the checks"),
        value("base", "Base commit"),
        value("head", "PR commit"),
        value("intent", "What must hold, in your words"),
        value("focus", "What Claude looks at first"),
        value("map", "Modules, imports and removed names"),
        value("talks", "Comments and reviews on the PR"),
        value("points", "Points of the earlier passes"),
        value("repos", "Other repos to read"),
        value("copy", "Throwaway copy where Claude runs code"),
        value("short", "Present if “Short messages” is on"),
        value("language", "Language of the messages"),
    ]

    FIX "fix" Review
    "Fix a review message"
    "Sent by the Fix button."
    [
        needed("message", "Review message"),
        value("pull", "Repo and number"),
        value("branch", "PR branch"),
        value("place", "File and line"),
        value("line", "Text of the line"),
        value("proof", "Line that proves the message"),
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
        value("remarks", "Comments that wait for an answer"),
        value("pull", "Repo and number"),
        value("branch", "PR branch"),
        value("base", "Target branch"),
        value("conflict", "Present if the PR has a conflict"),
    ]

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
