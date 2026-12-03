//! The HUD layouts screen's disk work (ADR-0195): the requests it sends to the
//! `slam-hud-layouts` thread and the answers that come back. The update thread never
//! touches the store itself.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};

use slam_ui::hud_layout::LayoutElement;
use slam_ui::widgets::DropdownView;

use super::{LayoutEntry, LayoutId, LayoutStore, StoreError};

/// What the update thread asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    List,
    /// Copies `from` into a new layout named `name`.
    Duplicate {
        from: LayoutId,
        name: String,
    },
    Rename {
        id: LayoutId,
        name: String,
    },
    Delete(LayoutId),
    /// Writes `id` to a `.slamhud` file named after `title` (ADR-0197).
    Export {
        id: LayoutId,
        title: String,
    },
    /// Asks whether the skin `skin` in `dir` has a lazer HUD layout (ADR-0198).
    OfferLazer {
        dir: PathBuf,
        skin: String,
    },
    /// Imports the lazer HUD layout of the skin `skin` in `dir` as a new layout.
    ImportLazer {
        dir: PathBuf,
        skin: String,
    },
    /// Reads the results section of layout `id` (ADR-0199).
    Results(LayoutId),
}

/// What the thread answers.
#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    /// The layouts as they are now, and the one to select (the copy just made, the one just
    /// renamed).
    Listed {
        entries: Vec<LayoutEntry>,
        select: Option<LayoutId>,
    },
    /// The rename was refused: the name is taken.
    NameTaken,
    /// The layout was written to this file.
    Exported(PathBuf),
    /// The disk refused.
    Failed,
    /// The skin `skin` in `dir` has a lazer HUD layout to offer (ADR-0198).
    LazerOffer { dir: PathBuf, skin: String },
    /// The lazer layout was imported as `id`; the layouts as they are now.
    LazerImported {
        entries: Vec<LayoutEntry>,
        id: LayoutId,
    },
    /// The skin has no lazer HUD layout.
    NoLazerLayout,
    /// The lazer layout could not be imported.
    LazerFailed,
    /// The results section of layout `id`; stable's when it cannot be read (ADR-0199).
    Results {
        id: LayoutId,
        section: Vec<LayoutElement>,
    },
}

/// Does one request on `store`.
pub fn handle(store: &LayoutStore, request: Request) -> Reply {
    let select = match request {
        Request::List => None,
        Request::Duplicate { from, name } => match store.duplicate(&from, &name) {
            Ok(id) => Some(id),
            Err(e) => return failed(&e),
        },
        Request::Rename { id, name } => match store.rename(&id, &name) {
            Ok(()) => Some(id),
            Err(StoreError::NameTaken) => return Reply::NameTaken,
            Err(e) => return failed(&e),
        },
        Request::Delete(id) => match store.delete(&id) {
            Ok(()) => None,
            Err(e) => return failed(&e),
        },
        Request::Export { id, title } => {
            return match store.export(&id, &title, &store.exports_dir()) {
                Ok(path) => {
                    tracing::info!(path = %path.display(), "HUD layouts: exported `{id}`");
                    Reply::Exported(path)
                }
                Err(e) => failed(&e),
            };
        }
        Request::OfferLazer { dir, skin } => {
            return match super::lazer::find_file(&dir) {
                Some(_) => Reply::LazerOffer { dir, skin },
                None => Reply::NoLazerLayout,
            };
        }
        Request::Results(id) => {
            let section = super::migrate::resolve(Some(store), id.as_str()).results;
            return Reply::Results { id, section };
        }
        Request::ImportLazer { dir, skin } => {
            return match store.import_lazer(&dir, &skin) {
                Ok(id) => {
                    tracing::info!(%id, skin, "HUD layouts: imported the skin's lazer layout");
                    Reply::LazerImported {
                        entries: store.list(),
                        id,
                    }
                }
                Err(e) => {
                    tracing::warn!(skin, "HUD layouts: lazer layout import: {e}");
                    Reply::LazerFailed
                }
            };
        }
    };
    Reply::Listed {
        entries: store.list(),
        select,
    }
}

