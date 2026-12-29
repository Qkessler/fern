//! Reusable UI components, in the spirit of Zed's `ui` crate: small `RenderOnce` elements with
//! builder methods and semantic colors from the theme. Import [`prelude`] when building views.

pub mod adaptive;
mod color;
mod components;
pub mod focus_restorer;
mod frond;
pub use frond::Frond;
pub mod motion;
pub mod prelude;
mod swipe;
mod test_id;
pub mod tokens;
mod traits;

pub use adaptive::{InputMode, PaneStack, WidthClass};
pub use color::Color;
pub use components::*;
pub use focus_restorer::FocusRestorer;
pub use icons::IconName;
pub use motion::TouchHighlight;
pub use swipe::{Swipe, on_swipe, tap_outside};
pub use test_id::TestId;
#[cfg(any(test, feature = "test-hooks"))]
pub use test_id::painted;
pub use traits::{Clickable, Disableable, Toggleable};
