//! Cross-crate acceptance test suite for Desktop Kents.
//!
//! The scenarios here drive the real application runtime ([`desktop_kents_app::runtime`]), the
//! engine, the UI, the storage layer, the external pack loader and the renderer's geometry builder
//! together — everything except the OS window and GPU presentation.

#[cfg(test)]
mod acceptance;
