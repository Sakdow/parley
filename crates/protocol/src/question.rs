//! The questions of Claude with their answers, and what a new answer to an old question costs.

use crate::{replica::Replica, *};
use serde::{Deserialize, Serialize};

/// The end of a label, when Claude says which choice it would take.
const RECOMMENDED: &str = "(recommended)";

/// The answered questions of a workspace, the last answer first.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct QuestionPage {
    pub questions: Vec<Decision>,
    /// The engine has older ones.
    pub more: bool,
}

/// What Claude does when the user changes an answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangeCost {
    /// It reads the new answer in the conversation.
    Message,
    /// The work goes back to the step that asked, then does `again` steps again.
    Step { name: String, again: usize },
}

impl Choice {
    /// The label without the mark of Claude, and whether Claude would take this choice.
    pub fn shown(&self) -> (&str, bool) {
        let label = self.label.trim();
        let start = label.len().saturating_sub(RECOMMENDED.len());
        match label.get(start..) {
            Some(end) if end.eq_ignore_ascii_case(RECOMMENDED) => (label[..start].trim_end(), true),
            _ => (label, false),
        }
    }
}

impl Decision {
    /// The text and the choices, if it is a question of Claude and not another kind of decision.
    pub fn question(&self) -> Option<(&str, &[Choice], bool)> {
        match &self.kind {
            DecisionKind::Question { text, choices, many } => Some((text, choices, *many)),
            _ => None,
        }
    }

    /// The answer that the user sees: the new one, even before Claude has it.
    pub fn shown_answer(&self) -> Option<&Answer> {
        self.next.as_ref().map(|next| &next.answer).or(self.answer.as_ref())
    }

    /// An answer as Claude reads it: the labels, then what the user wrote. Empty when the user gave none.
    pub fn words(&self, answer: &Answer) -> String {
        let (Some((_, choices, _)), Answer::Choose { picked, text }) = (self.question(), answer) else {
            return String::new();
        };
        let labels = picked.iter().filter_map(|at| choices.get(*at as usize)).map(|choice| choice.label.as_str());
        let words: Vec<&str> = labels.chain(text.as_deref().map(str::trim)).filter(|words| !words.is_empty()).collect();
        words.join(", ")
    }

    /// Whether the question, its answer or `place` holds each of the words, which are in lowercase.
    pub fn holds(&self, words: &[String], place: &str) -> bool {
        let Some((text, choices, _)) = self.question() else { return false };
        let answer = self.shown_answer().map(|answer| self.words(answer)).unwrap_or_default();
        let details = choices.iter().map(|choice| choice.detail.as_str());
        let all = [text, &answer, place].into_iter().chain(details).collect::<Vec<_>>().join("\n").to_lowercase();
        words.iter().all(|word| all.contains(word))
    }
}

/// The words of a search, ready for [`Decision::holds`].
pub fn search_words(text: &str) -> Vec<String> {
    text.to_lowercase().split_whitespace().map(String::from).collect()
}

impl Post {
    /// The question of a subagent to the user, in the form of a question of Claude. Both have the same id.
    pub fn as_question(&self, thread: &Thread) -> Decision {
        Decision {
            id: self.id.as_str().into(),
            workspace: thread.workspace.clone(),
            thread: Some(thread.id.clone()),
            turn: None,
            kind: DecisionKind::Question { text: self.text.clone(), choices: Vec::new(), many: false },
            created_at: self.at,
            answer: None,
            answered_at: None,
            expired: false,
            before: Vec::new(),
            next: None,
        }
    }
}

impl Work {
    /// The steps that ran after this one, so that must run again if it does.
    pub fn done_after(&self, key: &str) -> usize {
        let after = self.steps.iter().skip_while(|step| step.key != key).skip(1);
        after.filter(|step| step.state != StepState::Waiting).count()
    }
}

impl Replica {
    /// The work whose conversation is this thread.
    pub fn work_of(&self, thread: &ThreadId) -> Option<&Work> {
        self.works.get(self.threads.get(thread)?.work.as_ref()?)
    }

    /// The questions of the subagents that wait for the user.
    pub fn agent_questions(&self) -> impl Iterator<Item = Decision> {
        self.threads.values().flat_map(|thread| thread.asks.iter().map(|post| post.as_question(thread)))
    }

