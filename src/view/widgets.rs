//! Editor chrome widgets using caller-owned IDs and actions.

mod command_palette;
mod status_bar;
mod tab_bar;

pub(crate) use command_palette::{
    CommandPalette, CommandPaletteEvent, CommandPaletteState, CommandPaletteStyle, PaletteItem,
};
pub(crate) use status_bar::{StatusBarStyle, StatusItem};
pub(super) use status_bar::panel_toggle;
pub(crate) use tab_bar::{TabBar, TabBarEvent, TabBarStyle, TabItem};

#[cfg(test)]
mod tests;
