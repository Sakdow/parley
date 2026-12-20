//! The connected clients. A change is encoded one time for all of them, and a slow window never stops the engine.

use protocol::{
    ProcessMemory,
    wire::{ClientKind, FromEngine, encode},
};
use std::{
    collections::HashMap,
    sync::{
        Arc, Condvar, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, AtomicUsize, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

pub type ClientId = u64;

/// A window that has more frames to read is late. It asks for a snapshot instead.
const MAX_WAITING: usize = 4_096;

#[derive(Default)]
pub struct Hub {
    clients: Mutex<HashMap<ClientId, Client>>,
    next: AtomicU64,
    /// When the user closed the last window. A window that is lost without its count of zero leaves it empty.
    closed: Mutex<Option<Instant>>,
    /// The outboxes that a thread still reads, and the signal that one ended.
    outboxes: Arc<(Mutex<usize>, Condvar)>,
}

struct Client {
    frames: mpsc::Sender<Arc<[u8]>>,
    waiting: Arc<AtomicUsize>,
    kind: ClientKind,
    /// The windows that a window client has open.
    windows: u32,
    /// The last measure of a window client.
    memory: Option<ProcessMemory>,
    follows: bool,
    active: bool,
}

impl Client {
    fn push(&self, frame: Arc<[u8]>) {
        self.waiting.fetch_add(1, Ordering::Relaxed);
        let _ = self.frames.send(frame);
    }
}

/// The frames that a client must still read.
pub struct Outbox {
    frames: mpsc::Receiver<Arc<[u8]>>,
    waiting: Arc<AtomicUsize>,
    open: Arc<(Mutex<usize>, Condvar)>,
}

impl Drop for Outbox {
    fn drop(&mut self) {
        let (count, ended) = &*self.open;
        *count.lock().unwrap_or_else(PoisonError::into_inner) -= 1;
        ended.notify_all();
    }
}

impl Outbox {
    /// Waits for a frame, then puts in `buffer` all that is ready. `false` when the client is gone.
    pub fn fill(&self, buffer: &mut Vec<u8>) -> bool {
        const ENOUGH: usize = 256 * 1024;
        buffer.clear();
        let Ok(first) = self.frames.recv() else { return false };
        buffer.extend_from_slice(&first);
        let mut taken = 1;
        while buffer.len() < ENOUGH
            && let Ok(frame) = self.frames.try_recv()
        {
            buffer.extend_from_slice(&frame);
            taken += 1;
        }
        self.waiting.fetch_sub(taken, Ordering::Relaxed);
        true
    }
}

impl Hub {
    fn clients(&self) -> MutexGuard<'_, HashMap<ClientId, Client>> {
        self.clients.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn add(&self, kind: ClientKind) -> (ClientId, Outbox) {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (frames, outbox) = mpsc::channel();
        let waiting = Arc::<AtomicUsize>::default();
        let client =
            Client { frames, waiting: waiting.clone(), kind, windows: 1, memory: None, follows: false, active: false };
        self.clients().insert(id, client);
        self.count();
        *self.outboxes.0.lock().unwrap_or_else(PoisonError::into_inner) += 1;
        (id, Outbox { frames: outbox, waiting, open: self.outboxes.clone() })
    }

    /// `true` when the client was a window process with windows open. Its user did not close it, so it stopped.
    pub fn remove(&self, id: ClientId) -> bool {
        let gone = self.clients().remove(&id);
        self.count();
        gone.is_some_and(|client| client.kind == ClientKind::Window && client.windows > 0)
    }

    /// The frames that wait, such as the build that takes the data, reach the clients before the engine ends. A client
    /// that does not read has `limit` for it.
    pub fn remove_all(&self, limit: Duration) {
        self.clients().clear();
        let (count, ended) = &*self.outboxes;
        let count = count.lock().unwrap_or_else(PoisonError::into_inner);
        drop(ended.wait_timeout_while(count, limit, |count| *count > 0));
    }

    pub fn send(&self, id: ClientId, frame: &FromEngine) {
        let frame: Arc<[u8]> = encode(frame).into();
        if let Some(client) = self.clients().get(&id) {
            client.push(frame);
        }
    }

    /// From now on, the client receives each broadcast.
    pub fn follow(&self, id: ClientId) {
        if let Some(client) = self.clients().get_mut(&id) {
            client.follows = true;
        }
    }

    pub fn broadcast(&self, frame: &FromEngine) {
        let mut clients = self.clients();
        if !clients.values().any(|client| client.follows) {
            return;
        }
        let bytes: Arc<[u8]> = encode(frame).into();
        for client in clients.values_mut().filter(|client| client.follows) {
            if client.waiting.load(Ordering::Relaxed) < MAX_WAITING {
                client.push(bytes.clone());
            } else {
                client.follows = false;
                client.push(encode(&FromEngine::Behind).into());
                tracing::warn!("a window is late and must ask for a snapshot");
            }
        }
    }

    pub fn set_windows(&self, id: ClientId, count: u32) {
        if let Some(client) = self.clients().get_mut(&id) {
            client.windows = count;
        }
        if self.count() == 0 {
            self.closed().get_or_insert_with(Instant::now);
        }
    }

    /// The time since the user closed the last window. `None` while a window is open, and after a window is lost.
    pub fn closed_for(&self) -> Option<Duration> {
        self.closed().map(|closed| closed.elapsed())
    }

    /// The open windows. Forgets the closing time when a window opens.
    fn count(&self) -> u32 {
        let count = self.windows();
        if count > 0 {
            *self.closed() = None;
        }
        count
    }

    fn closed(&self) -> MutexGuard<'_, Option<Instant>> {
        self.closed.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn set_memory(&self, id: ClientId, memory: ProcessMemory) {
        if let Some(client) = self.clients().get_mut(&id) {
            client.memory = Some(memory);
        }
    }

    /// The memory of all the window processes. `None` before the first measure.
    pub fn window_memory(&self) -> Option<ProcessMemory> {
        let clients = self.clients();
        let measures = clients.values().filter(|client| client.kind == ClientKind::Window);
        let mut measures = measures.filter_map(|client| client.memory.as_ref()).peekable();
        measures.peek()?;
        let mut total = ProcessMemory::default();
        for measure in measures {
            total.peak_bytes += measure.peak_bytes;
            for (kind, bytes) in &measure.kinds {
                match total.kinds.iter_mut().find(|(known, _)| known == kind) {
                    Some((_, sum)) => *sum += bytes,
                    None => total.kinds.push((*kind, *bytes)),
                }
            }
        }
        Some(total)
    }

    pub fn focus(&self, id: ClientId, active: bool) {
        if let Some(client) = self.clients().get_mut(&id) {
            client.active = active;
        }
    }

    /// The user looks at a window of the app.
    pub fn is_watched(&self) -> bool {
        self.clients().values().any(|client| client.active)
    }

    pub fn windows(&self) -> u32 {
        self.clients().values().filter(|client| client.kind == ClientKind::Window).map(|client| client.windows).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::{wire::decode, *};

    fn live(number: u32) -> FromEngine {
        FromEngine::Live(Live::Text { thread: "a".into(), turn: "t".into(), text: number.to_string() })
    }

    fn read(outbox: &Outbox) -> Vec<FromEngine> {
        let mut buffer = Vec::new();
        outbox.fill(&mut buffer);
        buffer.split_inclusive(|byte| *byte == b'\n').map(|line| decode(line).unwrap()).collect()
    }

    #[test]
    fn the_last_frames_reach_a_slow_client_before_the_end() {
        let hub = Hub::default();
        let (window, outbox) = hub.add(ClientKind::Window);
        hub.follow(window);
        hub.broadcast(&live(1));
        let start = Instant::now();
        let reader = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            let mut all = Vec::new();
            let mut buffer = Vec::new();
            while outbox.fill(&mut buffer) {
                all.extend_from_slice(&buffer);
            }
            all
        });
        hub.remove_all(Duration::from_secs(5));
        let waited = start.elapsed();
        assert!(waited >= Duration::from_millis(100) && waited < Duration::from_secs(5), "{waited:?}");
        assert_eq!(decode::<FromEngine>(&reader.join().unwrap()).unwrap(), live(1));
    }

    #[test]
    fn a_client_receives_only_what_it_follows() {
        let hub = Hub::default();
        let (window, outbox) = hub.add(ClientKind::Window);
        hub.broadcast(&live(1));
        hub.follow(window);
        hub.broadcast(&live(2));
        hub.broadcast(&live(3));
        assert_eq!(read(&outbox), [live(2), live(3)]);
    }

    #[test]
    fn a_late_window_asks_for_a_snapshot_and_does_not_fill_the_memory() {
        let hub = Hub::default();
        let (late, outbox) = hub.add(ClientKind::Window);
        hub.follow(late);
        for number in 0..MAX_WAITING as u32 + 100 {
            hub.broadcast(&live(number));
        }
        assert_eq!(outbox.waiting.load(Ordering::Relaxed), MAX_WAITING + 1);
        let mut last = None;
        while outbox.waiting.load(Ordering::Relaxed) > 0 {
            last = read(&outbox).pop();
        }
        assert_eq!(last, Some(FromEngine::Behind));
    }

    #[test]
    fn a_client_counts_the_windows_it_says_it_has() {
        let hub = Hub::default();
        let (first, _one) = hub.add(ClientKind::Window);
        let (_second, _two) = hub.add(ClientKind::Window);
        assert_eq!(hub.windows(), 2);
        hub.set_windows(first, 3);
        assert_eq!(hub.windows(), 4);
        hub.remove(first);
        assert_eq!(hub.windows(), 1);
    }

    #[test]
    fn only_a_window_that_the_user_closes_starts_the_stop() {
        let hub = Hub::default();
        let (lost, _one) = hub.add(ClientKind::Window);
        assert!(hub.remove(lost), "it left with a window open");
        assert_eq!(hub.closed_for(), None, "a window that crashes stops nothing");
        let (window, _two) = hub.add(ClientKind::Window);
        hub.set_windows(window, 0);
        assert!(hub.closed_for().is_some());
        assert!(!hub.remove(window), "the user closed it");
        assert!(hub.closed_for().is_some(), "then the program of the window quits");
        let (_again, _three) = hub.add(ClientKind::Window);
        assert_eq!(hub.closed_for(), None, "a new window keeps the engine");
        let (tool, _four) = hub.add(ClientKind::Tool);
        assert!(!hub.remove(tool), "only a window is lost");
    }

    #[test]
    fn the_engine_knows_if_the_user_looks_at_the_app() {
        let hub = Hub::default();
        let (window, _outbox) = hub.add(ClientKind::Window);
        assert!(!hub.is_watched());
        hub.focus(window, true);
        assert!(hub.is_watched());
        hub.remove(window);
        assert!(!hub.is_watched());
    }
}
