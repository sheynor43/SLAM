//! Sounds of interacting with the menus (ADR-0120, ADR-0254): the update
//! thread notes what happened ([`UiSoundQueue`]); the play host plays each sound as the
//! settings say ([`UiSoundPlayer`], ADR-0255): SLAM's own, the skin's or the player's file.
//! A thread of their own reads, cuts and frees them.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use slam_audio::{MixerHandle, Sample, VoiceGroup, VoiceParams};

use crate::menu_sounds::{self, MenuSound};
use crate::settings::{Audio, MenuSounds, SoundSettings, SoundSource};

const SOUNDS: usize = MenuSound::ALL.len();

/// What happened in the menus since the host last looked. Never allocates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiSoundQueue {
    pending: [bool; SOUNDS],
    /// How far the slider or the hold is, 0 ..= 1, for the sounds pitched by it.
    at: [f32; SOUNDS],
}

impl Default for UiSoundQueue {
    fn default() -> UiSoundQueue {
        UiSoundQueue {
            pending: [false; SOUNDS],
            at: [0.5; SOUNDS],
        }
    }
}

impl UiSoundQueue {
    pub fn push(&mut self, sound: MenuSound) {
        self.pending[sound.index()] = true;
    }

    /// Notes `sound` of something `at` (0 ..= 1) of its way.
    pub fn push_at(&mut self, sound: MenuSound, at: f32) {
        self.at[sound.index()] = at;
        self.push(sound);
    }

    /// How far the slider or the hold of each sound last was.
    pub fn at(&self) -> [f32; SOUNDS] {
        self.at
    }

    /// The sounds noted, in [`MenuSound::ALL`] order; clears them. One action makes one
    /// sound (ADR-0254): of those answering it only the most specific stays.
    pub fn take(&mut self) -> [bool; SOUNDS] {
        let mut noted = std::mem::replace(&mut self.pending, [false; SOUNDS]);
        let mut best: Option<(u8, usize)> = None;
        for sound in MenuSound::ALL {
            let i = sound.index();
            let Some(rank) = sound.rank().filter(|_| noted[i]) else {
                continue;
            };
            noted[i] = false;
            if best.is_none_or(|(top, _)| rank > top) {
                best = Some((rank, i));
            }
        }
        if let Some((_, i)) = best {
            noted[i] = true;
        }
        noted
    }
}

/// How long a sample replaced stays alive before it goes to be freed: voices playing it
/// end, and the mixer hands its references back, before the last reference leaves.
const RETIRE_NS: u64 = 3_000_000_000;
/// Replaced samples waiting for [`RETIRE_NS`].
const RETIRING: usize = 4 * SOUNDS;
/// Samples are kept this many times as loud and played at the inverse gain: the room for a
/// volume above 100 %, as a voice's gain ends at 1 (ADR-0255).
const HEADROOM: f32 = 2.0;
/// The longest file taken for a sound, in seconds.
const MAX_SECONDS: f32 = 10.0;
/// A sound cut short fades out over this long at most, in seconds.
const CUT_FADE_S: f32 = 0.03;
/// The sounds a file may be, by extension.
const EXTENSIONS: [&str; 3] = ["wav", "ogg", "mp3"];

/// What a sound is made of.
#[derive(Clone, Debug, PartialEq)]
enum Origin {
    Slam,
    Skin(Arc<Path>),
    File(Arc<Path>),
}

/// The sample a sound's settings ask for.
#[derive(Clone, Debug, PartialEq)]
struct Want {
    origin: Origin,
    /// In percent of the sound's own length.
    length: u16,
}

/// Work for the thread. What it holds is freed there.
enum Job {
    Prepare(usize, Want),
    /// Copy the file into the sounds folder under a name of its own.
    Import(usize, PathBuf),
    Free(Arc<Sample>),
}

enum Done {
    Prepared {
        index: usize,
        want: Want,
        /// `None`: the skin lacks it or the file cannot be read.
        sample: Option<Arc<Sample>>,
        /// Length of the whole sound before any cut, in seconds.
        seconds: f32,
    },
    Imported(usize, Result<String, String>),
}

/// What the settings page shows of a sound (ADR-0255).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SoundStatus {
    /// Its source has no such sound: SLAM's own plays.
    pub missing: bool,
    /// Its whole length in seconds; 0 while it is not ready.
    pub seconds: f32,
}

