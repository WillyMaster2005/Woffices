//! Tema y componentes de Woffices Docs.
//!
//! La UI no conoce adaptadores ni `std::fs`: recibe datos y envÃ­a comandos.

#![cfg_attr(test, allow(clippy::expect_used, clippy::unwrap_used, clippy::panic))]

pub mod icons;
pub mod library;
pub mod logo;
pub mod onboarding;
pub mod overlays;
pub mod reader;
pub mod search;
pub mod settings;
pub mod theme;

pub use library::{
    LIBRARY_SEARCH_INPUT_ID, LibraryAction, LibraryCounts, LibraryDocument, LibraryMode,
    LibraryView, render_library,
};
pub use onboarding::{
    OnboardingAction, OnboardingFolder, OnboardingState, OnboardingStats, OnboardingStep,
    render_onboarding,
};
pub use overlays::{
    PALETTE_INPUT_ID, PaletteAction, PaletteState, SHORTCUT_GROUPS, render_palette,
    render_shortcuts_dialog,
};
pub use reader::{
    CanvasOutput, FIND_INPUT_ID, FindAction, FindState, PAGE_GAP, PAGE_INPUT_ID, PageBand,
    PageView, RecentTabItem, TabAction, TabView, TextDrag, ToolbarAction, render_canvas,
    render_empty_state, render_find_bar, render_outline, render_tabs, render_toolbar,
};
pub use search::{SEARCH_INPUT_ID, SearchAction, SearchScope, SearchView, render_search};
pub use settings::{
    SettingsAction, SettingsModel, SettingsSection, SettingsState, ZoomPreference, render_settings,
};
pub use theme::{Theme, bottom_rule, reader_theme_label, right_rule, top_rule};
