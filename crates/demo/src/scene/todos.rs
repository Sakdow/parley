//! What the user wants to do, around the day of the demo.

use super::{DAY, HOUR, ago};
use crate::{Demo, NOW};
use protocol::*;

/// The demo is on this day in its time zone.
fn today() -> Day {
    Day::at(NOW, 3600)
}

/// A todo written `age` hours ago. Its place in the list is its age.
fn todo(id: &str, title: &str, text: &str, day: Option<i32>, age: u32) -> Todo {
    let at = ago(i64::from(age) * HOUR);
    Todo {
        id: format!("todo_{id}").into(),
        title: title.into(),
        text: text.into(),
        day: day.map(|days| today().plus(days)),
        day_set_at: at,
        created_at: at,
        done_at: None,
        thread: None,
        order: 1000 - age,
        told: None,
    }
}

pub fn fill(demo: &mut Demo) {
    let talk = "What each screen is for\nThe three questions that people ask most\nA demo without a network";
    let long =
        "Write to the people who read the notes on a phone, because the last line of a long note is under the bar";
    let guide = Todo {
        thread: Some("th_bug".into()),
        ..todo("guide", "Read the guide of the search again", "The part about the pages is short.", Some(0), 30)
    };
    let done = |todo: Todo, hours: i64| Todo { done_at: Some(ago(hours * HOUR)), ..todo };
    for todo in [
        todo("chairs", "Pay the new chairs", "The number is on the delivery note.", Some(-2), 80),
        todo("printer", "Call the printer about the posters", "", Some(0), 26),
        guide,
        todo("room", "Book the room for the review", "", Some(1), 20),
        todo("talk", "Prepare the talk for the team", talk, Some(22), 50),
        todo("names", "Find better names for the folders of the notes", "", None, 60),
        todo("phone", "", long, None, 10),
        done(todo("lamp", "Change the lamp of the desk", "", Some(-1), 90), 5),
        done(todo("backup", "Try the backup on another computer", "", None, 200), DAY / HOUR * 3),
    ] {
        demo.put(Change::Todo(todo));
    }
}

/// A list that nobody reads whole, with texts of any length.
pub fn many() -> Vec<Todo> {
    let texts = ["", "One line.", "A first line\nand a second one\nand a third one\nand a fourth one"];
    (0..200_u32)
        .zip(texts.into_iter().cycle())
        .map(|(index, text)| {
            let id = format!("many_{index}");
            let title = match index % 40 {
                7 => "A title that goes on and on, ".repeat(12),
                23 => "Awordwithoutanyspace".repeat(20),
                _ => format!("Todo number {index}"),
            };
            let day = (index % 3 != 0).then_some(index as i32 / 4 - 6);
            let one = todo(&id, &title, text, day, 300 + index);
            Todo { done_at: (index % 5 == 0).then(|| ago(i64::from(index) * HOUR)), ..one }
        })
        .collect()
}
