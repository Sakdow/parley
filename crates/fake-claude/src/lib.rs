//! A false `claude` for the tests and the demonstrations.
//!
//! The binary `fake-claude` takes the flags of `claude -p` and speaks the same stream, so the engine does not see the
//! difference. It calls no model. A [`Scenario`] says what it does for each message. Without a scenario, it repeats the
//! message.
//!
//! A test makes a [`Fake`] with a scenario, starts [`bin_path`] with [`Fake::env`], then reads what the program received
//! with [`Fake::received`]. The stream follows the recordings of `crates/claude/tests/sessions`.

mod control;
mod harness;
mod hooks;
mod mcp;
mod options;
mod play;
mod scenario;
mod tools;
mod world;

pub use harness::{Fake, bin_path};
pub use scenario::{Action, Scenario, Turn, edit_file, mcp, run, tool, write_file};

/// The version that `--version` gives.
pub const VERSION: &str = "2.1.348";
/// The path of the scenario, as JSON.
pub const SCENARIO_VAR: &str = "FAKE_CLAUDE_SCENARIO";
/// Where the program writes its arguments and all that it receives.
pub const LOG_VAR: &str = "FAKE_CLAUDE_LOG";

/// The program. `args` is without the name of the program. Returns the exit code.
pub fn main(args: &[String]) -> i32 {
    if args.iter().any(|arg| arg == "--version" || arg == "-v") {
        println!("{VERSION} (Claude Code)");
        return 0;
    }
    let scenario = match std::env::var_os(SCENARIO_VAR).map(Scenario::read).transpose() {
        Ok(scenario) => scenario.unwrap_or_default(),
        Err(error) => {
            eprintln!("The scenario is not readable: {error}");
            return 2;
        }
    };
    play::play(options::Options::parse(args), scenario)
}
