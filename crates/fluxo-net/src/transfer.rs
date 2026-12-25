use std::{
    fmt,
    io::{self, Read},
    sync::{Arc, Mutex, MutexGuard},
};

/// How far a message with files got on its way to the server. Clones follow the same one.
#[derive(Clone, Default)]
pub struct Transfer(Arc<Mutex<State>>);

#[derive(Default)]
struct State {
    sent: u64,
    /// 0 until it starts.
    total: u64,
    cancelled: bool,
}

impl State {
    fn percent(&self) -> Option<u8> {
        let done = (u128::from(self.sent) * 100).checked_div(self.total.into())?;
        Some(done as u8)
    }

    fn is_whole(&self) -> bool {
        self.total > 0 && self.sent >= self.total
    }
}

impl Transfer {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Nothing before it starts. 100 only when everything left.
    pub fn percent(&self) -> Option<u8> {
        self.state().percent()
    }

    /// Stops it, so the server never has a whole message to post. Returns false when everything
    /// already left, and then nothing changes.
    pub fn cancel(&self) -> bool {
        let mut state = self.state();
        if state.is_whole() {
            return false;
        }
        state.cancelled = true;
        true
    }

    /// Follows these bytes, and calls `moved` when the percentage changes.
    pub(crate) fn follow(
        &self,
        bytes: Box<dyn Read>,
        total: u64,
        moved: impl Fn() + 'static,
    ) -> Box<dyn Read> {
        self.state().total = total;
        Box::new(Followed {
            bytes,
            transfer: self.clone(),
            moved,
        })
    }
}

impl PartialEq for Transfer {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Transfer {}

impl fmt::Debug for Transfer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Transfer({:?})", self.percent())
    }
}

struct Followed<F> {
    bytes: Box<dyn Read>,
    transfer: Transfer,
    moved: F,
}

impl<F: Fn()> Read for Followed<F> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let count = self.bytes.read(into)?;
        let mut state = self.transfer.state();
        if state.cancelled {
            return Err(io::Error::other("cancelled"));
        }
        let before = state.percent();
        state.sent += count as u64;
        let changed = state.percent() != before;
        drop(state);
        if changed {
            (self.moved)();
        }
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use super::*;

    fn start(transfer: &Transfer) -> (Box<dyn Read>, Rc<Cell<u32>>) {
        let moves = Rc::new(Cell::new(0));
        let count = moves.clone();
        let bytes = Box::new(io::repeat(1).take(1000));
        let moved = move || count.set(count.get() + 1);
        (transfer.follow(bytes, 1000, moved), moves)
    }

    #[test]
    fn it_tells_each_new_percentage_once() {
        let transfer = Transfer::default();
        assert_eq!(transfer.percent(), None);
        let (mut bytes, moves) = start(&transfer);
        for _ in 0..4 {
            bytes.read_exact(&mut [0; 5]).unwrap();
        }
        assert_eq!((transfer.percent(), moves.get()), (Some(2), 2));
    }

    #[test]
    fn it_can_be_cancelled_until_the_last_byte_leaves() {
        let transfer = Transfer::default();
        let (mut bytes, _) = start(&transfer);
        bytes.read_exact(&mut [0; 999]).unwrap();
        assert!(transfer.cancel());
        assert!(bytes.read(&mut [0; 1]).is_err());

        let transfer = Transfer::default();
        let (mut bytes, _) = start(&transfer);
        bytes.read_exact(&mut [0; 1000]).unwrap();
        assert!(!transfer.cancel());
        assert_eq!(bytes.read(&mut [0; 1]).unwrap(), 0);

        let transfer = Transfer::default();
        assert!(transfer.cancel());
        assert!(start(&transfer).0.read(&mut [0; 1]).is_err());
    }
}
