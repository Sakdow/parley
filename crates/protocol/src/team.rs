use crate::*;
use serde::{Deserialize, Serialize};

/// A message between the agents of a thread, or between them and the user. The agents read the posts for them in the
/// replies of their team tools.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Post {
    pub id: PostId,
    pub thread: ThreadId,
    pub from: Member,
    /// The name of the subagent that writes it. The post keeps it after the agent ends.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub author: String,
    /// `None` is the whole team.
    pub to: Option<Member>,
    pub kind: PostKind,
    pub text: String,
    /// The question that it answers.
    pub answers: Option<PostId>,
    pub at: Timestamp,
    /// The agents that got it in a reply, by the call that starts them. `None` is the main conversation.
    #[serde(default)]
    pub read_by: Vec<Option<String>>,
}

/// Who writes or gets a post.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Member {
    You,
    /// The main conversation.
    Claude,
    /// A subagent, by the call that starts it.
    Agent(String),
}

impl Member {
    /// The call of a subagent, `None` for the main conversation. The user reads no reply of a tool.
    pub fn reader(&self) -> Option<Option<&str>> {
        match self {
            Self::You => None,
            Self::Claude => Some(None),
            Self::Agent(call) => Some(Some(call)),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PostKind {
    /// Where an agent is.
    Report,
    Fact,
    Question,
    Answer,
    /// Work that an agent gives to another.
    Task,
    /// What an agent found, at its end.
    Done,
}

impl Post {
    /// The post goes to `member`, and it did not get it yet.
    pub fn is_new_for(&self, member: &Member) -> bool {
        let Some(reader) = member.reader() else { return false };
        let to_member = self.to.as_ref().is_none_or(|to| to == member);
        let read = self.read_by.iter().any(|by| by.as_deref() == reader);
        to_member && self.from != *member && !read && self.kind != PostKind::Report
    }

    /// A question to the user that has no answer yet.
    pub fn asks_you(&self, posts: &[&Post]) -> bool {
        self.kind == PostKind::Question
            && self.to == Some(Member::You)
            && !posts.iter().any(|post| post.answers.as_ref() == Some(&self.id))
    }
}
