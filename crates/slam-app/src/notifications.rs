//! Notification history (ADR-0210). Records retain the toast's type and arguments so
//! its built-in text follows the current interface language. File writes use the profile saver.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

pub const FILE_NAME: &str = "notifications.json";
pub const LIMIT: usize = 50;
const VERSION: u32 = 1;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Record {
    pub id: u64,
    pub seconds: i64,
    pub variant: u8,
    pub detail: Option<String>,
    /// Plain details from older versions stay readable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<crate::failure::Failure>,
    #[serde(serialize_with = "serialize_path")]
    pub path: Option<PathBuf>,
    pub read: bool,
    /// Whether a one-shot action has already been used.
    #[serde(default)]
    pub answered: bool,
}

// A platform path without a Unicode representation remains usable until exit. JSON can
// preserve all ordinary paths; dropping an unrepresentable path still saves its notice.
fn serialize_path<S: serde::Serializer>(
    path: &Option<PathBuf>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    path.as_deref().and_then(Path::to_str).serialize(serializer)
}

#[derive(Serialize, Deserialize)]
struct FileFormat {
    version: u32,
    records: Vec<Record>,
}

#[derive(Debug, Default)]
pub struct History {
    records: Vec<Record>,
    path: Option<PathBuf>,
    next_id: u64,
    revision: u64,
    dirty: bool,
}

pub fn now_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

