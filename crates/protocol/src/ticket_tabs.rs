//! What the page Tickets shows: a tab for the tickets of the user, one for each team that the user follows, and one for
//! the other tickets of the projects.

use crate::{replica::Replica, *};
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;

/// A board of the tracker, as a search gives it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackerBoard {
    pub id: u64,
    pub name: String,
    /// The project that holds it. It can be empty.
    pub place: String,
    /// False for a board that never has a sprint, such as a Kanban board.
    pub has_sprints: bool,
}

/// What the tracker answered when the engine asked for the tickets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackerRead {
    pub at: Timestamp,
    /// How many tickets it gave.
    pub tickets: u32,
    pub refusal: Option<Refusal>,
}

/// What the tracker says about a team that the user follows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamRead {
    pub team: u64,
    /// The open ones first, then the next ones.
    pub sprints: Vec<Sprint>,
    pub has_sprints: bool,
    pub refusal: Option<Refusal>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TeamState<'a> {
    /// The tracker did not answer yet.
    Unread,
    Refused(&'a Refusal),
    /// The board never has a sprint.
    NoSprints,
    /// Between two sprints, the open one is missing.
    Sprints(&'a [Sprint]),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum TicketTab {
    #[default]
    Mine,
    /// A followed team, by its board.
    Team(u64),
    /// The tickets that are neither the user's nor in a sprint of a followed team.
    Others,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum TicketFilter {
    #[default]
    All,
    Yours,
    Unassigned,
}

impl TicketFilter {
    pub const ALL: [Self; 3] = [Self::All, Self::Yours, Self::Unassigned];

    pub fn keeps(self, ticket: &Ticket) -> bool {
        match self {
            Self::All => true,
            Self::Yours => ticket.mine,
            Self::Unassigned => ticket.assignee.is_none(),
        }
    }
}

/// The tickets under one title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TicketGroup {
    /// Without a team, the sprint is of a team that the user does not follow.
    Sprint {
        team: Option<TrackerTeam>,
        sprint: Sprint,
    },
    NoSprint,
    Todo,
    Doing,
    FreeNow,
    FreeNext,
    FreeLater,
    Taken,
    Finished,
    /// What a search gives, from all the tabs.
    Found,
}

pub type TicketGroups<'a> = Vec<(TicketGroup, Vec<&'a Ticket>)>;

/// The tickets of a sprint, by what is left to do.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SprintTally {
    pub finished: usize,
    pub doing: usize,
    pub todo: usize,
}

/// The stage of a ticket for the user, from what is over to what did not start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TicketStep {
    Finished,
    Doing,
    Todo,
}

impl Sprint {
    /// A name alone names the sprint when the tracker gives no id.
    pub fn is(&self, other: &Self) -> bool {
        match (self.id, other.id) {
            (Some(id), Some(other)) => id == other,
            _ => self.name == other.name,
        }
    }
}

/// The ones that started come first, then the last that moved.
fn sorted(mut tickets: Vec<&Ticket>) -> Vec<&Ticket> {
    tickets.sort_by_key(|ticket| {
        (ticket.status.stage != TicketStage::Doing, Reverse(ticket.updated_at), ticket.key.as_str())
    });
    tickets
}

fn filled<'a>(groups: impl IntoIterator<Item = (TicketGroup, Vec<&'a Ticket>)>) -> TicketGroups<'a> {
    let groups = groups.into_iter().filter(|(_, tickets)| !tickets.is_empty());
    groups.map(|(group, tickets)| (group, sorted(tickets))).collect()
}

impl Replica {
    /// The status ends the ticket for the user.
    pub fn is_over(&self, ticket: &Ticket) -> bool {
        self.settings.tracker.is_final(&ticket.status)
    }

    /// A ticket in a status that the user took out of the final ones is in progress.
    pub fn step_of_ticket(&self, ticket: &Ticket) -> TicketStep {
        match ticket.status.stage {
            _ if self.is_over(ticket) => TicketStep::Finished,
            TicketStage::Todo => TicketStep::Todo,
            TicketStage::Doing | TicketStage::Done => TicketStep::Doing,
        }
    }

