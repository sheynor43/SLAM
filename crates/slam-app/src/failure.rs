//! Keep a failure translatable until the installer, toast or dialog displays it.
//! System diagnostics and file names are data, never translation keys.

use std::{fmt, io};

use serde::{Deserialize, Serialize};
use slam_ui::i18n::Localizer;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failure {
    key: String,
    detail: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    argument: Option<String>,
    // Logs keep the source message. Notification history only needs the display arguments.
    #[serde(skip)]
    diagnostic: String,
}

impl Failure {
    pub fn new(key: &'static str) -> Self {
        Self {
            key: key.into(),
            detail: String::new(),
            argument: None,
            diagnostic: String::new(),
        }
    }

    pub fn known(key: &'static str, diagnostic: impl ToString) -> Self {
        Self {
            diagnostic: diagnostic.to_string(),
            ..Self::new(key)
        }
    }

    pub fn with_detail(mut self, detail: impl ToString) -> Self {
        self.detail = detail.to_string();
        self
    }

    /// Insert the detail as a named Fluent argument instead of appending it as a diagnostic.
    pub(crate) fn with_argument(mut self, name: &'static str, value: impl ToString) -> Self {
        self.argument = Some(name.into());
        self.with_detail(value)
    }

    pub fn render(&self, localizer: &Localizer) -> String {
        if let Some(name) = &self.argument {
            let mut args = slam_ui::i18n::FluentArgs::new();
            args.set(name.as_str(), self.detail.as_str());
            return localizer
                .format(&self.key, Some(&args))
                .replace(['\u{2068}', '\u{2069}'], "");
        }
        let mut text = localizer.format(&self.key, None).into_owned();
        if !self.detail.is_empty() {
            text.push(' ');
            text.push_str(&self.detail);
        }
        text
    }

    pub(crate) fn at(mut self, path: &std::path::Path) -> Self {
        let diagnostic = format!("{}: {self}", path.display());
        self.detail = if self.detail.is_empty() {
            path.display().to_string()
        } else {
            format!("{}: {}", path.display(), self.detail)
        };
        self.diagnostic = diagnostic;
        self
    }
}

impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Self {
        use io::ErrorKind::*;
        if let Some(reason) = error
            .get_ref()
            .and_then(|source| source.downcast_ref::<Self>())
        {
            return reason.clone();
        }
        let key = match error.kind() {
            PermissionDenied | ReadOnlyFilesystem => "error-write-access",
            NotFound => "error-not-found",
            AlreadyExists => "error-already-exists",
            StorageFull | QuotaExceeded => "error-storage-full",
            ResourceBusy | ExecutableFileBusy | WouldBlock => "error-in-use",
            InvalidInput | InvalidFilename => "error-invalid-input",
            InvalidData | UnexpectedEof => "error-invalid-data",
            Unsupported => "error-unsupported",
            _ => "error-io",
        };
        let mut failure = Self::known(key, &error);
        if error.raw_os_error().is_some() || error.get_ref().is_some() || key == "error-io" {
            failure.detail = error.to_string();
        }
        failure
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if !self.diagnostic.is_empty() {
            return f.write_str(&self.diagnostic);
        }
        f.write_str(&self.key)?;
        if !self.detail.is_empty() {
            write!(f, ": {}", self.detail)?;
        }
        Ok(())
    }
}

impl std::error::Error for Failure {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_errors_keep_their_diagnostic_and_the_path_in_every_language() {
        let error = io::Error::from_raw_os_error(if cfg!(windows) { 5 } else { 13 });
        let original = error.to_string();
        let failure = Failure::from(error).at(std::path::Path::new("歌曲/譜面.osu"));
        assert!(failure.to_string().contains(&original));
        let loc = Localizer::builtin().unwrap();
        for (tag, words) in [
            ("zh-CN", "访问被拒绝"),
            ("en", "Access denied"),
            ("ru", "В доступе отказано"),
        ] {
            loc.set_language(tag).unwrap();
            let text = failure.render(&loc);
            assert!(
                text.contains(words) && text.contains(&original) && text.contains("歌曲/譜面.osu"),
                "{text}"
            );
        }
    }

    #[test]
    fn an_application_error_survives_io_wrapping_without_showing_the_english_log_message() {
        let loc = Localizer::builtin().unwrap();
        loc.set_language("zh-CN").unwrap();
        let reason = Failure::known(
            "data-error-link-target",
            "a link stands in its way in the new folder",
        );
        let failure = Failure::from(io::Error::other(reason)).at(std::path::Path::new("test"));
        let wrapped = Failure::from(io::Error::other(failure));
        assert!(wrapped.to_string().contains("a link stands"));
        assert_eq!(wrapped.render(&loc), "目标路径中存在链接，无法写入。 test");
    }
}
