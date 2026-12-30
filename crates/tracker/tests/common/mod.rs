#![allow(dead_code, clippy::unwrap_used, reason = "each test file uses a part of it")]

use fake_jira::{Builder, FakeJira, SprintSpec, TicketSpec};
use protocol::Person;
use std::time::Duration;
use tracker::{Address, Jira, Timeouts, Token, watch::Search};

pub const ME: &str = "Wren";

/// Ticket 1 is a bug of the user in the active sprint. Ticket 2 is a task of someone else.
pub fn two_tickets() -> Builder {
    FakeJira::builder()
        .sprint(SprintSpec::closed("Sprint 1", 7))
        .sprint(SprintSpec::active("Sprint 2"))
        .ticket(
            TicketSpec::new("SHOP-1", "A bug")
                .kind("Bug")
                .status("In Progress")
                .assignee(ME)
                .reporter("Juniper")
                .owner("Heron")
                .sprint("Sprint 1")
                .sprint("Sprint 2"),
        )
        .ticket(TicketSpec::new("SHOP-2", "A task").assignee("Heron").parent("SHOP-1").kind("Sub-task"))
}

pub fn client(server: &FakeJira) -> Jira {
    client_of(server, ME)
}

pub fn client_of(server: &FakeJira, name: &str) -> Jira {
    client_with(server, name, Some("Owner"))
}

pub fn client_with(server: &FakeJira, name: &str, owner_field: Option<&str>) -> Jira {
    let address = Address {
        url: format!("{}/", server.url()),
        email: fake_jira::email(name),
        owner_field: owner_field.map(String::from),
    };
    let timeouts = Timeouts {
        connect: Duration::from_secs(2),
        read: Duration::from_millis(400),
        write: Duration::from_millis(400),
        retries: [Duration::from_millis(10); 2],
    };
    Jira::with_timeouts(&address, &Token::new(&fake_jira::token(name)), timeouts).unwrap()
}

pub fn shop() -> Search {
    Search::new(&["SHOP".into()], None)
}

pub fn person(name: &str) -> Person {
    Person { id: fake_jira::account(name), name: name.into() }
}
