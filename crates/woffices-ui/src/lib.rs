//! Tema y componentes de Woffices Docs.
//!
//! La UI no conoce adaptadores ni `std::fs`: recibe datos y envía comandos.

#![cfg_attr(test, allow(clippy::expect_used, clippy::unwrap_used, clippy::panic))]

pub mod display;
pub mod i18n;
pub mod icons;
pub mod library;
pub mod logo;
pub mod messages;
pub mod onboarding;
pub mod overlays;
pub mod reader;
pub mod scroll;
pub mod search;
pub mod sessions;
pub mod settings;
pub mod theme;
pub mod titlebar;

pub use display::{clean_display_author, clean_display_title};
pub use i18n::{Locale, current_locale, is_english, set_locale, tr};
pub use library::{
    DocSlice, FolderNode, LIBRARY_SEARCH_INPUT_ID, LibraryAction, LibraryCounts, LibraryDocument,
    LibraryMode, LibraryView, QuickLookAction, QuickLookView, ReadingListSummary,
    compute_duplicate_title_ids, compute_duplicate_title_ids_indexed, quick_look_modal_size,
    quick_look_page_rect, render_library, render_library_indexed, render_quick_look,
};
pub use onboarding::{
    OnboardingAction, OnboardingFolder, OnboardingState, OnboardingStats, OnboardingStep,
    render_onboarding,
};
pub use overlays::{
    PALETTE_INPUT_ID, PaletteAction, PaletteContext, PaletteState, PaletteTabItem, SHORTCUT_GROUPS,
    render_licenses_dialog, render_palette, render_palette_cached, render_palette_with_sessions,
    render_shortcuts_dialog,
};
pub use reader::{
    BOOK_TURN_DURATION_MS, BookAction, BookFit, BookOutput, BookSpread, BookTurnState,
    BookViewState, CANVAS_BOTTOM_MARGIN, CANVAS_TOP_MARGIN, CanvasDocument, CanvasEditState,
    CanvasInteraction, CanvasOutput, FIND_INPUT_ID, FindAction, FindState, OPEN_TAB_POPUP_ID,
    ObjectDrag, OutlineAction, OutlineState, OutlineTab, PAGE_GAP, PAGE_INPUT_ID, PageBand,
    PageView, PresentationAction, PresentationFit, PresentationOutput, PresentationState,
    ReaderDocMeta, ReaderHudState, RecentTabItem, RowLayout, SPLIT_DIVIDER_HIT_WIDTH,
    SPLIT_HEADER_HEIGHT, SPREAD_GAP, SplitAction, SplitHeaderState, SplitLeftAction,
    SplitLeftHeaderState, SplitSourceItem, TabAction, TabView, TextDrag, ToolbarAction,
    ToolbarState, book_edge_counts, book_edge_padding, book_fit_zoom, book_fit_zoom_for_mode,
    book_page_spread, book_spread_count, book_spread_pages, book_spread_rects,
    book_spread_rects_with_fit, clamp_split_ratio, presentation_click_action,
    presentation_fit_zoom, presentation_page_rect, render_book, render_canvas, render_find_bar,
    render_outline, render_outline_panel, render_presentation, render_reader_hud,
    render_split_divider, render_split_header, render_split_left_header, render_split_status,
    render_tabs, render_toolbar,
};
pub use scroll::{
    FRAME_TARGET, OMEGA_NAV, OMEGA_TOUCHPAD, OMEGA_TOUCHPAD_FLICK, OMEGA_WHEEL, ScrollSpring,
    WheelInput, begin_scroll_frame, request_smooth_repaint, reset_smooth_scroll,
    route_smooth_wheel, smooth_scroll_show, smooth_scroll_show_rows,
};
pub use search::{
    MAX_SEARCH_HISTORY, SEARCH_INPUT_ID, SearchAction, SearchResultItem, SearchScope, SearchView,
    record_search_history, render_search,
};
pub use sessions::{
    SESSION_NAME_INPUT_ID, StudySessionAction, StudySessionItem, StudySessionsState,
    render_study_sessions_dialog,
};
pub use settings::{
    DensityPreference, FileAssociationStatus, LanguagePreference, OcrEngineUiPreference,
    OcrUiStatus, SettingsAction, SettingsModel, SettingsSection, SettingsState,
    StartViewPreference, UiFontPreference, UiThemePreference, ZoomPreference, render_settings,
};
pub use theme::{
    ModalConfig, ModalTone, Theme, bottom_rule, close_icon_button, context_menu_frame,
    context_menu_item, context_menu_item_tipped, floating_panel_frame, ghost_button,
    hairline_divider, hairline_divider_spaced, kbd_pill, left_rule, metric_cell, modal_body,
    modal_callout, modal_danger_button, modal_dialog, modal_footer, modal_primary_button,
    modal_primary_button_enabled, modal_secondary_button, paint_focus_ring, panel_action_row,
    panel_primary_button, panel_secondary_button, paper_swatch, reader_theme_label, right_rule,
    scroll_gutter, semantic_pill, styled_popup_below_widget, top_rule,
};
pub use titlebar::{
    TITLEBAR_HEIGHT, TITLEBAR_TABS_HEIGHT, TitlebarTabOptions, render_resize_edges,
    render_titlebar, render_titlebar_with_tabs, resize_direction_at,
};
