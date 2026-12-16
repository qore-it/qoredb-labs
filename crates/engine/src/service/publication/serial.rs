//! Order mutex acquisition, not the work inside the critical section.
use super::*;
use std::sync::MutexGuard;

#[derive(Default)]
pub(super) struct Admission(Mutex<Option<Receiver<()>>>);

struct Turn {
    prior: Option<Receiver<()>>,
    ready: SyncSender<()>,
}

impl Admission {
    fn reserve(&self) -> Result<Turn> {
        let (ready, wait) = mpsc::sync_channel(1);
        let prior = self
            .0
            .lock()
            .map_err(|_| Error::NeedsRecovery)?
            .replace(wait);
        Ok(Turn { prior, ready })
    }
}

impl Turn {
    fn lock(self, writer: &Writer) -> Result<MutexGuard<'_, Store>> {
        if let Some(prior) = self.prior {
            prior.recv().map_err(|_| Error::NeedsRecovery)?;
        }
        let guard = writer.lock().map_err(|_| Error::NeedsRecovery)?;
        self.ready.send(()).map_err(|_| Error::NeedsRecovery)?;
        Ok(guard)
    }
}

pub(super) fn acquire<'a>(
    gate: Option<&Admission>,
    writer: &'a Writer,
) -> Result<MutexGuard<'a, Store>> {
    match gate {
        None => writer.lock().map_err(|_| Error::NeedsRecovery),
        Some(gate) => gate.reserve()?.lock(writer),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::StoreOptions;

    #[test]
    fn a_serial_reader_cannot_be_overtaken_by_the_next_publication() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::create(dir.path().join("db"), StoreOptions::default()).unwrap();
        let writer = Arc::new(Mutex::new(store));
        let order = Admission::default();
        let mut first = acquire(Some(&order), &writer).unwrap();
        let read = order.reserve().unwrap();
        let publish = order.reserve().unwrap();
        let w = writer.clone();
        let later = thread::spawn(move || {
            let mut store = publish.lock(&w).unwrap();
            store
                .commit(&super::super::tests::put("next", "two"))
                .unwrap()
        });
        first
            .commit(&super::super::tests::put("initial", "one"))
            .unwrap();
        drop(first);
        let selected = read.lock(&writer).unwrap();
        assert_eq!(selected.info().unwrap().head, 1);
        assert!(writer.try_lock().is_err());
        drop(selected);
        assert_eq!(later.join().unwrap().sequence, 2);
        assert_eq!(
            acquire(Some(&order), &writer).unwrap().info().unwrap().head,
            2
        );
    }

    #[test]
    fn missing_predecessor_fails_closed_and_does_not_strand_successors() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::create(dir.path().join("db"), Default::default()).unwrap();
        let writer = Arc::new(Mutex::new(store));
        let gate = Admission::default();
        let first = gate.reserve().unwrap();
        let second = gate.reserve().unwrap();
        let third = gate.reserve().unwrap();
        drop(first);
        assert!(matches!(second.lock(&writer), Err(Error::NeedsRecovery)));
        assert!(matches!(third.lock(&writer), Err(Error::NeedsRecovery)));
        assert_eq!(writer.lock().unwrap().info().unwrap().head, 0);
    }
}
