//! The HUD layouts screen's disk work (ADR-0195): the requests it sends to the
//! `slam-hud-layouts` thread and the answers that come back. The update thread never
//! touches the store itself.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};

use slam_ui::hud_layout::{HudLayout, LayoutElement};
use slam_ui::widgets::DropdownView;

use super::sprites::SkinRef;
use super::{LayoutEntry, LayoutId, LayoutStore, StoreError};

/// What the update thread asks for.
#[derive(Debug, Clone, PartialEq)]
pub enum Request {
    List,
    /// Copies `from` into a new layout named `name`.
    Duplicate {
        from: LayoutId,
        name: String,
        /// The skin the skin's own layout is read from (ADR-0252).
        skin: SkinRef,
        /// Takes the skin's sprites along, so the copy does not change with the skin.
        sprites: bool,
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
        /// As in [`Request::Duplicate`]; its sprites go in the file.
        skin: SkinRef,
    },
    /// Asks what the lazer layout of the skin in this folder is.
    Describe(Option<PathBuf>),
    /// Asks whether the skin `skin` in `dir` has a lazer HUD layout (ADR-0198).
    OfferLazer {
        dir: PathBuf,
        skin: String,
    },
    /// Reads the results section of layout `id` (ADR-0199).
    Results(LayoutId),
    /// Reads layout `id` for the editor.
    Open {
        id: LayoutId,
        /// As in [`Request::Duplicate`].
        skin: SkinRef,
    },
    /// Saves the elements edited in the editor.
    Save(Save),
    /// The images of the skin the editor offers.
    Images(SkinRef),
    /// Copies the image `element` shows with `skin` into layout `id` for the element
    /// `number` in the editor, pasted there.
    BringImage {
        id: LayoutId,
        number: u32,
        element: Box<LayoutElement>,
        skin: SkinRef,
    },
    /// Copies the player's image into layout `id`: for the element `number` in the editor,
    /// or a new one at `at` of the canvas.
    AddImage {
        id: LayoutId,
        file: PathBuf,
        number: Option<u32>,
        at: Option<[f32; 2]>,
    },
    /// Copies the sprite folder `folder` of layout `from` into layout `id` for the element
    /// `number` in the editor.
    CopySprites {
        id: LayoutId,
        number: u32,
        from: LayoutId,
        folder: String,
    },
    /// Copies the skin's sprites of `element`, `number` in the editor, into layout `id`.
    TakeSprites {
        id: LayoutId,
        number: u32,
        element: Box<LayoutElement>,
        skin: SkinRef,
    },
}

/// Where the editor saves, with the gameplay elements to save (ADR-0252).
#[derive(Debug, Clone, PartialEq)]
pub enum Save {
    /// Over layout `id`.
    Layout {
        id: LayoutId,
        elements: Vec<LayoutElement>,
    },
    /// In a new layout named `name`, made of `from`; a built-in one's takes the sprites of
    /// `skin` along.
    NewLayout {
        from: LayoutId,
        name: String,
        elements: Vec<LayoutElement>,
        skin: SkinRef,
        /// The sprite folders the editor's undo and clipboard name.
        folders: Vec<String>,
    },
    /// In the lazer layout file of the skin in `dir`.
    Skin {
        /// The layout edited, whose images go along.
        id: LayoutId,
        dir: PathBuf,
        elements: Vec<LayoutElement>,
    },
    /// In a copy of the skin in `dir` (`None`: the default one) named `name` in `root`.
    NewSkin {
        id: LayoutId,
        dir: Option<PathBuf>,
        root: PathBuf,
        name: String,
        elements: Vec<LayoutElement>,
        folders: Vec<String>,
    },
}

