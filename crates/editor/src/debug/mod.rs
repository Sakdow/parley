//! A client for the debug adapters of Go, Python and JavaScript.
//!
//! [`missing`] says what to install first. [`Debugger::start`] builds and runs a program or a test. The receiver gets a
//! whole `protocol::DebugState` after each change and closes at the end of the program. The last state holds the output.

mod connection;
mod driver;
mod plan;

pub use plan::{Adapter, missing};

use crate::{Root, Toolbox};
use anyhow::{Context, Result, anyhow};
use driver::{Driver, Order};
use protocol::{DebugState, DebugVariable, TestCase};
use std::{collections::BTreeMap, sync::Arc};
use tokio::{
    sync::{Notify, mpsc, oneshot},
    task::JoinHandle,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Test(TestCase),
    /// The path of a file. Go runs the package of the file.
    Program(String),
}

/// One debug session. A drop stops it.
pub struct Debugger {
    orders: mpsc::UnboundedSender<Order>,
    stop: Arc<Notify>,
    work: JoinHandle<()>,
}

impl Debugger {
    /// Starts the adapter and returns before the build ends. `breakpoints` are lines by file.
    #[tracing::instrument(skip_all)]
    pub async fn start(
        tools: &Toolbox,
        root: &Root,
        target: &Target,
        breakpoints: &BTreeMap<String, Vec<u32>>,
    ) -> Result<(Self, mpsc::UnboundedReceiver<DebugState>)> {
        let plan = plan::plan(tools, root, target).await?;
        let (sender, states) = mpsc::unbounded_channel();
        let (orders, inbox) = mpsc::unbounded_channel();
        let stop = Arc::new(Notify::new());
        let driver = Driver::start(tools, root.clone(), plan, breakpoints.clone(), sender).await?;
        let work = tokio::spawn(driver.run(inbox, stop.clone()));
        Ok((Self { orders, stop, work }, states))
    }

    /// Replaces the breakpoints of one file. An empty list removes them.
    pub fn breakpoints(&self, path: &str, lines: Vec<u32>) {
        self.send(Order::Breakpoints(path.to_owned(), lines));
    }

    pub fn resume(&self) {
        self.send(Order::Move("continue"));
    }

    pub fn step_over(&self) {
        self.send(Order::Move("next"));
    }

    pub fn step_in(&self) {
        self.send(Order::Move("stepIn"));
    }

    pub fn step_out(&self) {
        self.send(Order::Move("stepOut"));
    }

    pub fn pause(&self) {
        self.send(Order::Pause);
    }

    /// Shows the variables of another frame of the stack.
    pub fn select_frame(&self, frame: i64) {
        self.send(Order::Frame(frame));
    }

    /// Reads the children of `DebugVariable::children`. The next state also shows them after their parent, under their
    /// full name: `cart.items`, `cart.items[0]`.
    pub async fn expand(&self, variable: i64) -> Result<Vec<DebugVariable>> {
        let (sender, answer) = oneshot::channel();
        self.send(Order::Expand(variable, sender));
        answer
            .await
            .map_err(|_| anyhow!("The program does not run any more."))?
            .context("The variable is not readable.")
    }

    /// Ends the program, then the adapter.
    pub async fn stop(mut self) {
        self.stop.notify_one();
        let _ = (&mut self.work).await;
    }

    fn send(&self, order: Order) {
        let _ = self.orders.send(order);
    }
}

impl Drop for Debugger {
    fn drop(&mut self) {
        self.stop.notify_one();
    }
}