#[derive(Clone, Debug, Default)]
struct Slot {
    /// `None`: SLAM's own as it comes, nothing to prepare.
    want: Option<Want>,
    /// A job for the slot is on the thread: the next one waits for its answer, so a slider
    /// being dragged does not queue up work.
    busy: bool,
    /// What `sample` was made for.
    made: Option<Want>,
    sample: Option<Arc<Sample>>,
    seconds: f32,
}

/// Plays the noted sounds on the mixer. The thread `slam-menu-sounds` reads, renders and
/// frees; the update thread only takes what is ready.
pub struct UiSoundPlayer {
    /// Kept for good, like the intro's sound.
    own: [Option<Arc<Sample>>; SOUNDS],
    own_seconds: [f32; SOUNDS],
    slots: [Slot; SOUNDS],
    /// The settings the slots follow, and the skin folder.
    audio: Audio,
    how: [SoundSettings; SOUNDS],
    skin: Option<Arc<Path>>,
    /// Where the player's files are.
    folder: Option<PathBuf>,
    jobs: Sender<Job>,
    done: Receiver<Done>,
    retiring: [Option<(u64, Arc<Sample>)>; RETIRING],
    last_ns: [Option<u64>; SOUNDS],
    /// Files copied, for the settings page to take.
    imported: Vec<(usize, Result<String, String>)>,
    /// Set when a [`SoundStatus`] may have changed.
    changed: bool,
}

impl UiSoundPlayer {
    /// SLAM's own sounds at the output's `rate`; the mixer plays them at any other. The
    /// player's files are kept in `folder`.
    pub fn new(rate: u32, folder: Option<PathBuf>) -> UiSoundPlayer {
        let (jobs, jobs_rx) = channel();
        let (done_tx, done) = channel();
        let worker = Worker {
            rate,
            folder: folder.clone(),
            skin: None,
        };
        // Without its thread the sounds are SLAM's own as they come.
        if let Err(e) = std::thread::Builder::new()
            .name("slam-menu-sounds".to_owned())
            .spawn(move || worker.run(&jobs_rx, &done_tx))
        {
            tracing::warn!("menu sounds: cannot start the thread: {e}");
        }
        let own = MenuSound::ALL.map(|sound| cut(&own_sound(sound, rate)?, 100));
        UiSoundPlayer {
            own_seconds: std::array::from_fn(|i| own[i].as_ref().map_or(0.0, |s| seconds(s))),
            own,
            slots: std::array::from_fn(|_| Slot::default()),
            audio: Audio::default(),
            how: std::array::from_fn(|_| SoundSettings::default()),
            skin: None,
            folder,
            jobs,
            done,
            retiring: [const { None }; RETIRING],
            last_ns: [None; SOUNDS],
            imported: Vec::new(),
            changed: true,
        }
    }

    /// Follows the settings `audio` and the skin folder `skin`, takes what the thread made
    /// and asks for what is missing. Allocates only when they change.
    pub fn follow(&mut self, now_ns: u64, audio: &Audio, skin: Option<&Arc<Path>>) {
        self.retire(now_ns);
        while let Ok(done) = self.done.try_recv() {
            if let Done::Prepared {
                index,
                want,
                sample,
                seconds,
            } = done
            {
                let slot = &mut self.slots[index];
                slot.busy = false;
                slot.made = Some(want);
                slot.seconds = seconds;
                let old = std::mem::replace(&mut slot.sample, sample);
                self.changed = true;
                self.put_away(now_ns, old);
            } else if let Done::Imported(index, name) = done {
                self.imported.push((index, name));
            }
        }
        let same = self.audio.menu_sounds == audio.menu_sounds
            && self.audio.sounds == audio.sounds
            && self.skin.as_deref() == skin.map(|s| &**s);
        self.audio.menu_sounds_volume = audio.menu_sounds_volume;
        if !same {
            self.audio.menu_sounds = audio.menu_sounds;
            self.audio.sounds.clone_from(&audio.sounds);
            self.skin = skin.cloned();
            self.changed = true;
            for (i, sound) in MenuSound::ALL.into_iter().enumerate() {
                self.how[i] = audio.sound(sound.name());
                self.slots[i].want = self.want(i);
            }
        }
        for (i, slot) in self.slots.iter_mut().enumerate() {
            if !slot.busy && slot.want.is_some() && slot.want != slot.made {
                let want = slot.want.clone().expect("checked above");
                slot.busy = self.jobs.send(Job::Prepare(i, want)).is_ok();
            }
        }
    }

