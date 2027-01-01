//! Neutral demonstration data: 13 tickets of 2 projects, in 2 sprints and a backlog, seen by the person [`ME`]. One
//! board has the sprints and the other one never has a sprint.

use crate::{BoardSpec, Builder, FakeJira, SprintSpec, TicketSpec};
use serde_json::json;

/// The person who looks at the tickets.
pub const ME: &str = "Wren";

/// The sprint of today and the next one.
pub const SPRINTS: [&str; 2] = ["Shop 14", "Shop 15"];

const DAY: i64 = 24;

pub fn builder() -> Builder {
    let start = FakeJira::builder()
        .person(ME)
        .sprint(SprintSpec::closed("Shop 13", 7))
        .sprint(SprintSpec::active(SPRINTS[0]))
        .sprint(SprintSpec::future(SPRINTS[1]))
        .board(SPRINTS.iter().fold(BoardSpec::scrum("Shop team"), |board, name| board.sprint(name)))
        .board(BoardSpec::kanban("Shop support"));
    tickets().into_iter().fold(start, Builder::ticket)
}

pub fn tickets() -> Vec<TicketSpec> {
    let mut all = current();
    all.extend(later());
    all
}

/// A description with the parts that a ticket often has.
fn capture() -> serde_json::Value {
    let text = |text: &str| json!({ "type": "text", "text": text });
    let code = |text: &str| json!({ "type": "text", "text": text, "marks": [{ "type": "code" }] });
    let line = |content: serde_json::Value| json!({ "type": "paragraph", "content": content });
    let item = |content: serde_json::Value| json!({ "type": "listItem", "content": [line(content)] });
    json!({ "type": "doc", "version": 1, "content": [
        line(json!([text("The payment provider times out on 2 captures out of 1000. The order then stays unpaid.")])),
        { "type": "heading", "attrs": { "level": 3 }, "content": [text("Expected")] },
        { "type": "bulletList", "content": [
            item(json!([code("capture"), text(" tries again 2 times, with a pause.")])),
            item(json!([text("A refusal is final. There is no second try.")])),
        ] },
        { "type": "codeBlock", "attrs": { "language": "text" }, "content": [
            text("POST /capture 504 after 30000 ms\norder A-1001 stays unpaid"),
        ] },
    ] })
}

fn current() -> Vec<TicketSpec> {
    let [now, _] = SPRINTS;
    vec![
        TicketSpec::new("SHOP-12", "A capture that times out leaves the order unpaid")
            .document(capture())
            .kind("Bug")
            .status("In Progress")
            .priority("High")
            .assignee(ME)
            .reporter("Juniper")
            .owner("Heron")
            .label("payments")
            .version("2.4")
            .points(3.0)
            .sprint("Shop 13")
            .sprint(now)
            .due("2027-01-08")
            .blocks("SHOP-15")
            .file("timeout.png", 48_213)
            .file("capture.log", 9_120)
            .change("Juniper", "priority", "Medium", "High")
            .change("Heron", "assignee", "", ME)
            .change(ME, "status", "To Do", "In Progress")
            .say("Juniper", "It happened again this morning, on 4 orders.")
            .say("Heron", "The provider accepts the same capture only one time.\n\nA second try never charges twice.")
            .say(ME, "I add the second try first. The alert comes after.")
            .age_hours(6 * DAY)
            .quiet_hours(2),
        TicketSpec::new("SHOP-14", "Split an order by warehouse")
            .body("An order with 2 warehouses gives 2 shipments.\n\nThe order without stock shows an error.")
            .kind("Story")
            .status("In Review")
            .assignee(ME)
            .reporter("Heron")
            .owner(ME)
            .label("orders")
            .points(5.0)
            .sprint(now)
            .change(ME, "status", "In Progress", "In Review")
            .say("Sorrel", "What happens when one warehouse is closed?")
            .age_hours(9 * DAY)
            .quiet_hours(5),
        TicketSpec::new("SHOP-15", "Alert when an order stays unpaid for one hour")
            .body("The team learns about an unpaid order from the customers.")
            .assignee("Heron")
            .reporter("Juniper")
            .owner("Heron")
            .label("payments")
            .points(2.0)
            .sprint(now)
            .age_hours(5 * DAY)
            .quiet_hours(4 * DAY),
        TicketSpec::new("SHOP-16", "The Dutch texts of the cart are missing")
            .kind("Bug")
            .priority("Low")
            .assignee("Sorrel")
            .reporter("Sorrel")
            .points(0.5)
            .sprint(now)
            .age_hours(3 * DAY),
        TicketSpec::new("SHOP-17", "Write the test of the closed warehouse")
            .kind("Sub-task")
            .assignee(ME)
            .reporter(ME)
            .parent("SHOP-14")
            .sprint(now)
            .age_hours(DAY),
        TicketSpec::new("SHOP-9", "The total of the cart forgets the shipping cost")
            .kind("Bug")
            .status("Done")
            .resolution("Fixed")
            .assignee(ME)
            .reporter("Juniper")
            .points(1.0)
            .sprint(now)
            .change(ME, "status", "In Progress", "Done")
            .change(ME, "resolution", "", "Fixed")
            .age_hours(12 * DAY)
            .quiet_hours(3 * DAY),
    ]
}

fn later() -> Vec<TicketSpec> {
    let [_, next] = SPRINTS;
    vec![
        TicketSpec::new("SHOP-18", "Show the date of the delivery in the cart")
            .body("The customer sees the date only after the payment.")
            .kind("Story")
            .assignee(ME)
            .reporter("Heron")
            .owner("Juniper")
            .points(8.0)
            .sprint(next)
            .age_hours(4 * DAY),
        TicketSpec::new("SHOP-19", "Let the customer change the address after the payment")
            .kind("Story")
            .reporter("Heron")
            .points(5.0)
            .sprint(next)
            .age_hours(4 * DAY),
        TicketSpec::new("SHOP-20", "Remove the old payment page").reporter(ME).watcher(ME).age_hours(20 * DAY),
        TicketSpec::new("SHOP-21", "A slow search hides the filters")
            .kind("Bug")
            .priority("Low")
            .reporter("Sorrel")
            .age_hours(15 * DAY)
            .say("Sorrel", "Only on a phone."),
        TicketSpec::new("SHOP-3", "Choose the payment provider")
            .status("Done")
            .assignee("Heron")
            .reporter("Heron")
            .age_hours(90 * DAY)
            .quiet_hours(60 * DAY),
        TicketSpec::new("OPS-7", "Wait for the health of each region")
            .body("A bad version stops at the first region.")
            .status("In Progress")
            .assignee(ME)
            .reporter("Juniper")
            .label("rollout")
            .age_hours(8 * DAY)
            .quiet_hours(DAY),
        TicketSpec::new("OPS-8", "Rotate the keys of the storage")
            .priority("High")
            .assignee("Juniper")
            .reporter("Juniper")
            .age_hours(2 * DAY),
    ]
}
