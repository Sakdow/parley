//! What the user chooses before Claude starts on a ticket: the steps, the repositories, and what the ticket does not say.

use super::{
    act,
    view::{Open, Spot, Tab, TicketView, text_of},
};
use crate::{client::Ask as _, crew, go, words};
use protocol::{Command, PlannedStep, RepoId, StepList, Ticket, TicketStage, TicketStatus};
use ui::prelude::*;

/// The choice that starts from no step.
const EMPTY: &str = "Empty";
/// The name of the first list that the user saves.
const LIST: &str = "My steps";

impl TicketView {
    /// The repositories of the ticket, and the branch when Claude works on it.
    pub(super) fn places(&self, cx: &mut Context<Self>) -> Vec<SubjectFact> {
        let replica = cx.replica();
        let name = |repo: &RepoId| replica.repos.get(repo).map(|repo| repo.name.clone());
        if let Some(thread) = self.work(cx).and_then(|work| replica.threads.get(&work.thread)) {
            let names: Vec<String> = thread.repos().filter_map(name).collect();
            let branch = self.steps().and_then(|steps| steps.read(cx).branch(cx));
            let repos =
                (!names.is_empty()).then(|| SubjectFact::new("ticket-repo", names.join(", ")).icon(Icon::Folder));
            let branch = branch.map(|branch| SubjectFact::new("ticket-branch", branch).icon(Icon::Branch));
            return repos.into_iter().chain(branch).collect();
        }
        let all = self.workspace.as_ref().and_then(|workspace| replica.workspaces.get(workspace));
        if all.is_none_or(|workspace| workspace.repos.is_empty())
            || self.shown(cx).is_none_or(|ticket| replica.is_over(ticket))
        {
            return Vec::new();
        }
        let chosen: Vec<String> = self.repos(cx).iter().filter_map(name).collect();
        let text = if chosen.is_empty() { "Choose the repository".into() } else { chosen.join(", ") };
        let fact = SubjectFact::new("ticket-repo", text).icon(Icon::Folder);
        if all.is_some_and(|workspace| workspace.repos.len() == 1) {
            return vec![fact];
        }
        let open = cx.listener(|this, _: &ClickEvent, window, cx| this.open(Open::Repos(Spot::Head), window, cx));
        let menu = self.is_open(Open::Repos(Spot::Head)).then(|| self.repo_menu(Spot::Head, cx));
        vec![fact.menu().open(menu).on_click(open)]
    }

