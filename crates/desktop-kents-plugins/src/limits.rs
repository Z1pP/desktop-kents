//! Hard limits applied to external character packs.
//!
//! Packs are user-supplied data from the `plugins/` directory, so the loader never trusts their
//! size or contents: every file, image and collection is bounded. The defaults are generous enough
//! for a complete pixel-art character (dozens of frames, a few sounds) while keeping a malicious
//! or broken pack from exhausting memory during loading.

/// Size and count limits for one external pack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackLimits {
    /// Maximum number of files in a pack directory.
    pub max_files: usize,
    /// Maximum size of a single file in bytes.
    pub max_file_bytes: u64,
    /// Maximum total size of all files in a pack in bytes.
    pub max_total_bytes: u64,
    /// Maximum size of `manifest.json` in bytes.
    pub max_manifest_bytes: u64,
    /// Maximum size of `character.json` and `config/items.json` in bytes.
    pub max_definition_bytes: u64,
    /// Maximum size of a WAV sound file in bytes.
    pub max_sound_bytes: u64,
    /// Maximum width or height of any image in pixels.
    pub max_image_dimension: u32,
    /// Maximum pixel count of any image (`width × height`).
    pub max_image_pixels: u64,
    /// Maximum number of animation clips.
    pub max_animations: usize,
    /// Maximum number of frames in one animation clip.
    pub max_frames: u32,
    /// Maximum number of item definitions in a pack.
    pub max_items: usize,
    /// Maximum number of phrase lines per phrase category.
    pub max_phrases_per_category: usize,
    /// Maximum length of a single phrase line in characters.
    pub max_phrase_chars: usize,
}

impl Default for PackLimits {
    fn default() -> Self {
        Self {
            max_files: 256,
            max_file_bytes: 4 * 1024 * 1024,
            max_total_bytes: 24 * 1024 * 1024,
            max_manifest_bytes: 64 * 1024,
            max_definition_bytes: 2 * 1024 * 1024,
            max_sound_bytes: 2 * 1024 * 1024,
            max_image_dimension: 4096,
            max_image_pixels: 16 * 1024 * 1024,
            max_animations: 64,
            max_frames: 64,
            max_items: 64,
            max_phrases_per_category: 400,
            max_phrase_chars: 400,
        }
    }
}