    /// The sample the settings of sound `i` ask for; `None` for SLAM's own as it comes.
    fn want(&self, i: usize) -> Option<Want> {
        let how = &self.how[i];
        let source = how.source.unwrap_or(match self.audio.menu_sounds {
            MenuSounds::Skin => SoundSource::Skin,
            _ => SoundSource::Slam,
        });
        let origin = match source {
            SoundSource::Slam => Origin::Slam,
            SoundSource::Skin => match &self.skin {
                Some(skin) => Origin::Skin(Arc::clone(skin)),
                None => Origin::Slam,
            },
            SoundSource::File => match (&self.folder, &how.file) {
                (Some(folder), Some(file)) => Origin::File(Arc::from(folder.join(file))),
                _ => Origin::Slam,
            },
        };
        let length = (how.length * 100.0).round().min(100.0) as u16;
        (origin != Origin::Slam || length != 100).then_some(Want { origin, length })
    }

    /// Whether something [`Self::status`] tells changed since the last call.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    pub fn status(&self) -> [SoundStatus; SOUNDS] {
        std::array::from_fn(|i| {
            let slot = &self.slots[i];
            let ready = slot.want.is_some() && slot.want == slot.made;
            let asks_file = self.how[i].source == Some(SoundSource::File);
            SoundStatus {
                missing: (ready && slot.sample.is_none())
                    || (asks_file && self.how[i].file.is_none()),
                seconds: match &slot.want {
                    None => self.own_seconds[i],
                    Some(_) if ready => slot.seconds,
                    Some(_) => 0.0,
                },
            }
        })
    }

    /// Copies `path` into the sounds folder for sound `index`; the answer comes out of
    /// [`Self::take_imported`].
    pub fn import(&mut self, index: usize, path: PathBuf) {
        let _ = self.jobs.send(Job::Import(index, path));
    }

    /// The sound a file was copied for and the copy's name, or why it was not.
    pub fn take_imported(&mut self) -> Option<(usize, Result<String, String>)> {
        self.imported.pop()
    }

    /// Keeps `old` until voices playing it have ended.
    fn put_away(&mut self, now_ns: u64, old: Option<Arc<Sample>>) {
        let Some(old) = old else {
            return;
        };
        match self.retiring.iter_mut().find(|slot| slot.is_none()) {
            Some(slot) => *slot = Some((now_ns + RETIRE_NS, old)),
            None => {
                let _ = self.jobs.send(Job::Free(old));
            }
        }
    }

    /// Hands samples old enough to the thread to free.
    fn retire(&mut self, now_ns: u64) {
        for slot in &mut self.retiring {
            if slot.as_ref().is_some_and(|(at, _)| now_ns >= *at)
                && let Some((_, sample)) = slot.take()
            {
                let _ = self.jobs.send(Job::Free(sample));
            }
        }
    }

    /// Plays the `noted` sounds at `now_ns` as the settings say; `at` is how far the slider
    /// or the hold of each is.
    pub fn play(
        &mut self,
        now_ns: u64,
        noted: [bool; SOUNDS],
        at: [f32; SOUNDS],
        mixer: &mut MixerHandle,
    ) {
        if self.audio.menu_sounds == MenuSounds::Off || !noted.contains(&true) {
            return;
        }
        for (i, _) in noted.iter().enumerate().filter(|(_, noted)| **noted) {
            let sound = MenuSound::ALL[i];
            if !self.how[i].on
                || self.last_ns[i]
                    .is_some_and(|last| now_ns.saturating_sub(last) < sound.repeat_ns())
            {
                continue;
            }
            self.last_ns[i] = Some(now_ns);
            // A cheap random draw from the clock for the pitch spread.
            let jitter =
                (now_ns.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 40) as f32 / (1u64 << 24) as f32;
            self.voice(i, sound.voice_rate(at[i], jitter), mixer);
        }
    }

    /// Plays sound `i` for the player to hear, on or off.
    pub fn preview(&mut self, i: usize, mixer: &mut MixerHandle) {
        if i < SOUNDS {
            self.voice(i, 1.0, mixer);
        }
    }

    fn voice(&self, i: usize, rate: f64, mixer: &mut MixerHandle) {
        let slot = &self.slots[i];
        // What its source lacks is SLAM's own (ADR-0120).
        let made = slot.want.as_ref().and(slot.sample.as_ref());
        let Some(sample) = made.or(self.own[i].as_ref()) else {
            return;
        };
        let how = &self.how[i];
        let params = VoiceParams {
            gain: (how.volume * self.audio.menu_sounds_volume) as f32 / HEADROOM,
            rate: rate * (how.pitch / 12.0).exp2(),
            group: VoiceGroup::Effects,
            ..VoiceParams::default()
        };
        let _ = mixer.play_voice(sample, params);
    }
}