    pub fn team_state(&self, team: u64) -> TeamState<'_> {
        match self.teams.iter().find(|read| read.team == team) {
            None => TeamState::Unread,
            Some(TeamRead { refusal: Some(refusal), .. }) => TeamState::Refused(refusal),
            Some(TeamRead { has_sprints: false, .. }) => TeamState::NoSprints,
            Some(read) => TeamState::Sprints(&read.sprints),
        }
    }

    /// The sprint that a tab shows: the one that the user chose while the team has it, then the open one.
    pub fn sprint_of_team(&self, team: u64, chosen: Option<&Sprint>) -> Option<&Sprint> {
        let TeamState::Sprints(sprints) = self.team_state(team) else { return None };
        let chosen = chosen.and_then(|chosen| sprints.iter().find(|sprint| sprint.is(chosen)));
        chosen.or_else(|| sprints.iter().find(|sprint| sprint.state == SprintState::Active))
    }

    /// The followed team that has the sprint of a ticket, the one of the user first.
    pub fn team_of_ticket(&self, ticket: &Ticket) -> Option<(&TrackerTeam, &Sprint)> {
        let own = ticket.sprint.as_ref()?;
        self.settings.tracker.teams.iter().find_map(|team| {
            let TeamState::Sprints(sprints) = self.team_state(team.id) else { return None };
            sprints.iter().find(|sprint| sprint.is(own)).map(|sprint| (team, sprint))
        })
    }

    /// The tickets of the user: each sprint of the followed teams, the other sprints, then the rest.
    pub fn tickets_of_user(&self) -> TicketGroups<'_> {
        let (over, open): (Vec<_>, Vec<_>) =
            self.tickets.values().filter(|ticket| ticket.mine).partition(|ticket| self.is_over(ticket));
        let mut groups: TicketGroups = Vec::new();
        for team in &self.settings.tracker.teams {
            let TeamState::Sprints(sprints) = self.team_state(team.id) else { continue };
            groups.extend(
                sprints.iter().map(|sprint| {
                    (TicketGroup::Sprint { team: Some(team.clone()), sprint: sprint.clone() }, Vec::new())
                }),
            );
        }
        let mut none = Vec::new();
        for ticket in open {
            let Some(own) = ticket.sprint.as_ref().filter(|sprint| sprint.state != SprintState::Closed) else {
                none.push(ticket);
                continue;
            };
            let is = |group: &TicketGroup| matches!(group, TicketGroup::Sprint { sprint, .. } if sprint.is(own));
            match groups.iter_mut().find(|(group, _)| is(group)) {
                Some((_, tickets)) => tickets.push(ticket),
                None => groups.push((TicketGroup::Sprint { team: None, sprint: own.clone() }, vec![ticket])),
            }
        }
        filled(groups.into_iter().chain([(TicketGroup::NoSprint, none), (TicketGroup::Finished, over)]))
    }

    /// The tickets of a sprint, from the ones that are over to the ones that did not start.
    pub fn tickets_of_sprint(&self, sprint: &Sprint) -> Vec<(TicketStep, &Ticket)> {
        let is_in = |ticket: &&Ticket| ticket.sprint.as_ref().is_some_and(|own| own.is(sprint));
        let mut tickets: Vec<_> =
            self.tickets.values().filter(is_in).map(|ticket| (self.step_of_ticket(ticket), ticket)).collect();
        tickets.sort_by_key(|(step, ticket)| (*step, Reverse(ticket.updated_at), ticket.key.as_str()));
        tickets
    }

    /// The tickets of a sprint that the filter keeps, by what is left to do.
    pub fn sprint_groups(&self, sprint: &Sprint, filter: TicketFilter) -> TicketGroups<'_> {
        let (mut todo, mut doing, mut over) = (Vec::new(), Vec::new(), Vec::new());
        for (step, ticket) in self.tickets_of_sprint(sprint) {
            if filter.keeps(ticket) {
                match step {
                    TicketStep::Todo => todo.push(ticket),
                    TicketStep::Doing => doing.push(ticket),
                    TicketStep::Finished => over.push(ticket),
                }
            }
        }
        filled([(TicketGroup::Todo, todo), (TicketGroup::Doing, doing), (TicketGroup::Finished, over)])
    }

    pub fn other_tickets(&self) -> TicketGroups<'_> {
        let [mut now, mut next, mut later, mut taken, mut over] = <[Vec<&Ticket>; 5]>::default();
        for ticket in self.tickets.values().filter(|ticket| self.is_other(ticket)) {
            let group = match (self.is_over(ticket), &ticket.assignee, ticket.sprint.as_ref().map(|own| own.state)) {
                (true, ..) => &mut over,
                (_, Some(_), _) => &mut taken,
                (_, None, Some(SprintState::Active)) => &mut now,
                (_, None, Some(SprintState::Next)) => &mut next,
                (_, None, _) => &mut later,
            };
            group.push(ticket);
        }
        filled([
            (TicketGroup::FreeNow, now),
            (TicketGroup::FreeNext, next),
            (TicketGroup::FreeLater, later),
            (TicketGroup::Taken, taken),
            (TicketGroup::Finished, over),
        ])
    }

    fn is_other(&self, ticket: &Ticket) -> bool {
        !ticket.mine && self.team_of_ticket(ticket).is_none()
    }

    /// The tickets of all the tabs that a search keeps. The ones that are over come last.
    pub fn found_tickets(&self, keeps: impl Fn(&Ticket) -> bool) -> TicketGroups<'_> {
        let (over, open): (Vec<_>, Vec<_>) =
            self.tickets.values().filter(|ticket| keeps(ticket)).partition(|ticket| self.is_over(ticket));
        let found: Vec<_> = sorted(open).into_iter().chain(sorted(over)).collect();
        if found.is_empty() { Vec::new() } else { vec![(TicketGroup::Found, found)] }
    }

    /// The tabs of the page, with the tickets that are not over. The tab of the others shows only if it has a ticket.
    pub fn ticket_tabs(&self) -> Vec<(TicketTab, usize)> {
        let open = |tickets: &mut dyn Iterator<Item = &Ticket>| tickets.filter(|ticket| !self.is_over(ticket)).count();
        let mine = open(&mut self.tickets.values().filter(|ticket| ticket.mine));
        let teams = self.settings.tracker.teams.iter().map(|team| {
            let sprint = self.sprint_of_team(team.id, None);
            let tickets = sprint.map(|sprint| self.tickets_of_sprint(sprint)).unwrap_or_default();
            (TicketTab::Team(team.id), open(&mut tickets.into_iter().map(|(_, ticket)| ticket)))
        });
        let others: Vec<_> = self.tickets.values().filter(|ticket| self.is_other(ticket)).collect();
        let last = (!others.is_empty()).then(|| (TicketTab::Others, open(&mut others.into_iter())));
        [(TicketTab::Mine, mine)].into_iter().chain(teams).chain(last).collect()
    }

    /// The tickets of a sprint that are not over, for each filter.
    pub fn sprint_counts(&self, sprint: &Sprint) -> [(TicketFilter, usize); 3] {
        let open: Vec<_> =
            self.tickets_of_sprint(sprint).into_iter().filter(|(step, _)| *step != TicketStep::Finished).collect();
        TicketFilter::ALL.map(|filter| (filter, open.iter().filter(|(_, ticket)| filter.keeps(ticket)).count()))
    }

    pub fn sprint_tally(&self, sprint: &Sprint) -> SprintTally {
        self.tickets_of_sprint(sprint).into_iter().fold(SprintTally::default(), |mut tally, (step, _)| {
            match step {
                TicketStep::Finished => tally.finished += 1,
                TicketStep::Doing => tally.doing += 1,
                TicketStep::Todo => tally.todo += 1,
            }
            tally
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures;

    fn sprint(id: u64, state: SprintState) -> Sprint {
        Sprint { id: Some(id), state, ..Sprint::named(format!("Sprint {id}")) }
    }

    fn team(id: u64) -> TrackerTeam {
        TrackerTeam { id, name: format!("Team {id}") }
    }

    fn read(team: u64, sprints: Vec<Sprint>) -> TeamRead {
        TeamRead { team, sprints, has_sprints: true, refusal: None }
    }

    /// Team 1 is between its sprints 1 and 2. Team 2 has the sprint 3.
    fn replica(tickets: impl IntoIterator<Item = Ticket>) -> Replica {
        let mut replica = Replica::default();
        replica.settings.tracker.teams = vec![team(1), team(2)];
        let first = vec![sprint(1, SprintState::Active), sprint(2, SprintState::Next)];
        replica.teams = vec![read(1, first), read(2, vec![sprint(3, SprintState::Active)])];
        for ticket in tickets {
            replica.apply(Change::Ticket(Box::new(ticket)));
        }
        replica
    }

    fn ticket(id: &str, who: Option<&str>, own: Option<Sprint>, status: (&str, TicketStage)) -> Ticket {
        Ticket {
            key: id.into(),
            mine: who == Some("Wren"),
            assignee: who.map(|name| Person { id: name.into(), name: name.into() }),
            sprint: own,
            status: TicketStatus { id: status.0.into(), name: status.0.into(), stage: status.1 },
            ..fixtures::ticket(id)
        }
    }

    const TODO: (&str, TicketStage) = ("To do", TicketStage::Todo);
    const DOING: (&str, TicketStage) = ("In progress", TicketStage::Doing);
    const DONE: (&str, TicketStage) = ("Done", TicketStage::Done);
    const CHECK: (&str, TicketStage) = ("In Qualif", TicketStage::Doing);

    fn names(groups: TicketGroups) -> Vec<(String, String)> {
        let name = |group: TicketGroup| match group {
            TicketGroup::Sprint { team, sprint } => {
                format!("{}/{}", team.map(|team| team.name).unwrap_or_default(), sprint.name)
            }
            other => format!("{other:?}"),
        };
        let keys = |tickets: Vec<&Ticket>| tickets.iter().map(|one| one.key.as_str()).collect::<Vec<_>>().join(" ");
        groups.into_iter().map(|(group, tickets)| (name(group), keys(tickets))).collect()
    }

    fn pairs<'a>(all: &'a [(&'a str, &'a str)]) -> Vec<(String, String)> {
        all.iter().map(|(name, keys)| (name.to_string(), keys.to_string())).collect()
    }

    fn many() -> Replica {
        let (now, next, other) = (
            Some(sprint(1, SprintState::Active)),
            Some(sprint(2, SprintState::Next)),
            Some(sprint(3, SprintState::Active)),
        );
        replica([
            ticket("a", Some("Wren"), now.clone(), TODO),
            ticket("b", Some("Wren"), now.clone(), DOING),
            ticket("c", Some("Wren"), now.clone(), CHECK),
            ticket("d", Some("Heron"), now.clone(), DOING),
            ticket("e", None, now.clone(), TODO),
            ticket("f", Some("Heron"), now, DONE),
            ticket("g", Some("Wren"), next, TODO),
            ticket("h", Some("Wren"), other.clone(), TODO),
            ticket("i", None, other, TODO),
            ticket("j", Some("Wren"), Some(sprint(9, SprintState::Active)), TODO),
            ticket("k", Some("Wren"), Some(sprint(8, SprintState::Closed)), TODO),
            ticket("l", None, Some(sprint(9, SprintState::Active)), TODO),
            ticket("m", None, Some(sprint(7, SprintState::Next)), TODO),
            ticket("n", None, None, TODO),
            ticket("o", Some("Heron"), None, DOING),
            ticket("p", Some("Heron"), None, DONE),
        ])
    }

    #[test]
    fn the_tickets_of_the_user_go_under_the_sprints_of_the_teams() {
        let expected = [
            ("Team 1/Sprint 1", "b a"),
            ("Team 1/Sprint 2", "g"),
            ("Team 2/Sprint 3", "h"),
            ("/Sprint 9", "j"),
            ("NoSprint", "k"),
            ("Finished", "c"),
        ];
        assert_eq!(names(many().tickets_of_user()), pairs(&expected));
    }

    #[test]
    fn a_sprint_shows_what_is_left_and_the_filter_keeps_a_part() {
        let replica = many();
        let sprint = replica.sprint_of_team(1, None).unwrap();
        let groups = |filter| names(replica.sprint_groups(sprint, filter));
        assert_eq!(groups(TicketFilter::All), pairs(&[("Todo", "a e"), ("Doing", "b d"), ("Finished", "c f")]));
        assert_eq!(groups(TicketFilter::Yours), pairs(&[("Todo", "a"), ("Doing", "b"), ("Finished", "c")]));
        assert_eq!(groups(TicketFilter::Unassigned), pairs(&[("Todo", "e")]));
        assert_eq!(replica.sprint_counts(sprint).map(|(_, count)| count), [4, 2, 1]);
        assert_eq!(replica.sprint_tally(sprint), SprintTally { finished: 2, doing: 2, todo: 2 });
        let steps: Vec<_> = replica.tickets_of_sprint(sprint).into_iter().map(|(step, _)| step).collect();
        assert!(steps.is_sorted(), "{steps:?}");
    }

    #[test]
    fn the_tickets_out_of_the_teams_keep_a_tab() {
        let mut replica = many();
        let expected = [("FreeNow", "l"), ("FreeNext", "m"), ("FreeLater", "n"), ("Taken", "o"), ("Finished", "p")];
        assert_eq!(names(replica.other_tickets()), pairs(&expected));
        let tabs = [(TicketTab::Mine, 6), (TicketTab::Team(1), 4), (TicketTab::Team(2), 2), (TicketTab::Others, 4)];
        assert_eq!(replica.ticket_tabs(), tabs);
        replica.tickets.retain(|_, ticket| ticket.mine);
        assert!(!replica.ticket_tabs().iter().any(|(tab, _)| *tab == TicketTab::Others));
    }

    #[test]
    fn a_status_that_the_user_opens_again_is_in_progress() {
        let mut replica = many();
        let done = ticket("f", None, None, DONE);
        assert_eq!(replica.step_of_ticket(&done), TicketStep::Finished);
        replica.settings.tracker.set_final(&done.status, false);
        assert_eq!(replica.step_of_ticket(&done), TicketStep::Doing);
    }

    #[test]
    fn a_tab_keeps_the_chosen_sprint_while_the_team_has_it() {
        let mut replica = many();
        let next = sprint(2, SprintState::Next);
        assert_eq!(replica.sprint_of_team(1, Some(&next)), Some(&next));
        replica.teams = vec![read(1, vec![sprint(4, SprintState::Active)])];
        assert_eq!(replica.sprint_of_team(1, Some(&next)), Some(&sprint(4, SprintState::Active)));
        replica.teams = vec![read(1, vec![next])];
        assert_eq!(replica.sprint_of_team(1, None), None, "the next sprint did not start");
    }

    #[test]
    fn each_team_says_why_it_has_no_sprint() {
        let mut replica = replica([]);
        let refusal = Refusal::new(RefusalCode::NotConfigured, "no");
        replica.teams = vec![
            TeamRead { refusal: Some(refusal.clone()), ..read(1, Vec::new()) },
            TeamRead { has_sprints: false, ..read(2, Vec::new()) },
            read(3, Vec::new()),
        ];
        let expected = [TeamState::Refused(&refusal), TeamState::NoSprints, TeamState::Sprints(&[]), TeamState::Unread];
        assert_eq!([1, 2, 3, 4].map(|team| replica.team_state(team)), expected);
    }

    #[test]
    fn a_search_reads_all_the_tabs_and_puts_the_end_last() {
        let replica = many();
        let found = replica.found_tickets(|ticket| ["c", "e", "o"].contains(&ticket.key.as_str()));
        assert_eq!(names(found), pairs(&[("Found", "o e c")]));
        assert!(replica.found_tickets(|_| false).is_empty());
    }
}
