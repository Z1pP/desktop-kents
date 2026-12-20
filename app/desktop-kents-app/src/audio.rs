//! Optional sound playback: WAV cues shipped with character packs are played through `rodio`.
//!
//! Audio is best effort: when no output device exists (headless session, CI, missing audio
//! service) the player silently degrades to a no-op and the application keeps working.

use desktop_kents_core::characters::CharacterPack;
use rodio::stream::MixerDeviceSink;
use std::collections::BTreeMap;
use std::io::Cursor;

struct Cue {
    bytes: Vec<u8>,
    base_volume: f32,
}

/// Plays short WAV cues by name (`gulp`, `clink`, `trash`, ...).
pub struct AudioPlayer {
    sink: Option<MixerDeviceSink>,
    cues: BTreeMap<String, Cue>,
    /// False when sound is disabled in settings or audio device creation was not allowed.
    pub enabled: bool,
    pub volume: f32,
    /// How many cues were actually sent to the output device (diagnostics / tests).
    pub played: u64,
}

impl AudioPlayer {
    /// Creates the player. With `allow_device = false` no audio device is opened at all
    /// (used by tests and by `--no-audio` runs).
    pub fn new(allow_device: bool) -> Self {
        let sink = if allow_device {
            match rodio::DeviceSinkBuilder::open_default_sink() {
                Ok(sink) => Some(sink),
                Err(err) => {
                    tracing::info!("audio output unavailable, running silently: {err}");
                    None
                }
            }
        } else {
            None
        };
        Self {
            sink,
            cues: BTreeMap::new(),
            enabled: allow_device,
            volume: 0.6,
            played: 0,
        }
    }

    pub fn has_device(&self) -> bool {
        self.sink.is_some()
    }

    /// Registers all sound cues of a character pack (sound cue name → WAV bytes + base volume).
    pub fn register_pack(&mut self, pack: &CharacterPack) {
        for (cue, sound) in &pack.definition.sounds {
            if let Some(bytes) = pack.asset(&sound.file) {
                self.cues.insert(
                    cue.clone(),
                    Cue {
                        bytes: bytes.to_vec(),
                        base_volume: sound.volume.clamp(0.0, 1.0),
                    },
                );
            }
        }
    }

    pub fn has_cue(&self, cue: &str) -> bool {
        self.cues.contains_key(cue)
    }

    pub fn cue_count(&self) -> usize {
        self.cues.len()
    }

    /// Plays a cue with the current volume. Unknown cues, muted sound or missing devices are
    /// ignored without errors.
    pub fn play(&mut self, cue: &str) {
        if !self.enabled || self.volume <= 0.0 {
            return;
        }
        let Some(sink) = &self.sink else {
            return;
        };
        let Some(entry) = self.cues.get(cue) else {
            tracing::debug!("sound cue '{cue}' is not provided by any character pack");
            return;
        };
        let volume = (self.volume * entry.base_volume).clamp(0.0, 1.0);
        // rodio 0.23: `stream::play` decodes the raw bytes (WAV is enabled via the `wav` feature).
        match rodio::stream::play(sink.mixer(), Cursor::new(entry.bytes.clone())) {
            Ok(player) => {
                player.set_volume(volume);
                player.detach();
                self.played += 1;
            }
            Err(err) => tracing::warn!("cannot play sound cue '{cue}': {err}"),
        }
    }
}
