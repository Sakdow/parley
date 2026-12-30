//! Everything about pull requests that is not a screen and not a Git command.
//!
//! - [`Forge`] is what the app asks of a forge, and [`Gitea`] implements it. [`connect`] gives the forge of an address.
//! - [`watch::poll`] reads what changed and says what is new. [`watch::fetch`] reads one pull request.
//! - [`pass`] and [`prompt`] give the values of the messages sent to Claude.
//! - [`news`] says what changed on a pull request since a conversation read it.
//! - [`message::format`] writes a remark for the forge. [`anchor::follow`] finds its line in a new diff.
//! - [`send::plan`] checks what the user wants to send and [`send::submit`] sends it one time only.
//! - [`token::TokenStore`] keeps the token of the forge.

mod about;
pub mod anchor;
mod diff;
mod discussion;
mod disk;
mod end;
mod forge;
mod gitea;
mod limits;
mod link;
pub mod message;
pub mod news;
pub mod pass;
pub mod prompt;
mod pull;
pub mod send;
pub mod token;
pub mod watch;

pub use about::{Commit, Commits, point, state_of};
pub use diff::parse_diff;
pub use discussion::{Discussion, Talk, answer, discussion, discussion_with, everything};
pub use disk::{Attached, Log, LogFile, OnDisk, RemoteFile, files};
pub use end::{end, why_not};
pub use forge::{
    Event, FileBytes, Forge, ForgeError, List, Listed, LogText, NewPull, NewRemark, NewReview, Opened, PullAt,
    RemoteRemark, RemoteReview, RemoteState, connect,
};
pub use gitea::{Gitea, Timeouts};
pub use link::{PullLink, parse_link};
pub use protocol::{Check, CheckState, Checks};
pub use pull::{merge_remote, pull_id};