/// Where the editor's layout was saved.
#[derive(Debug, Clone, PartialEq)]
pub enum Saved {
    /// The layout of this id and name.
    Layout {
        id: LayoutId,
        name: String,
        /// The elements as they were written.
        elements: Vec<LayoutElement>,
    },
    /// The skin.
    Skin { elements: Vec<LayoutElement> },
    /// A new skin's folder name.
    NewSkin {
        name: String,
        elements: Vec<LayoutElement>,
    },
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
    /// The skin `skin` has a lazer HUD layout to offer (ADR-0198).
    LazerOffer {
        skin: String,
    },
    /// The skin has no lazer HUD layout.
    NoLazerLayout,
    /// What [`Request::Describe`] asked: the number of elements of the skin's own layout,
    /// `None` when it has none.
    SkinLayout(Option<usize>),
    /// The results section of layout `id`; stable's when it cannot be read (ADR-0199).
    Results {
        id: LayoutId,
        section: Vec<LayoutElement>,
    },
    /// Layout `id` for the editor.
    Opened {
        id: LayoutId,
        /// As it was asked for.
        skin: SkinRef,
        layout: Box<HudLayout>,
    },
    /// The layout edited could not be read.
    NotOpened,
    Saved(Saved),
    /// The save was refused: the name is taken.
    SaveNameTaken,
    /// The disk refused the save.
    SaveFailed,
    /// The disk refused the sprites.
    SpritesFailed,
    /// The images of the skin of [`Request::Images`].
    Images {
        skin: SkinRef,
        names: Vec<String>,
    },
    /// The image of [`Request::AddImage`] is `name` in `folder` of layout `id`.
    ImageAdded {
        id: LayoutId,
        number: Option<u32>,
        at: Option<[f32; 2]>,
        folder: String,
        name: String,
    },
    /// The folder of layout `id` that [`Request::CopySprites`] made for element `number`.
    Brought {
        id: LayoutId,
        number: u32,
        folder: Option<String>,
    },
    /// The folder of layout `id` that [`Request::TakeSprites`] made for element `number`.
    Sprites {
        id: LayoutId,
        number: u32,
        folder: Option<String>,
    },
}

/// Does one request on `store`.
pub fn handle(store: &LayoutStore, request: Request) -> Reply {
    let select = match request {
        Request::List => None,
        Request::Duplicate {
            from,
            name,
            skin,
            sprites,
        } => {
            let store = if sprites {
                store.with_sprites_of(skin)
            } else {
                store.with_skin(skin.dir)
            };
            match store.duplicate(&from, &name) {
                Ok(id) => Some(id),
                Err(e) => return failed(&e),
            }
        }
        Request::Describe(dir) => {
            let layout = dir.and_then(|dir| super::lazer::of_skin(&dir));
            return Reply::SkinLayout(layout.map(|l| l.gameplay.len()));
        }
        Request::Rename { id, name } => match store.rename(&id, &name) {
            Ok(()) => Some(id),
            Err(StoreError::NameTaken) => return Reply::NameTaken,
            Err(e) => return failed(&e),
        },
        Request::Delete(id) => match store.delete(&id) {
            Ok(()) => None,
            Err(e) => return failed(&e),
        },
        Request::Export { id, title, skin } => {
            return match store
                .with_sprites_of(skin)
                .export(&id, &title, &store.exports_dir())
            {
                Ok(path) => {
                    tracing::info!(path = %path.display(), "HUD layouts: exported `{id}`");
                    Reply::Exported(path)
                }
                Err(e) => failed(&e),
            };
        }
        Request::OfferLazer { dir, skin } => {
            return match super::lazer::find_file(&dir) {
                Some(_) => Reply::LazerOffer { skin },
                None => Reply::NoLazerLayout,
            };
        }
        Request::Open { id, skin } => {
            return match store.with_skin(skin.dir.clone()).load(&id) {
                Ok(layout) => Reply::Opened {
                    id,
                    skin,
                    layout: Box::new(layout),
                },
                Err(e) => {
                    failed(&e);
                    Reply::NotOpened
                }
            };
        }
        Request::Save(to) => {
            return match save(store, to) {
                Ok(saved) => Reply::Saved(saved),
                Err(StoreError::NameTaken) => Reply::SaveNameTaken,
                Err(e) => {
                    failed(&e);
                    Reply::SaveFailed
                }
            };
        }
        Request::Images(skin) => {
            let names = super::sprites::images(&skin);
            return Reply::Images { skin, names };
        }
        Request::BringImage {
            id,
            number,
            element,
            skin,
        } => {
            return match store.take_sprites(&id, &element, &skin) {
                Ok(folder) => Reply::Brought { id, number, folder },
                Err(e) => {
                    failed(&e);
                    Reply::SpritesFailed
                }
            };
        }
        Request::AddImage {
            id,
            file,
            number,
            at,
        } => {
            return match store.add_image(&id, &file) {
                Ok((folder, name)) => Reply::ImageAdded {
                    id,
                    number,
                    at,
                    folder,
                    name,
                },
                Err(e) => {
                    failed(&e);
                    Reply::SpritesFailed
                }
            };
        }
        Request::CopySprites {
            id,
            number,
            from,
            folder,
        } => {
            return match store.copy_sprites(&from, &folder, &id) {
                Ok(folder) => Reply::Brought { id, number, folder },
                Err(e) => {
                    failed(&e);
                    Reply::SpritesFailed
                }
            };
        }
        Request::TakeSprites {
            id,
            number,
            element,
            skin,
        } => {
            return match store.take_sprites(&id, &element, &skin) {
                Ok(folder) => Reply::Sprites { id, number, folder },
                Err(e) => {
                    failed(&e);
                    Reply::SpritesFailed
                }
            };
        }
        Request::Results(id) => {
            let section = super::migrate::resolve(Some(store), id.as_str()).results;
            return Reply::Results { id, section };
        }
    };
    Reply::Listed {
        entries: store.list(),
        select,
    }
}

