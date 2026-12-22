//! The parts of a swarm: the line of the thread, the card with its agents, its tasks and its posts, and the top of
//! one agent.

use ui::prelude::*;

pub fn team(cx: &App) -> impl IntoElement {
    div()
        .col()
        .gap(px(16.))
        .child(
            TeamRow::new("team-row", "3 agents", "2 working, 1 done")
                .names(["Map the code", "Bench it", "Fix it"])
                .running(true)
                .on_click(|_, _, _| {}),
        )
        .child(agents(cx))
        .child(tasks())
        .child(posts(cx))
        .child(AgentTitle::new("Bench it", "1.9 s at 40k lines, 40 ms at 1k.", "Done, 4 steps, 2m 5s"))
        .child(quote("Measure the first frame at 1k, 10k and 40k lines.", None, cx))
}

fn switch(id: &'static str, picked: usize) -> Segmented {
    Segmented::new(id, picked).option("Agents").counted("Tasks", 5).counted("Posts", 9)
}

fn agents(cx: &App) -> SwarmCard {
    let timeline = agent_timeline(
        [
            ("10s".into(), "Builds the release binary".into()),
            ("41s".into(), "Runs the open bench at 1k, 10k and 40k lines".into()),
            ("1m 58s".into(), "1.9 s at 40k lines, 40 ms at 1k.".into()),
        ],
        [
            Button::new("gallery-open", "Open Bench it").small().quiet().into_any_element(),
            Button::new("gallery-write", "Write to Bench it").small().quiet().into_any_element(),
        ],
        cx,
    );
    SwarmCard::new("3 agents", "1 working, 1 asks you, 1 done")
        .working(true)
        .switch(switch("gallery-agents-view", 0))
        .row(
            AgentRow::new("agent-row", "Map the code", AgentState::Done)
                .kind(Some("Explore"))
                .headline("Found it: load_text reads all the lines before the first frame.")
                .meta("22 steps")
                .time("1m 12s")
                .on_click(|_, _, _| {}),
        )
        .row(
            AgentRow::new("agent-working", "Bench it", AgentState::Working)
                .headline("1.9 s at 40k lines, 40 ms at 1k.")
                .progress(Some((3, 5)))
                .time("2m 5s")
                .opened(Some(timeline))
                .on_click(|_, _, _| {}),
        )
        .label("Earlier, 1 agent")
        .row(
            AgentRow::new("agent-asks", "Fix it", AgentState::Working)
                .headline("Waits for your choice before it changes load_text.")
                .asks(true)
                .meta("9 steps")
                .time("1m 31s")
                .on_click(|_, _, _| {}),
        )
}

fn tasks() -> SwarmCard {
    let claude = [("Split the work".into(), PlanMark::Done), ("Merging the fixes".into(), PlanMark::Doing)];
    let bench = [
        ("Build the release binary".into(), PlanMark::Done),
        ("Running the bench".into(), PlanMark::Doing),
        ("Report the times".into(), PlanMark::Todo),
    ];
    SwarmCard::new("3 agents", "1 working, 2 done")
        .switch(switch("gallery-tasks-view", 1))
        .item(TaskGroup::new("gallery-claude-tasks", "Claude", "1 of 2", claude).claude(true))
        .item(TaskGroup::new("gallery-bench-tasks", "Bench it", "1 of 3", bench))
}

fn posts(cx: &App) -> SwarmCard {
    let hues = cx.colors().hues;
    let answer = PostRow::new("gallery-answer", "Fix it", "Answer", "Two callers need every line.")
        .hue(Some(hues.sage))
        .at("14:13");
    SwarmCard::new("3 agents", "1 working, 1 asks you, 1 done")
        .switch(switch("gallery-posts-view", 2))
        .item(
            PostRow::new("gallery-ask", "Fix it", "Question", "Load the file in parts?")
                .to(Some("You"))
                .at("14:14")
                .asks(true)
                .child(Button::new("gallery-reply", "Reply").small()),
        )
        .item(
            PostRow::new("gallery-task", "Tests", "Task", "a_big_file_opens_fast fails at 1.9 s.")
                .to(Some("Fix it"))
                .hue(Some(hues.violet))
                .at("14:13"),
        )
        .item(
            PostRow::new("gallery-fact", "Map it", "Fact", "The reader loads the whole file.")
                .hue(Some(hues.blue))
                .at("14:12")
                .answers(vec![answer]),
        )
}
