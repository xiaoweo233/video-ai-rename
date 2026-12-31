//! Native support for videoAIrename: media probing, TinyASR/Whisper speech,
//! safe file commits, resource management and config persistence.

use nsh_core::prelude::*;

/// Text helpers shared with TSX while the full native layer is being built.
#[module]
pub struct Native;

#[module]
impl Native {
    /// Returns the native library version.
    pub fn version() -> String {
        "0.1.0".to_owned()
    }
}

/// The nshm exports to TSX, imported from `videoairename-native`.
#[native_module("videoairename-native")]
fn native(registry: &mut Registry) {
    registry.module::<Native>();
}
