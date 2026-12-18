//! Parsing and writing of osu! file formats (.osu, .osr, .osz, osu!.db, skin.ini, ...).

#![warn(missing_docs)]

pub mod archive;
pub mod collection_db;
pub mod lazer_hud;
pub mod osr;
pub mod osu;
pub mod osz;
pub mod skin_ini;
mod text;
