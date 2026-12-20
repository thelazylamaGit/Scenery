//! What the graph sees of a closure that follows signals: which it read,
//! and where to queue it when one changes. After zgui's sinks.

use std::mem;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use reactive_graph::graph::{
    AnySource, AnySubscriber, ReactiveNode, Source, Subscriber,
    WithObserver,
};

/// A source has changed for certain, so there's no need to ask them.
const DIRTY: u8 = 1 << 0;
/// It is in the queue, or gone, and so not to be put there.
const QUEUED: u8 = 1 << 1;

/// The closures waiting to run, by what names them.
#[derive(Debug)]
pub(crate) struct Queue<K>(Mutex<Vec<K>>);

impl<K> Default for Queue<K> {
    fn default() -> Self {
        Self(Mutex::new(Vec::new()))
    }
}

impl<K> Queue<K> {
    pub(crate) fn is_empty(&self) -> bool {
        lock(&self.0).is_empty()
    }

    /// Moves all waiting to `into`, which must be empty and whose
    /// allocation the queue takes in turn.
    pub(crate) fn take(&self, into: &mut Vec<K>) {
        debug_assert!(into.is_empty(), "what it holds would be lost");
        mem::swap(&mut *lock(&self.0), into);
    }
}

/// `mutex`'s value, also after a panic while it was held: nothing here
/// leaves it half changed.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The graph's side of one closure, named `key` in `queue`. Signals hold
/// it weakly, and it holds nothing of the closure, which needn't be
/// `Send` as the graph asks of this.
#[derive(Debug)]
struct Node<K> {
    state: AtomicU8,
    key: K,
    queue: Arc<Queue<K>>,
    /// What the last run read.
    sources: Mutex<Vec<AnySource>>,
}

/// A closure's place in the graph, which it leaves when dropped.
#[derive(Debug)]
pub(crate) struct Tracked<K: Copy + Send + Sync + 'static>(
    Arc<Node<K>>,
);

impl<K: Copy + Send + Sync + 'static> Tracked<K> {
    /// The place of a closure that is yet to run.
    pub(crate) fn new(key: K, queue: &Arc<Queue<K>>) -> Self {
        Self(Arc::new(Node {
            state: AtomicU8::new(DIRTY),
            key,
            queue: Arc::clone(queue),
            sources: Mutex::new(Vec::new()),
        }))
    }

    fn subscriber(&self) -> AnySubscriber {
        let node: Weak<Node<K>> = Arc::downgrade(&self.0);
        AnySubscriber(Arc::as_ptr(&self.0).addr(), node)
    }

    /// Queues the closure, if it isn't already.
    pub(crate) fn wake(&self) {
        self.0.mark(DIRTY);
    }

    /// Calls `f` if what it read last changed, and follows what it reads
    /// this time.
    pub(crate) fn run<T>(&self, f: impl FnOnce() -> T) -> Option<T> {
        // Still as queued while asking, as a memo that changed marks it.
        let changed = self.0.update_if_necessary();
        // Not while it runs, so that a signal it sets queues it again.
        self.0.state.fetch_and(!(DIRTY | QUEUED), Ordering::AcqRel);
        if !changed {
            return None;
        }
        let subscriber = self.subscriber();
        self.0.clear_sources(&subscriber);
        Some(subscriber.with_observer(f))
    }
}

impl<K: Copy + Send + Sync + 'static> Drop for Tracked<K> {
    fn drop(&mut self) {
        self.0.state.fetch_or(QUEUED, Ordering::AcqRel);
        self.0.clear_sources(&self.subscriber());
    }
}

impl<K: Copy> Node<K> {
    fn mark(&self, how: u8) {
        let before =
            self.state.fetch_or(how | QUEUED, Ordering::AcqRel);
        if before & QUEUED == 0 {
            lock(&self.queue.0).push(self.key);
        }
    }
}

impl<K: Copy> ReactiveNode for Node<K> {
    fn mark_dirty(&self) {
        self.mark(DIRTY);
    }

    fn mark_check(&self) {
        self.mark(0);
    }

    /// Nothing follows it.
    fn mark_subscribers_check(&self) {}

    /// Whether anything it read changed, working memos out on the way.
    fn update_if_necessary(&self) -> bool {
        let before = self.state.fetch_and(!DIRTY, Ordering::AcqRel);
        if before & DIRTY != 0 {
            return true;
        }
        // Not held while a memo is asked, which can mark this again.
        let source = |at| lock(&self.sources).get(at).cloned();
        (0..)
            .map_while(source)
            .any(|source| source.update_if_necessary())
    }
}

impl<K: Copy> Subscriber for Node<K> {
    fn add_source(&self, source: AnySource) {
        let mut sources = lock(&self.sources);
        if !sources.contains(&source) {
            sources.push(source);
        }
    }

    fn clear_sources(&self, subscriber: &AnySubscriber) {
        let mut sources = mem::take(&mut *lock(&self.sources));
        for source in sources.drain(..) {
            source.remove_subscriber(subscriber);
        }
        // Handed back for its allocation, for what is read next.
        *lock(&self.sources) = sources;
    }
}
