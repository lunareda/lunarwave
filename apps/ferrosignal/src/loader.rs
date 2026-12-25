// SPDX-License-Identifier: GPL-3.0-or-later
//! Reading files off the window's thread, so a large file never freezes the window.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use ferrosignal::WaveformDataset;

use crate::document::FileStamp;
use crate::formats::{corner_label_for, open_dataset};
use crate::session::{Session, load_session};

/// What a finished read is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadPurpose {
    /// A new tab.
    Open,
    /// Plots added to the tab with this id.
    Overlay { doc: u64 },
    /// New contents for the tab with this id, after the file changed.
    Reload { doc: u64 },
}

/// One file read on the loader's thread.
#[derive(Debug)]
pub struct Loaded {
    pub purpose: LoadPurpose,
    pub path: PathBuf,
    /// The stamp taken before reading, so a write during the read is seen next time.
    pub stamp: Option<FileStamp>,
    pub result: Result<WaveformDataset, String>,
    /// The saved view next to the file, for a new tab.
    pub session: Option<Session>,
    /// A saved view that could not be read; the file still opens.
    pub session_error: Option<String>,
}

/// Runs reads on threads and hands back what they found.
pub struct Loader {
    tx: Sender<Loaded>,
    rx: Receiver<Loaded>,
    pending: Vec<(LoadPurpose, PathBuf)>,
    /// Read on the calling thread; tests use this.
    inline: bool,
    wake: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl Loader {
    #[must_use]
    pub fn new(inline: bool) -> Self {
        let (tx, rx) = channel();
        Self {
            tx,
            rx,
            pending: Vec::new(),
            inline,
            wake: None,
        }
    }

    /// Called from the reading thread when a result is ready, to wake the window.
    pub fn set_wake(&mut self, wake: impl Fn() + Send + Sync + 'static) {
        self.wake = Some(Arc::new(wake));
    }

    /// Whether a read of `path` for `purpose` is already under way.
    #[must_use]
    pub fn is_pending(&self, purpose: &LoadPurpose, path: &PathBuf) -> bool {
        self.pending.iter().any(|(p, q)| p == purpose && q == path)
    }

    #[must_use]
    pub fn busy(&self) -> bool {
        !self.pending.is_empty()
    }

    /// Start reading `path`.
    pub fn start(&mut self, purpose: LoadPurpose, path: PathBuf) {
        if self.is_pending(&purpose, &path) {
            return;
        }
        self.pending.push((purpose.clone(), path.clone()));
        if self.inline {
            let _ = self.tx.send(read(purpose, path));
            return;
        }
        let tx = self.tx.clone();
        let wake = self.wake.clone();
        let spawned = std::thread::Builder::new()
            .name("ferrosignal-read".to_owned())
            .spawn({
                let purpose = purpose.clone();
                let path = path.clone();
                move || {
                    let loaded = std::panic::catch_unwind(|| read(purpose.clone(), path.clone()))
                        .unwrap_or_else(|_| {
                            failed(purpose, path, "the reader stopped unexpectedly")
                        });
                    let _ = tx.send(loaded);
                    if let Some(w) = wake {
                        w();
                    }
                }
            });
        if let Err(e) = spawned {
            let _ = self.tx.send(failed(
                purpose,
                path,
                &format!("cannot start a reader: {e}"),
            ));
        }
    }

    /// Reads that finished since the last call.
    pub fn poll(&mut self) -> Vec<Loaded> {
        let done: Vec<Loaded> = self.rx.try_iter().collect();
        for item in &done {
            if let Some(pos) = self
                .pending
                .iter()
                .position(|(p, q)| *p == item.purpose && *q == item.path)
            {
                self.pending.remove(pos);
            }
        }
        done
    }

    /// Wait until every read has finished or `timeout` passes; for tests and the command line.
    pub fn wait(&mut self, timeout: Duration) -> Vec<Loaded> {
        let end = Instant::now() + timeout;
        let mut out = Vec::new();
        loop {
            out.extend(self.poll());
            if self.pending.is_empty() || Instant::now() >= end {
                return out;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

fn failed(purpose: LoadPurpose, path: PathBuf, reason: &str) -> Loaded {
    Loaded {
        purpose,
        stamp: None,
        result: Err(format!("{}: {reason}", path.display())),
        path,
        session: None,
        session_error: None,
    }
}

fn read(purpose: LoadPurpose, path: PathBuf) -> Loaded {
    let stamp = FileStamp::of(&path);
    let corner = match purpose {
        LoadPurpose::Overlay { .. } => Some(corner_label_for(&path)),
        _ => None,
    };
    let result = open_dataset(&path, corner).map_err(|e| e.to_string());
    let (session, session_error) = if purpose == LoadPurpose::Open && result.is_ok() {
        match load_session(&path) {
            Ok(s) => (s, None),
            Err(e) => (None, Some(e)),
        }
    } else {
        (None, None)
    };
    Loaded {
        purpose,
        path,
        stamp,
        result,
        session,
        session_error,
    }
}
