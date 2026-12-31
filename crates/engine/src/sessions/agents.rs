//! The stop of what works in the background.

use super::{Sessions, failed};
use claude::BackgroundTask;
use protocol::{Refusal, ThreadId};

impl Sessions {
    /// Stops all the subagents, or the subagent or the command that `only` started.
    pub async fn stop_agents(&self, thread: &ThreadId, only: Option<&str>) -> Result<(), Refusal> {
        let Some(slot) = self.known(thread) else { return Ok(()) };
        let (session, tasks) = {
            let inner = slot.inner();
            (inner.running.as_ref().map(|running| running.session.clone()), inner.tasks.clone())
        };
        let Some(session) = session else { return Ok(()) };
        let is_wanted = |task: &BackgroundTask| match only {
            Some(call) => task.call.as_deref() == Some(call),
            None => task.is_agent(),
        };
        for task in tasks.into_iter().filter(is_wanted) {
            // One that just ended does not keep the others at work.
            match session.stop_task(&task.id).await {
                Err(error @ (claude::Error::Gone | claude::Error::Refused(_))) => tracing::info!(%error, "no stop"),
                stopped => stopped.map_err(failed)?,
            }
        }
        Ok(())
    }
}
