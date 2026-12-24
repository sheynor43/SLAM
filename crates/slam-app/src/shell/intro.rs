//! The intro over the menu (ADR-0256): its start, its keys and what it holds back.

use super::*;

/// The longest the startup intro waits for the menu's background (ADR-0256).
pub(super) const INTRO_MAX_WAIT_NS: u64 = 1_500_000_000;

/// What happened to the intro since the play host last asked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IntroEvents {
    pub started: bool,
    pub skipped: bool,
}

impl ShellState {
    /// A shell that opens with the startup intro over the menu, or with the menu coming out
    /// of black (ADR-0256); its clock starts on the first tick after `gate` is set, by the
    /// draw thread once it has shown a frame.
    pub fn with_intro(mut self, kind: IntroKind, gate: Arc<AtomicBool>) -> ShellState {
        self.intro = Some(Intro::new(kind));
        self.intro_gate = gate;
        self
    }

    /// The intro started or was skipped since the last call.
    pub fn take_intro_events(&mut self) -> IntroEvents {
        std::mem::take(&mut self.intro_events)
    }

    /// Whether the intro holds the menu's music back: until its impact (ADR-0114).
    pub fn intro_holds_music(&self, now_ns: u64) -> bool {
        self.intro.is_some_and(|intro| !intro.music_due(now_ns))
    }

    /// Whether the menu's first track may be picked now, though the intro still holds the
    /// music: its beatmap's background shows through the rifts (ADR-0256).
    pub(super) fn wants_first_track(&self) -> bool {
        !self.first_track_known && !(self.files.is_empty() && self.is_scanning())
    }

    /// Whether the intro has begun, or is over.
    pub(super) fn intro_began(&self) -> bool {
        self.intro.is_none_or(|intro| intro.is_started())
    }

    fn is_scanning(&self) -> bool {
        matches!(self.library_status, SongSelectStatus::Scanning { .. })
    }

    /// Whether what the rifts open onto is there: the menu with its background.
    fn is_menu_complete(&self) -> bool {
        if self.live_settings().general.menu_background == MenuBackground::None {
            return true;
        }
        // Without a library nothing picks a track.
        (self.songs.is_none() || self.first_track_known)
            && self
                .backgrounds
                .as_ref()
                .is_none_or(BackgroundPicker::is_settled)
    }

    /// Starts the intro once a frame has been shown and the menu is complete, or after
    /// [`INTRO_MAX_WAIT_NS`]: a large library or a slow disk must not hold it for long.
    pub(super) fn start_intro(&mut self, now_ns: u64) {
        if self.intro.is_none_or(|intro| intro.is_started())
            || !self.intro_gate.load(Ordering::Acquire)
        {
            return;
        }
        let since = *self.intro_waits_from.get_or_insert(now_ns);
        if !self.is_menu_complete() && now_ns.saturating_sub(since) < INTRO_MAX_WAIT_NS {
            return;
        }
        if let Some(intro) = &mut self.intro {
            intro.start(now_ns);
            self.intro_events.started = intro.kind() == IntroKind::Rifts;
        }
    }

    /// Whether the intro takes `kind`: while it plays, a press skips it and nothing else
    /// reaches the screens. Once skipped, the menu shows and takes input again.
    pub(super) fn intro_input(&mut self, kind: InputKind, now_ns: u64) -> bool {
        let Some(intro) = &mut self.intro else {
            return false;
        };
        // Out of black the menu takes input from the start.
        if intro.kind() == IntroKind::FadeIn {
            return false;
        }
        // The rest of the skipping tick's events go too: the text of the key that
        // skipped, say.
        if intro.skipped_at().is_some_and(|at| at != now_ns) {
            return false;
        }
        if let InputKind::Key { down: true, .. } | InputKind::MouseButton { down: true, .. } = kind
        {
            if !intro.is_skipped() {
                self.ui_sounds.push(crate::menu_sounds::MenuSound::Click);
            }
            intro.skip(now_ns);
            self.intro_events.skipped |= intro.is_skipped();
        }
        // The modifiers and the pointer stay known for the menu after the intro.
        self.track_modifiers(kind);
        if let InputKind::MouseMove { x, y } = kind {
            self.cursor = [x * self.pixels_per_point, y * self.pixels_per_point];
        }
        true
    }
}