fn failed(e: &dyn std::fmt::Display) -> Reply {
    tracing::warn!("HUD layouts: {e}");
    Reply::Failed
}

/// Builds the settings' layout row dropdown for the player's own layouts `(id, name)`.
pub type LayoutDropdown = Box<dyn Fn(&[(String, String)]) -> DropdownView + Send>;

/// The draw thread's end of the layout row's dropdowns: the newest replaces the shown one.
pub struct LayoutViews {
    views: rtrb::Consumer<DropdownView>,
    old: rtrb::Producer<DropdownView>,
}

impl LayoutViews {
    /// The newest dropdown, if one arrived. Does not allocate.
    pub fn take(&mut self) -> Option<DropdownView> {
        let mut latest = None;
        while let Ok(view) = self.views.pop() {
            if let Some(older) = latest.replace(view) {
                self.give_back(older);
            }
        }
        latest
    }

    /// Hands a replaced dropdown back to the thread to free; with the ring full it is freed
    /// here.
    pub fn give_back(&mut self, view: DropdownView) {
        let _ = self.old.push(view);
    }
}

/// The thread's end of the dropdowns.
struct Dropdowns {
    build: LayoutDropdown,
    views: rtrb::Producer<DropdownView>,
    old: rtrb::Consumer<DropdownView>,
    /// The list the last dropdown was built for.
    built: Option<Vec<(String, String)>>,
}

impl Dropdowns {
    /// Sends a dropdown for the own layouts in `reply` if they changed; frees the returned
    /// ones.
    fn follow(&mut self, reply: &Reply) {
        while self.old.pop().is_ok() {}
        let (Reply::Listed { entries, .. } | Reply::LazerImported { entries, .. }) = reply else {
            return;
        };
        let own: Vec<(String, String)> = entries
            .iter()
            .filter(|e| !e.builtin)
            .map(|e| (e.id.as_str().to_owned(), e.name.clone()))
            .collect();
        if self.built.as_ref() == Some(&own) {
            return;
        }
        // A full ring loses it: the settings keep the older list until the next change.
        let _ = self.views.push((self.build)(&own));
        self.built = Some(own);
    }
}

/// The update thread's end.
pub struct LayoutsLink {
    requests: Option<Sender<Request>>,
    replies: Option<Receiver<Reply>>,
}

impl LayoutsLink {
    /// A link without a thread: requests go nowhere.
    pub fn none() -> LayoutsLink {
        LayoutsLink {
            requests: None,
            replies: None,
        }
    }

    /// Starts the `slam-hud-layouts` thread on `store` and returns the update thread's end
    /// and the draw thread's dropdowns. The thread ends once the link is dropped.
    pub fn spawn(
        store: LayoutStore,
        dropdown: LayoutDropdown,
    ) -> std::io::Result<(LayoutsLink, LayoutViews)> {
        let (request_tx, request_rx) = channel::<Request>();
        let (reply_tx, reply_rx) = channel::<Reply>();
        let (views_tx, views) = rtrb::RingBuffer::new(4);
        let (old, old_rx) = rtrb::RingBuffer::new(8);
        let mut dropdowns = Dropdowns {
            build: dropdown,
            views: views_tx,
            old: old_rx,
            built: None,
        };
        std::thread::Builder::new()
            .name("slam-hud-layouts".into())
            .spawn(move || {
                while let Ok(request) = request_rx.recv() {
                    let reply = handle(&store, request);
                    dropdowns.follow(&reply);
                    if reply_tx.send(reply).is_err() {
                        break;
                    }
                }
            })?;
        Ok((
            LayoutsLink {
                requests: Some(request_tx),
                replies: Some(reply_rx),
            },
            LayoutViews { views, old },
        ))
    }

    pub fn is_running(&self) -> bool {
        self.requests.is_some()
    }

    pub fn send(&self, request: Request) {
        if let Some(tx) = &self.requests {
            let _ = tx.send(request);
        }
    }

    pub fn poll(&self) -> Option<Reply> {
        self.replies.as_ref()?.try_recv().ok()
    }
}

#[cfg(test)]
mod tests;