    /// The post of the subagent that asks this question. `None` for a question of Claude.
    pub fn asked_by_agent(&self, question: &Decision) -> Option<&Post> {
        let asks = &self.threads.get(question.thread.as_ref()?)?.asks;
        asks.iter().find(|post| post.id.as_str() == question.id.as_str())
    }

    pub fn change_cost(&self, decision: &Decision) -> ChangeCost {
        let work = decision.thread.as_ref().and_then(|thread| self.work_of(thread));
        let step = work.and_then(|work| Some((work, work.step_of(decision.turn.as_ref()?)?)));
        step.map_or(ChangeCost::Message, |(work, step)| ChangeCost::Step {
            name: step.model.name.clone(),
            again: work.done_after(&step.key),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures;

    fn choice(label: &str) -> Choice {
        Choice { label: label.into(), detail: String::new() }
    }

    fn question(answer: Answer) -> Decision {
        let kind = DecisionKind::Question {
            text: "Which cache?".into(),
            choices: vec![choice("Memory (Recommended)"), choice("Disk")],
            many: false,
        };
        Decision { kind, answer: Some(answer), ..fixtures::decision("d", &fixtures::thread("a")) }
    }

    #[test]
    fn a_choice_that_claude_would_take_shows_without_its_mark() {
        assert_eq!(choice("Memory (Recommended)").shown(), ("Memory", true));
        assert_eq!(choice("Disque dur très gros").shown(), ("Disque dur très gros", false));
        assert_eq!(choice("é").shown(), ("é", false));
    }

    #[test]
    fn a_search_reads_the_question_and_the_answer() {
        let decision = question(Answer::Choose { picked: vec![1], text: Some("on the fast one".into()) });
        assert_eq!(decision.words(decision.answer.as_ref().unwrap()), "Disk, on the fast one");
        assert!(decision.holds(&search_words("CACHE fast"), ""));
        assert!(decision.holds(&search_words("disk invoices"), "Invoices are late"));
        assert!(!decision.holds(&search_words("memory"), ""), "it is a choice that the user did not take");
    }

    #[test]
    fn a_question_of_a_subagent_reads_like_one_of_claude() {
        let post = Post {
            id: "post".into(),
            thread: "a".into(),
            from: Member::Agent("call".into()),
            author: "Tester".into(),
            to: Some(Member::You),
            kind: PostKind::Question,
            text: "Which phones?".into(),
            answers: None,
            at: Timestamp(4),
            read_by: Vec::new(),
        };
        let mut replica = Replica::default();
        replica.apply(Change::Thread(Thread { asks: vec![post.clone()], ..fixtures::thread("a") }));
        let asked: Vec<_> = replica.agent_questions().collect();
        assert_eq!((asked.len(), asked[0].is_open()), (1, true));
        assert_eq!(asked[0].question().map(|(text, choices, _)| (text, choices.len())), Some(("Which phones?", 0)));
        assert_eq!(replica.asked_by_agent(&asked[0]), Some(&post));
        assert_eq!(replica.asked_by_agent(&fixtures::decision("d", &fixtures::thread("a"))), None);
    }

    #[test]
    fn a_new_answer_goes_back_to_the_step_that_asked() {
        let thread = Thread { work: Some("w".into()), ..fixtures::thread("a") };
        let mut replica = Replica::default();
        replica.apply(Change::Thread(thread.clone()));
        let steps = vec![
            fixtures::work_step("plan", StepState::Done),
            fixtures::work_step("code", StepState::Done),
            fixtures::work_step("tests", StepState::Running),
            fixtures::work_step("pr", StepState::Waiting),
        ];
        let work = Work { steps, ..fixtures::work("w", &thread, &fixtures::ticket("t")) };
        replica.apply(Change::Work(Box::new(work.clone())));
        let asked = Decision { turn: Some("turn-plan".into()), ..question(Answer::Dismiss) };
        assert_eq!(replica.change_cost(&asked), ChangeCost::Step { name: "PLAN".into(), again: 2 });
        let elsewhere = Decision { turn: Some("turn-chat".into()), ..asked.clone() };
        assert_eq!(replica.change_cost(&elsewhere), ChangeCost::Message);
        replica.apply(Change::Work(Box::new(Work { ended_at: Some(Timestamp(1)), ..work })));
        let cost = replica.change_cost(&asked);
        assert_eq!(cost, ChangeCost::Step { name: "PLAN".into(), again: 2 }, "a work that ended starts again");
    }
}