fn seconds(sample: &Sample) -> f32 {
    sample.frames() as f32 / sample.sample_rate() as f32
}

/// SLAM's own sound.
fn own_sound(sound: MenuSound, rate: u32) -> Option<Sample> {
    menu_sounds::load(sound, rate)
        .inspect_err(|e| tracing::warn!("menu sound {sound:?}: {e}"))
        .ok()
}

/// `data` with the headroom.
fn raised(mut data: Vec<f32>, rate: u32, channels: u16) -> Option<Arc<Sample>> {
    data.iter_mut().for_each(|v| *v *= HEADROOM);
    Sample::from_interleaved(data, rate, channels)
        .inspect_err(|e| tracing::warn!("menu sound: {e}"))
        .ok()
        .map(Arc::new)
}

/// The first `length` percent of `sample`, faded out at the cut, with the headroom.
fn cut(sample: &Sample, length: u16) -> Option<Arc<Sample>> {
    let channels = usize::from(sample.channels());
    let frames = sample.frames() * usize::from(length.min(100)) / 100;
    let mut data = sample.data()[..frames * channels].to_vec();
    if frames < sample.frames() {
        let fade = ((CUT_FADE_S * sample.sample_rate() as f32) as usize)
            .min(frames / 2)
            .max(1);
        for (i, frame) in data.chunks_mut(channels).enumerate() {
            let left = (frames - 1 - i).min(fade) as f32 / fade as f32;
            frame.iter_mut().for_each(|v| *v *= left);
        }
    }
    raised(data, sample.sample_rate(), sample.channels())
}

/// The thread's side.
struct Worker {
    rate: u32,
    folder: Option<PathBuf>,
    /// The skin read last.
    skin: Option<(Arc<Path>, Option<slam_skin::Skin>)>,
}

impl Worker {
    fn run(mut self, jobs: &Receiver<Job>, done: &Sender<Done>) {
        while let Ok(job) = jobs.recv() {
            let answer = match job {
                Job::Free(sample) => {
                    drop(sample);
                    continue;
                }
                Job::Prepare(index, want) => {
                    let (sample, seconds) = self.prepare(MenuSound::ALL[index], &want);
                    Done::Prepared {
                        index,
                        want,
                        sample,
                        seconds,
                    }
                }
                Job::Import(index, path) => Done::Imported(index, self.import(&path)),
            };
            if done.send(answer).is_err() {
                return;
            }
        }
    }

    fn prepare(&mut self, sound: MenuSound, want: &Want) -> (Option<Arc<Sample>>, f32) {
        let whole = match &want.origin {
            Origin::Slam => own_sound(sound, self.rate),
            Origin::File(path) => read_sound(path, self.rate)
                .inspect_err(|e| tracing::warn!("menu sound {}: {e}", path.display()))
                .ok(),
            Origin::Skin(dir) => self.skin_sound(dir, sound),
        };
        let length = whole.as_ref().map_or(0.0, seconds);
        (whole.and_then(|s| cut(&s, want.length)), length)
    }

    /// The sound of the skin `dir` for `sound`, by its names in lookup order; `None` where
    /// the skin has none or it does not decode.
    fn skin_sound(&mut self, dir: &Arc<Path>, sound: MenuSound) -> Option<Sample> {
        if self.skin.as_ref().is_none_or(|(read, _)| read != dir) {
            let skin = slam_skin::Skin::load(dir)
                .inspect_err(|e| tracing::warn!("menu sounds: skin {}: {e}", dir.display()))
                .ok();
            self.skin = Some((Arc::clone(dir), skin));
        }
        let skin = self.skin.as_ref()?.1.as_ref()?;
        sound.skin_names().iter().find_map(|name| {
            let path = skin.sample(name)?;
            read_sound(&path, self.rate)
                .inspect_err(|e| tracing::warn!("menu sound {}: {e}", path.display()))
                .ok()
        })
    }

