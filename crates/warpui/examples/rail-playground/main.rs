//! Visual playground for the projects-rail tile rendering.
//!
//! Run with:
//!
//!     cargo run --example rail-playground --package warpui
//!
//! Why this exists: the real rail lives in `app/src/workspace/rail/`,
//! which transitively imports the entire `warp` crate graph. Touching a
//! pixel forces a 30-90 s recompile. This playground depends only on
//! `warpui` + `warpui_core`, so changes here recompile in ~5 s and let
//! you tune sizing, hover, opacity, and accent styling at conversational
//! speed.
//!
//! Workflow: iterate on the values in `root_view.rs` here, copy the
//! winning numbers back to `app/src/workspace/rail/view.rs`. The constants
//! in both files are intentionally named the same (`RAIL_ITEM_SIZE`,
//! `RAIL_HOVER_TILE_OPACITY`, etc.) to make the mapping obvious.
//!
//! NOT a unit-tested mirror — the playground reproduces the visual
//! intent, not every behavior. Theme colors are hardcoded approximations
//! of the dark-theme tokens used in production.

use anyhow::{anyhow, Result};
use std::borrow::Cow;

pub mod root_view;

extern crate warpui;
use rust_embed::RustEmbed;
use warpui::{platform, AssetProvider};

#[derive(Clone, Copy, RustEmbed)]
#[folder = "examples/assets"]
pub struct Assets;

pub static ASSETS: Assets = Assets;

impl AssetProvider for Assets {
    fn get(&self, path: &str) -> Result<Cow<'_, [u8]>> {
        <Assets as RustEmbed>::get(path)
            .map(|f| f.data)
            .ok_or_else(|| anyhow!("no asset exists at path {}", path))
    }
}

fn main() -> Result<()> {
    let app_builder =
        platform::AppBuilder::new(platform::AppCallbacks::default(), Box::new(ASSETS), None);
    let _ = app_builder.run(move |ctx| {
        ctx.add_window(
            warpui::AddWindowOptions::default(),
            root_view::RootView::new,
        );
    });
    Ok(())
}