fn save(store: &LayoutStore, to: Save) -> Result<Saved, StoreError> {
    let skin_error = |e: super::package::PackageError| match e {
        super::package::PackageError::Io { path, source } => StoreError::Io { path, source },
        other => StoreError::Skin(other.to_string()),
    };
    match to {
        Save::Layout { id, elements } => {
            let mut layout = store.load(&id)?;
            layout.gameplay = elements;
            store.save(&id, &layout)?;
            Ok(Saved::Layout {
                id,
                name: layout.name,
                elements: layout.gameplay,
            })
        }
        Save::NewLayout {
            from,
            name,
            elements,
            skin,
            folders,
        } => {
            if store.name_taken(&name, None) {
                return Err(StoreError::NameTaken);
            }
            let store = store.with_sprites_of(skin);
            let mut layout = store.load(&from)?;
            layout.gameplay = elements;
            let id = store.create(layout, &from, &name, &folders)?;
            let elements = store.load(&id)?.gameplay;
            Ok(Saved::Layout { id, name, elements })
        }
        Save::Skin {
            id,
            dir,
            mut elements,
        } => {
            let written = store.images_to_skin(&id, &mut elements, &dir)?;
            let saved = super::lazer::save(&dir, &elements, true).map_err(skin_error);
            let elements = saved.inspect_err(|_| {
                // Nothing names the images just put there.
                for file in written {
                    let _ = std::fs::remove_file(file);
                }
            })?;
            Ok(Saved::Skin { elements })
        }
        Save::NewSkin {
            id,
            dir,
            root,
            name,
            mut elements,
            folders,
        } => {
            let from = match dir {
                Some(dir) => dir,
                None => crate::default_skin::dir().map_err(StoreError::Skin)?,
            };
            let folder = super::package::file_stem(&name);
            let copy =
                crate::skin_export::copy_skin(&from, &root, &folder).map_err(
                    |source| match source.kind() {
                        std::io::ErrorKind::AlreadyExists => StoreError::NameTaken,
                        _ => StoreError::Io {
                            path: root.join(&folder),
                            source,
                        },
                    },
                )?;
            let saved = store
                .images_to_skin(&id, &mut elements, &copy)
                .and_then(|_| super::lazer::save(&copy, &elements, false).map_err(skin_error));
            let elements = saved.inspect_err(|_| {
                let _ = std::fs::remove_dir_all(&copy);
            })?;
            store.stage(&id, &folders)?;
            Ok(Saved::NewSkin {
                name: folder,
                elements,
            })
        }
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
        let Reply::Listed { entries, .. } = reply else {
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
                store.clear_staged();
                while let Ok(request) = request_rx.recv() {
                    let reply = handle(&store, request);
                    dropdowns.follow(&reply);
                    if reply_tx.send(reply).is_err() {
                        break;
                    }
                }
                store.clear_staged();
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