    /// Copies the sound `path` into the folder and gives the copy's name.
    fn import(&self, path: &Path) -> Result<String, String> {
        let folder = self.folder.as_ref().ok_or("no data folder")?;
        let sample = read_sound(path, self.rate)?;
        if seconds(&sample) > MAX_SECONDS {
            return Err(format!("longer than {MAX_SECONDS} s"));
        }
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("the name is not text")?;
        std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        let (stem, extension) = name.rsplit_once('.').ok_or("no extension")?;
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        // The same file again is the same copy; another one of that name gets a number.
        for n in 1..1_000 {
            let name = match n {
                1 => name.to_owned(),
                n => format!("{stem} ({n}).{extension}"),
            };
            let to = folder.join(&name);
            match std::fs::read(&to) {
                Ok(there) if there == bytes => return Ok(name),
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    std::fs::write(&to, &bytes).map_err(|e| e.to_string())?;
                    return Ok(name);
                }
                Err(e) => return Err(e.to_string()),
            }
        }
        Err("too many files of this name".to_owned())
    }
}

/// Reads the sound file `path` at `rate`, in stereo.
fn read_sound(path: &Path, rate: u32) -> Result<Sample, String> {
    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    if !extension
        .as_deref()
        .is_some_and(|e| EXTENSIONS.contains(&e))
    {
        return Err("not a sound file".to_owned());
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    Sample::load(&bytes, extension.as_deref(), rate, 2).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(frames: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        let data = frames * 4;
        for chunk in [&b"RIFF"[..], &(36 + data).to_le_bytes(), b"WAVEfmt "] {
            bytes.extend_from_slice(chunk);
        }
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&2u16.to_le_bytes());
        bytes.extend_from_slice(&44_100u32.to_le_bytes());
        bytes.extend_from_slice(&(44_100u32 * 4).to_le_bytes());
        bytes.extend_from_slice(&4u16.to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data.to_le_bytes());
        bytes.extend(std::iter::repeat_n(0u8, data as usize));
        bytes
    }

    #[test]
    fn the_queue_notes_each_sound_once_until_taken() {
        let mut queue = UiSoundQueue::default();
        queue.push(MenuSound::Hover);
        queue.push(MenuSound::Hover);
        queue.push(MenuSound::Notify);
        let taken = queue.take();
        assert_eq!(taken.iter().filter(|n| **n).count(), 2);
        assert!(taken[MenuSound::Hover.index()] && taken[MenuSound::Notify.index()]);
        assert_eq!(queue.take(), [false; SOUNDS]);
    }

    /// A folder of the test's own, removed at its end.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Folder {
            let dir = std::env::temp_dir().join(format!("slam-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Folder(dir)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Follows `audio` until the thread has answered everything.
    fn settle(player: &mut UiSoundPlayer, audio: &Audio, skin: Option<&Arc<Path>>) {
        for _ in 0..500 {
            player.follow(0, audio, skin);
            if player
                .slots
                .iter()
                .all(|s| !s.busy && (s.want.is_none() || s.want == s.made))
            {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("the thread did not answer");
    }

    #[test]
    fn sounds_as_they_come_need_no_work() {
        let mut player = UiSoundPlayer::new(48_000, None);
        player.follow(0, &Audio::default(), None);
        assert!(player.own.iter().all(Option::is_some));
        assert!(player.slots.iter().all(|s| s.want.is_none() && !s.busy));
        assert!(
            player
                .status()
                .iter()
                .all(|s| !s.missing && s.seconds > 0.0)
        );
    }

    #[test]
    fn the_skins_sounds_are_found_by_their_names() {
        let skin = Folder::new("ui-skin");
        std::fs::write(skin.0.join("menuback.wav"), wav(441)).unwrap();
        std::fs::write(skin.0.join("Click-Short.wav"), wav(441)).unwrap();
        let dir: Arc<Path> = Arc::from(skin.0.as_path());
        let mut player = UiSoundPlayer::new(48_000, None);
        let mut audio = Audio {
            menu_sounds: MenuSounds::Skin,
            ..Audio::default()
        };
        // One sound stays SLAM's own whatever the rest do.
        audio.edit_sound("slider-step", |s| s.source = Some(SoundSource::Slam));
        settle(&mut player, &audio, Some(&dir));
        let has = |sound: MenuSound| player.slots[sound.index()].sample.is_some();
        assert!(has(MenuSound::Back) && has(MenuSound::Hover));
        assert!(!has(MenuSound::Enter) && !has(MenuSound::SliderStep));
        let status = player.status();
        assert!(status[MenuSound::Enter.index()].missing);
        assert!(!status[MenuSound::Back.index()].missing);
        assert!(!status[MenuSound::SliderStep.index()].missing);
    }

    #[test]
    fn a_file_is_copied_and_played_and_a_bad_one_refused() {
        let from = Folder::new("ui-from");
        let own = Folder::new("ui-own");
        let mut player = UiSoundPlayer::new(48_000, Some(own.0.join("sounds")));
        let import = |player: &mut UiSoundPlayer, bytes: &[u8], name: &str| {
            let path = from.0.join(name);
            std::fs::write(&path, bytes).unwrap();
            player.import(MenuSound::Click.index(), path);
            for _ in 0..500 {
                player.follow(0, &Audio::default(), None);
                if let Some((index, answer)) = player.take_imported() {
                    assert_eq!(index, MenuSound::Click.index());
                    return answer;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            panic!("the thread did not answer");
        };
        assert_eq!(import(&mut player, &wav(4_410), "a.wav").unwrap(), "a.wav");
        assert_eq!(import(&mut player, &wav(4_410), "a.wav").unwrap(), "a.wav");
        let other = import(&mut player, &wav(8_820), "a.wav").unwrap();
        assert_eq!(other, "a (2).wav");
        assert!(import(&mut player, b"nothing", "b.wav").is_err());
        assert!(import(&mut player, &wav(44_100 * 11), "long.wav").is_err());
        let mut audio = Audio::default();
        audio.edit_sound("click", |s| {
            s.source = Some(SoundSource::File);
            s.file = Some(other);
            s.length = 0.5;
        });
        settle(&mut player, &audio, None);
        let slot = &player.slots[MenuSound::Click.index()];
        assert!((slot.seconds - 0.2).abs() < 0.01);
        assert!((seconds(slot.sample.as_ref().unwrap()) - 0.1).abs() < 0.01);
        // The file gone, SLAM's own plays.
        audio.edit_sound("click", |s| s.file = Some("gone.wav".to_owned()));
        settle(&mut player, &audio, None);
        assert!(player.status()[MenuSound::Click.index()].missing);
    }

    #[test]
    fn a_length_cuts_the_sound_and_the_old_sample_is_kept_a_while() {
        let mut player = UiSoundPlayer::new(48_000, None);
        let i = MenuSound::Enter.index();
        let own = player.own_seconds[i];
        let mut audio = Audio::default();
        for length in [0.75, 0.5] {
            audio.edit_sound("enter", |s| s.length = length);
            settle(&mut player, &audio, None);
            let made = seconds(player.slots[i].sample.as_ref().unwrap());
            assert!((made / own - length as f32).abs() < 0.02, "{length} {made}");
        }
        assert!(player.retiring.iter().any(Option::is_some));
        player.follow(RETIRE_NS, &audio, None);
        assert!(player.retiring.iter().all(Option::is_none));
    }

    #[test]
    fn a_cut_sound_ends_in_silence() {
        let sample = Sample::from_interleaved(vec![0.5; 9_600], 48_000, 2).unwrap();
        let half = cut(&sample, 50).unwrap();
        assert_eq!(half.frames(), 2_400);
        assert_eq!(half.data()[0], 0.5 * HEADROOM);
        assert_eq!(half.data()[half.data().len() - 1], 0.0);
        assert_eq!(cut(&sample, 100).unwrap().frames(), 4_800);
    }

    #[test]
    fn one_action_makes_one_sound() {
        let heard = |pushed: &[MenuSound]| {
            let mut queue = UiSoundQueue::default();
            pushed.iter().for_each(|s| queue.push(*s));
            let taken = queue.take();
            MenuSound::ALL
                .into_iter()
                .filter(|s| taken[s.index()])
                .collect::<Vec<_>>()
        };
        use MenuSound::{Click, ClickSoft, Hover, Notify, ToggleOn};
        assert_eq!(heard(&[Click, Hover, ToggleOn]), [ToggleOn]);
        assert_eq!(heard(&[Click, ClickSoft, Hover]), [Click]);
        assert_eq!(
            heard(&[MenuSound::Enter, MenuSound::Play]),
            [MenuSound::Play]
        );
        assert_eq!(heard(&[ClickSoft, Notify]), [ClickSoft, Notify]);
        assert_eq!(heard(&[Hover]), [Hover]);
    }

    #[test]
    fn the_queue_keeps_how_far_the_slider_is() {
        let mut queue = UiSoundQueue::default();
        queue.push_at(MenuSound::SliderStep, 0.75);
        assert!(queue.take()[MenuSound::SliderStep.index()]);
        assert_eq!(queue.at()[MenuSound::SliderStep.index()], 0.75);
    }
}