    pub(super) fn repo_menu(&self, spot: Spot, cx: &mut Context<Self>) -> AnyElement {
        let replica = cx.replica();
        let workspace = self.workspace.as_ref().and_then(|workspace| replica.workspaces.get(workspace));
        let repos = workspace.map(|workspace| workspace.repos.clone()).unwrap_or_default();
        let chosen = self.repos(cx);
        let known = repos.into_iter().filter_map(|repo| Some((replica.repos.get(&repo)?.name.clone(), repo)));
        let this = cx.weak_entity();
        let menu = known.fold(Menu::new("ticket-repos").width(260.).title("Claude changes"), |menu, (name, repo)| {
            let is_on = chosen.contains(&repo);
            let this = this.clone();
            menu.item(name, move |_, _, cx| {
                let _ = this.update(cx, |this, cx| this.choose_repo(repo.clone(), cx));
            })
            .icon(Icon::Folder)
            .checked(is_on)
        });
        let close = move |window: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.close(window, cx));
        };
        match spot {
            Spot::Click(at) => floating_at(at, menu, close).into_any_element(),
            Spot::Head | Spot::Field => floating(Place::Below, menu, close).into_any_element(),
        }
    }

    pub(super) fn tabs(&self, ticket: &Ticket, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let is_over = cx.replica().is_over(ticket);
        let left = if is_over { 0 } else { self.open_questions(cx) };
        let short = if left == 0 { String::new() } else { words::count(left, "question") };
        let this = cx.weak_entity();
        let tabs = SubjectTabs::new("ticket-tabs", usize::from(self.tab == Tab::Steps))
            .tab(SubjectTab::new(Icon::Ticket, "Ticket").short(short));
        let steps = SubjectTab::new(Icon::Plan, "How Claude does it").short(act::count_of(self.flow.read(cx).steps()));
        tabs.tabs((!is_over).then_some(steps)).on_pick(move |at, _, cx| {
            let _ = this.update(cx, |this, cx| this.turn(if at == 0 { Tab::Ticket } else { Tab::Steps }, cx));
        })
    }

    fn turn(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.tab = tab;
        cx.notify();
    }

    /// The questions of the ticket that the user did not answer.
    fn open_questions(&self, cx: &App) -> usize {
        self.answers.iter().filter(|(_, field)| text_of(field, cx).is_empty()).count()
    }

    /// The second tab: the steps, as the user can change them before the start.
    pub(super) fn plan(&self, cx: &mut Context<Self>) -> AnyElement {
        let crew = &cx.replica().settings.crew;
        let lists = crew.lists().into_iter().filter(|list| !list.steps.is_empty());
        let (app, own): (Vec<_>, Vec<_>) = lists.partition(|list| StepList::is_of_the_app(&list.id));
        let choice = |list: &StepList| (list.name.clone(), crew.planned(list));
        let empty = (EMPTY.to_string(), Vec::new());
        let lists: Vec<(String, Vec<PlannedStep>)> =
            app.iter().map(choice).chain([empty]).chain(own.iter().map(choice)).collect();
        let now = self.flow.read(cx).steps();
        let on = lists.iter().position(|(_, steps)| steps == now);
        let flow = self.flow.clone();
        let choices = lists
            .iter()
            .fold(Segmented::new("step-lists", on.unwrap_or(usize::MAX)), |all, (name, _)| all.option(name.clone()));
        let this = cx.weak_entity();
        let choices = choices.on_pick(move |at, _, cx| {
            let Some((_, steps)) = lists.get(at) else { return };
            flow.update(cx, |flow, cx| flow.set(steps.clone(), cx));
            let _ = this.update(cx, |this, cx| {
                this.keep(cx);
                cx.notify();
            });
        });
        let save = on.is_none().then(|| {
            let save = cx.listener(|this, _: &ClickEvent, window, cx| this.save_list(window, cx));
            Button::new("save-list", "Save as a list").quiet().on_click(save)
        });
        let text = "Each step does its part, then the next one starts. You see the result of each step on the page of the work.";
        let parts = [flow_bar(choices, save).into_any_element(), self.flow.clone().into_any_element()];
        ticket_rest(flow_sheet("ticket-steps", text, parts, self.width, cx)).into_any_element()
    }

    fn save_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut settings = cx.settings().clone();
        let old = settings.clone();
        let names: Vec<String> = settings.crew.lists().into_iter().map(|list| list.name).collect();
        let name = (1_u32..)
            .map(|at| if at == 1 { LIST.to_string() } else { format!("{LIST} {at}") })
            .find(|name| !names.contains(name))
            .unwrap_or_else(|| LIST.into());
        let steps = settings.crew.listed(self.flow.read(cx).steps());
        let id = settings.crew.new_id(&name);
        settings.crew.keep_list(StepList { id, name: name.clone(), steps });
        cx.command(Command::UpdateSettings(settings.into()));
        let undo = go::Then::send(Command::UpdateSettings(old.into()));
        go::tell(format!("Saved as “{name}”"), Some(("Undo", undo)), window, cx);
        cx.notify();
    }

    pub(super) fn flip_later(&mut self, ticket: &Ticket, _: &mut Window, cx: &mut Context<Self>) {
        cx.command(Command::LaterTicket { ticket: ticket.id.clone(), on: !ticket.later });
    }

    /// The box that starts the work.
    pub(super) fn dock(&self, ticket: &Ticket, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let steps = self.flow.read(cx).steps();
        let icons: Vec<Icon> = steps.iter().map(|step| crew::sign(step.model.sign)).collect();
        let taken = ticket.assignee.as_ref().filter(|_| !ticket.mine);
        let left = self.open_questions(cx);
        let text = match taken {
            Some(person) => format!("Start takes it from {}", person.name),
            None if left == 0 => act::count_of(steps),
            // The tab says where the steps stop, so the question keeps the place.
            None => format!("{}, {} without an answer", act::steps_of(steps), words::count(left, "question")),
        };
        let show = cx.listener(|this, _: &ClickEvent, _, cx| this.turn(Tab::Steps, cx));
        let track = track_line("ticket-track", icons, text, cx).on_click(show);
        let flip = cx.listener(|this, _: &ClickEvent, window, cx| {
            if let Some(ticket) = this.shown(cx).cloned() {
                this.flip_later(&ticket, window, cx);
            }
        });
        let later = Button::new("keep-later", if ticket.later { "Kept for later" } else { "Keep for later" })
            .quiet()
            .selected(ticket.later)
            .on_click(flip);
        let focused = self.note.focus_handle(cx).is_focused(window);
        let area = text_area(&self.note, "What the ticket does not say");
        dock_line(dock_box(area, focused, track, [later, self.start_button(cx)], cx), self.width, cx)
    }

    /// Starts, or says what misses before the start.
    fn start_button(&self, cx: &mut Context<Self>) -> Button {
        let repos = self.workspace.as_ref().and_then(|workspace| cx.replica().workspaces.get(workspace));
        let has_repos = repos.is_some_and(|workspace| !workspace.repos.is_empty());
        if self.flow.read(cx).steps().is_empty() {
            let add = cx.listener(|this, _: &ClickEvent, _, cx| {
                this.turn(Tab::Steps, cx);
                this.flow.update(cx, |flow, cx| flow.ask_step(cx));
            });
            return Button::new("start-work", "Add a step to start").on_click(add);
        }
        if !has_repos {
            return Button::new("start-work", "Start").disabled(true).tip("This workspace has no repository");
        }
        if self.repos(cx).is_empty() {
            let choose = cx.listener(|this, event: &ClickEvent, window, cx| {
                this.open(Open::Repos(Spot::Click(event.position())), window, cx);
            });
            return Button::new("start-work", "Choose the repository").after(Icon::ChevronDown).on_click(choose);
        }
        let start = cx.listener(|this, _: &ClickEvent, window, cx| this.start(window, cx));
        Button::new("start-work", "Start").primary().key("Ctrl Enter").busy(self.starting).on_click(start)
    }

    pub(super) fn start(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let (repos, steps) = (self.repos(cx), self.flow.read(cx).steps().to_vec());
        let is_open = self.shown(cx).is_some_and(|ticket| !cx.replica().is_over(ticket));
        let can = !self.starting && !steps.is_empty() && !repos.is_empty() && is_open;
        let Some(workspace) = self.workspace.clone().filter(|_| can) else { return };
        self.starting = true;
        let start = act::Start { ticket: self.ticket.clone(), workspace, repos, note: self.told(cx), steps };
        let sent = act::start(start, cx);
        cx.spawn(async move |this, cx| {
            let started = sent.await.is_ok();
            let _ = this.update(cx, |this: &mut Self, cx| {
                if started {
                    this.forget(cx);
                } else {
                    this.starting = false;
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// The questions of the ticket with the answers of the user, then what the user adds.
    fn told(&self, cx: &App) -> String {
        let answers = self.answers.iter().map(|(question, field)| (question, text_of(field, cx)));
        let answers =
            answers.filter(|(_, answer)| !answer.is_empty()).map(|(asked, answer)| format!("> {asked}\n\n{answer}"));
        let note = Some(text_of(&self.note, cx)).filter(|note| !note.is_empty());
        answers.chain(note).collect::<Vec<_>>().join("\n\n")
    }

    /// The bottom of a ticket that is over.
    pub(super) fn over(&self, status: &TicketStatus, cx: &mut Context<Self>) -> AnyElement {
        let reopen = cx.listener(|this, event: &ClickEvent, window, cx| {
            this.open(Open::Status(Spot::Click(event.position())), window, cx);
        });
        let (says, act) = match status.stage {
            TicketStage::Done => ("This ticket is closed in Jira.".into(), "Reopen"),
            _ => (format!("“{}” ends a ticket in your settings.", status.name), "Change the status"),
        };
        let button = Button::new("reopen", act).on_click(reopen);
        dock_line(talk_state(says, false, button, cx), self.width, cx)
    }
}

fn dock_line(content: impl IntoElement, width: f32, cx: &App) -> AnyElement {
    ticket_dock(content, width, cx).into_any_element()
}
