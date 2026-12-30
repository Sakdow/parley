//! The line of the thread that sums up the agents of a turn. The page Agents has the other parts.

use ui::prelude::*;

pub fn team() -> impl IntoElement {
    TeamRow::new("team-row", "3 agents", "2 working, 1 done")
        .faces(
            [(FaceShape::Reader, true), (FaceShape::Tester, true), (FaceShape::Reviewer, false)]
                .map(|(shape, awake)| AgentFace::new(shape, None).awake(awake)),
        )
        .running(true)
        .on_click(|_, _, _| {})
}
