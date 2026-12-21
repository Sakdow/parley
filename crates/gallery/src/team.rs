//! The parts of a team: the line of the thread, the agents, the top of one agent and the posts.

use ui::prelude::*;

pub fn team(cx: &App) -> impl IntoElement {
    div()
        .col()
        .gap(px(4.))
        .child(
            TeamRow::new("team-row", "3 agents", "2 working, 1 done")
                .names(["Map the code", "Bench it", "Fix it"])
                .running(true)
                .on_click(|_, _, _| {}),
        )
        .child(
            AgentRow::new("agent-row", "Map the code", AgentState::Done)
                .kind(Some("Explore"))
                .headline("Found it: load_text reads all the lines before the first frame.")
                .meta("22 steps, 1m 12s")
                .on_click(|_, _, _| {}),
        )
        .child(
            AgentRow::new("agent-working", "Bench it", AgentState::Working)
                .headline("I run the bench at 1k, 10k and 40k lines.")
                .meta("3 steps")
                .on_click(|_, _, _| {}),
        )
        .child(AgentTitle::new("Bench it", "1.9 s at 40k lines, 40 ms at 1k.", "Done, 4 steps, 2m 5s"))
        .child(quote("Measure the first frame at 1k, 10k and 40k lines.", None, cx))
        .child(post_feed([
            PostRow::new("gallery-fact", "Map it", "Fact", "The reader loads the whole file.").at("14:12").answers(
                vec![PostRow::new("gallery-answer", "Fix it", "Answer", "Two callers need every line.").at("14:13")],
            ),
            PostRow::new("gallery-ask", "Fix it", "Question", "Load the file in parts?")
                .to(Some("You"))
                .at("14:14")
                .asks(true)
                .child(Button::new("gallery-reply", "Reply").small()),
        ]))
}
