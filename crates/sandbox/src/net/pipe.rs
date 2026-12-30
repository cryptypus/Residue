//! The two directions of a connection, between the thread of the network and the one that talks.

use std::{collections::VecDeque, io::{self, Read, Write}, sync::{Arc, Condvar, Mutex}, time::Duration};

const ROOM: usize = 256 << 10;

#[derive(Default)]
pub(crate) struct Half {
    state: Mutex<(VecDeque<u8>, bool)>,
    changed: Condvar,
}

impl Half {
    pub(crate) fn room(&self) -> usize {
        self.state.lock().map_or(0, |state| ROOM.saturating_sub(state.0.len()))
    }

    pub(crate) fn put(&self, bytes: &[u8]) {
        if let Ok(mut state) = self.state.lock() {
            state.0.extend(bytes);
            self.changed.notify_all();
        }
    }

    pub(crate) fn close(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.1 = true;
            self.changed.notify_all();
        }
    }

    /// Gives waiting bytes to `use_them`, which says how many it took. True if there will never be more.
    pub(crate) fn drain(&self, use_them: impl FnOnce(&[u8]) -> usize) -> bool {
        let Ok(mut state) = self.state.lock() else { return true };
        if !state.0.is_empty() {
            let count = use_them(state.0.as_slices().0);
            state.0.drain(..count);
            self.changed.notify_all();
        }
        state.1 && state.0.is_empty()
    }
}

pub(crate) struct Pipe {
    pub(crate) input: Arc<Half>,
    pub(crate) output: Arc<Half>,
    /// How long reading waits.
    pub(crate) patience: Duration,
}

impl Read for Pipe {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let state = self.input.state.lock().map_err(|_| io::ErrorKind::BrokenPipe)?;
        let (mut state, _) = self.input.changed.wait_timeout_while(state, self.patience, |(bytes, is_closed)| bytes.is_empty() && !*is_closed).map_err(|_| io::ErrorKind::BrokenPipe)?;
        if state.0.is_empty() && !state.1 {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        state.0.read(buffer)
    }
}

impl Write for Pipe {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let state = self.output.state.lock().map_err(|_| io::ErrorKind::BrokenPipe)?;
        let (mut state, _) = self.output.changed.wait_timeout_while(state, Duration::from_secs(60), |(waiting, is_closed)| waiting.len() >= ROOM && !*is_closed).map_err(|_| io::ErrorKind::BrokenPipe)?;
        if state.1 || state.0.len() >= ROOM {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        let count = bytes.len().min(ROOM - state.0.len());
        state.0.extend(&bytes[..count]);
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for Pipe {
    fn drop(&mut self) {
        self.input.close();
        self.output.close();
    }
}
