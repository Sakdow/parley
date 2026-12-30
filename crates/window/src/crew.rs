//! The agents and the steps of the user, as a view shows them.

use crate::client::Ask as _;
use protocol::{Face, Profile, Sign as Mark, StepModel, WorkspaceId};
use ui::prelude::*;

/// The icon of a step.
pub fn sign(sign: Mark) -> Icon {
    match sign {
        Mark::Plan => Icon::Plan,
        Mark::Code => Icon::Code,
        Mark::Test => Icon::Test,
        Mark::Eye => Icon::Eye,
        Mark::Pull => Icon::Pull,
        Mark::Search => Icon::Search,
        Mark::Sheet => Icon::Sheet,
        Mark::Plug => Icon::Plug,
        Mark::Flag => Icon::Flag,
        Mark::Lock => Icon::Lock,
        Mark::Gauge => Icon::Gauge,
        Mark::Map => Icon::Diagram,
        Mark::Mail => Icon::Mail,
        Mark::Box => Icon::Crate,
        Mark::Link => Icon::Link,
        Mark::Lamp => Icon::Lamp,
    }
}

pub fn shape(face: Face) -> FaceShape {
    match face {
        Face::Lead => FaceShape::Lead,
        Face::Planner => FaceShape::Planner,
        Face::Writer => FaceShape::Writer,
        Face::Tester => FaceShape::Tester,
        Face::Reviewer => FaceShape::Reviewer,
        Face::Reader => FaceShape::Reader,
        Face::Ghost => FaceShape::Ghost,
        Face::Star => FaceShape::Star,
        Face::Box => FaceShape::Box,
    }
}

pub fn face(profile: &Profile) -> AgentFace {
    AgentFace::new(shape(profile.face), profile.hue.map(usize::from))
}

/// The profile of a step. One that the user deleted keeps its id for a name.
pub fn profile(id: &str, cx: &App) -> Profile {
    let known = cx.replica().settings.crew.profile(id);
    known.unwrap_or_else(|| Profile { id: id.into(), name: id.into(), ..Profile::default() })
}

/// The profile that does a step. The writer takes the steps of a profile that is gone. Without a workspace, a profile of
/// any of them counts.
pub fn doer(step: &StepModel, workspace: Option<&WorkspaceId>, cx: &App) -> Profile {
    let crew = &cx.replica().settings.crew;
    let named = workspace.is_none().then(|| crew.profile(&step.profile)).flatten();
    named.unwrap_or_else(|| crew.doer(step, workspace.unwrap_or(&WorkspaceId::from(""))))
}

pub fn name_of(id: &str, cx: &App) -> String {
    profile(id, cx).name
}
