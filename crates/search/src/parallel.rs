use std::sync::atomic::{AtomicUsize, Ordering};

/// More threads only wait for the disk.
const MAX_THREADS: usize = 12;
const MIN_ITEMS: usize = 4;

/// Does the work for the items on several threads and gives the results in the order of the items. The threads take the
/// items in order, so after a stop the results are complete up to the last one taken.
pub(crate) fn map<T: Sync, S, R: Send>(
    items: &[T],
    stop: impl Fn() -> bool + Sync,
    state: impl Fn() -> S + Sync,
    work: impl Fn(&mut S, &T) -> Option<R> + Sync,
) -> Vec<(usize, R)> {
    let next = AtomicUsize::new(0);
    let run = || {
        let (mut state, mut results) = (state(), Vec::new());
        while !stop() {
            let index = next.fetch_add(1, Ordering::Relaxed);
            let Some(item) = items.get(index) else { break };
            results.extend(work(&mut state, item).map(|result| (index, result)));
        }
        results
    };
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    let threads = cores.min(MAX_THREADS).min(items.len() / MIN_ITEMS);
    if threads < 2 {
        return run();
    }
    let mut results: Vec<_> = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..threads).map(|_| scope.spawn(run)).collect();
        let join = |thread: std::thread::ScopedJoinHandle<'_, _>| {
            thread.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))
        };
        threads.into_iter().flat_map(join).collect()
    });
    results.sort_unstable_by_key(|(index, _)| *index);
    results
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn results_keep_the_order_of_the_items() {
        let items: Vec<usize> = (0..1_000).collect();
        let even = map(&items, || false, || (), |_, item| (item % 2 == 0).then_some(*item));
        assert_eq!(even.len(), 500);
        assert!(even.iter().zip((0..).step_by(2)).all(|(result, item)| *result == (item, item)));
        assert!(map(&[] as &[usize], || false, || (), |_, item| Some(*item)).is_empty());
    }

    #[test]
    fn a_stop_leaves_no_hole() {
        let done = AtomicUsize::new(0);
        let items: Vec<usize> = (0..10_000).collect();
        let stop = || done.load(Ordering::Relaxed) >= 100;
        let results = map(
            &items,
            stop,
            || (),
            |_, item| {
                done.fetch_add(1, Ordering::Relaxed);
                Some(*item)
            },
        );
        assert!((100..10_000).contains(&results.len()));
        assert!(results.iter().enumerate().all(|(position, (index, _))| position == *index));
    }
}