impl History {
    pub fn load(path: PathBuf) -> Self {
        let mut history = Self {
            path: Some(path.clone()),
            ..Self::default()
        };
        match std::fs::read_to_string(&path) {
            Ok(text) => match serde_json::from_str::<FileFormat>(&text) {
                Ok(file) if file.version == VERSION => {
                    history.records = file
                        .records
                        .into_iter()
                        .filter(|r| {
                            usize::from(r.variant) < crate::import::toast_keys().len()
                                && (0..=253_402_300_799).contains(&r.seconds)
                        })
                        .take(LIMIT)
                        .collect();
                    // Reassign IDs to valid, unique values; IDs only identify this session's rows.
                    let len = history.records.len() as u64;
                    for (i, record) in history.records.iter_mut().enumerate() {
                        record.id = len - i as u64;
                    }
                    history.next_id = len;
                }
                _ => {
                    tracing::warn!("{}: invalid notification history", path.display());
                    let mut backup = path.into_os_string();
                    backup.push(".bak");
                    if let Some(path) = &history.path {
                        let _ = std::fs::copy(path, PathBuf::from(backup));
                    }
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => tracing::warn!("{}: {e}", path.display()),
        }
        history
    }

    pub fn records(&self) -> &[Record] {
        &self.records
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn unread(&self) -> u16 {
        self.records.iter().filter(|r| !r.read).count() as u16
    }

    pub fn get(&self, id: u64) -> Option<&Record> {
        self.records.iter().find(|r| r.id == id)
    }

    pub fn push(
        &mut self,
        variant: u8,
        detail: Option<String>,
        path: Option<PathBuf>,
        seconds: i64,
        read: bool,
    ) -> u64 {
        self.push_with_failure(variant, detail, path, seconds, read, None)
    }

    pub(crate) fn push_with_failure(
        &mut self,
        variant: u8,
        detail: Option<String>,
        path: Option<PathBuf>,
        seconds: i64,
        read: bool,
        failure: Option<crate::failure::Failure>,
    ) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        if self.records.len() == LIMIT {
            self.records.pop();
        }
        self.records.insert(
            0,
            Record {
                id,
                seconds,
                variant,
                detail,
                failure,
                path,
                read,
                answered: false,
            },
        );
        self.changed();
        id
    }

    pub fn read(&mut self, id: u64, answered: bool) {
        if let Some(record) = self.records.iter_mut().find(|r| r.id == id)
            && (!record.read || (answered && !record.answered))
        {
            record.read = true;
            record.answered |= answered;
            self.changed();
        }
    }

    pub fn read_all(&mut self) {
        if self.unread() != 0 {
            for record in &mut self.records {
                record.read = true;
            }
            self.changed();
        }
    }

    pub fn remove(&mut self, id: u64) {
        if let Some(index) = self.records.iter().position(|record| record.id == id) {
            self.records.remove(index);
            self.changed();
        }
    }

    pub fn clear_through(&mut self, last: u64) {
        let before = self.records.len();
        self.records.retain(|record| record.id > last);
        if self.records.len() != before {
            self.changed();
        }
    }

    fn changed(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.dirty = true;
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    pub fn take_save(&mut self) -> Option<(PathBuf, Vec<u8>)> {
        if !std::mem::take(&mut self.dirty) {
            return None;
        }
        let path = self.path.clone()?;
        match serde_json::to_vec(&FileFormat {
            version: VERSION,
            records: self.records.clone(),
        }) {
            Ok(bytes) => Some((path, bytes)),
            Err(e) => {
                tracing::warn!("notification history not saved: {e}");
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_limits_entries_and_counts_unread() {
        let mut h = History::default();
        for i in 0..55 {
            h.push(0, None, None, i, false);
        }
        assert_eq!(h.records().len(), LIMIT);
        assert_eq!(h.unread(), 50);
        assert_eq!(h.records().last().unwrap().seconds, 5);
        h.read(55, true);
        assert_eq!(h.unread(), 49);
        assert!(h.get(55).unwrap().answered);
        h.read_all();
        assert_eq!(h.unread(), 0);
        h.clear_through(u64::MAX);
        assert!(h.records().is_empty());
    }

    #[test]
    fn old_plain_details_and_new_translatable_failures_can_share_a_history() {
        let mut history = History::default();
        history.push(0, Some("legacy".into()), None, 1, false);
        let failure =
            crate::failure::Failure::known("settings-skin-rename-taken", "diagnostic only")
                .with_argument("name", "Blue");
        history.push_with_failure(
            crate::import::TOAST_SKIN_FAILED,
            Some("previous language".into()),
            None,
            2,
            false,
            Some(failure),
        );
        let json = serde_json::to_string(history.records()).unwrap();
        assert!(!json.contains("diagnostic only"));
        let rows: Vec<Record> = serde_json::from_str(&json).unwrap();
        let loc = slam_ui::i18n::Localizer::builtin().unwrap();
        loc.set_language("zh-CN").unwrap();
        assert_eq!(
            rows[0].failure.as_ref().unwrap().render(&loc),
            "名为“Blue”的皮肤已存在"
        );
        assert!(rows[1].failure.is_none());
        assert_eq!(rows[1].detail.as_deref(), Some("legacy"));
    }

    #[test]
    fn history_round_trips_read_state_and_the_path_per_record() {
        let dir =
            std::env::temp_dir().join(format!("slam-notification-history-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(FILE_NAME);
        let mut h = History::load(path.clone());
        let first = h.push(0, Some("first".into()), Some("first.osr".into()), 17, false);
        h.push(0, None, Some("second.osr".into()), 18, false);
        h.read(first, false);
        let (target, bytes) = h.take_save().unwrap();
        crate::atomic_file::write(&target, &bytes).unwrap();
        let mut restored = History::load(path.clone());
        assert_eq!(restored.unread(), 1);
        assert_eq!(
            restored.records()[1].path.as_deref(),
            Some(Path::new("first.osr"))
        );
        assert_eq!(restored.records()[1].detail.as_deref(), Some("first"));
        assert!(restored.records()[1].read);
        let remove = restored.records()[0].id;
        restored.remove(remove);
        let (target, bytes) = restored.take_save().unwrap();
        crate::atomic_file::write(&target, &bytes).unwrap();
        restored = History::load(path.clone());
        assert_eq!(restored.records().len(), 1);
        assert_eq!(
            restored.records()[0].path.as_deref(),
            Some(Path::new("first.osr"))
        );
        let last = restored.records()[0].id;
        let new = restored.push(0, None, None, 19, false);
        restored.clear_through(last);
        assert_eq!(restored.records().len(), 1);
        assert_eq!(restored.records()[0].id, new);
        restored.clear_through(u64::MAX);
        let (target, bytes) = restored.take_save().unwrap();
        crate::atomic_file::write(&target, &bytes).unwrap();
        assert!(History::load(path).records().is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
