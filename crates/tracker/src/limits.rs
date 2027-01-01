use std::time::Duration;

pub const CONNECT: Duration = Duration::from_secs(5);
pub const READ: Duration = Duration::from_secs(20);
pub const WRITE: Duration = Duration::from_secs(30);
/// The pauses before the second and the third try of a read.
pub const RETRIES: [Duration; 2] = [Duration::from_millis(300), Duration::from_millis(1200)];
/// The largest page of the comments and of the history. A search gives less when the fields are many.
pub const PAGE: usize = 100;
/// The pages of one search, so 2,000 tickets at most.
pub const MAX_PAGES: usize = 20;
/// The people that a search proposes.
pub const PEOPLE: usize = 50;
/// All the tickets of one message with their files. A tracker that does not answer holds the message for this time at
/// most.
pub const FULL_READ: Duration = Duration::from_secs(40);
pub const MAX_ANSWER: usize = 30 * 1024 * 1024;
/// The days that a finished ticket stays in the list of its project.
pub const DONE_DAYS: u32 = 14;
/// The days that a finished ticket of the user stays.
pub const MY_DONE_DAYS: u32 = 60;
/// The boards that a search proposes.
pub const BOARDS: usize = 50;
/// The sprints of a board that did not start and whose tickets the app reads.
pub const NEXT_SPRINTS: usize = 2;
