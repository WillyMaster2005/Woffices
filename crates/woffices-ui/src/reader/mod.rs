pub mod canvas;
pub mod empty;
pub mod find;
pub mod outline;
pub mod tabs;
pub mod toolbar;

pub use canvas::{
    AUTO_SCROLL_BAND, AUTO_SCROLL_MAX, CANVAS_BOTTOM_MARGIN, CANVAS_TOP_MARGIN, CanvasOutput,
    PAGE_GAP, PageBand, PageView, SPREAD_GAP, TextClick, TextClickKind, TextDrag,
    auto_scroll_speed, render_canvas,
};
pub use empty::render_empty_state;
pub use find::{FIND_INPUT_ID, FindAction, FindState, render_find_bar};
pub use outline::{OutlineAction, OutlineState, OutlineTab, render_outline, render_outline_panel};
pub use tabs::{RecentTabItem, TabAction, TabView, render_tabs};
pub use toolbar::{PAGE_INPUT_ID, ToolbarAction, render_reader_hud, render_toolbar};
