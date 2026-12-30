//! The stop of the subagents that work in the background.

use super::{Sessions, failed};
use protocol::{Refusal, ThreadId};

impl Sessions {
    pub async fn stop_agents(&self, thread: &ThreadId, only: Option<&str>) -> Result<(), Refusal> {
        let Some(slot) = self.known(thread) else { return Ok(()) };
        let (session, agents) = {
            let inner = slot.inner();
            (inner.running.as_ref().map(|running| running.session.clone()), inner.agents.clone())
        };
        let Some(session) = session else { return Ok(()) };
        let is_wanted = |call: &Option<String>| only.is_none() || call.as_deref() == only;
        for (task, _) in agents.into_iter().filter(|(_, call)| is_wanted(call)) {
            // One that just ended does not keep the others at work.
            match session.stop_task(&task).await {
                Err(error @ (claude::Error::Gone | claude::Error::Refused(_))) => tracing::info!(%error, "no stop"),
                stopped => stopped.map_err(failed)?,
            }
        }
        Ok(())
    }
}
