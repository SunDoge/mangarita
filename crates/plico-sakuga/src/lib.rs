//! Compact Sakuga motion controls adapted from Plico Gallery (Apache-2.0,
//! fd96d981, apps/gallery/src/sakuga) and Sakuga VFX (MIT, 58e1fae6).
//! See Sakuga-VFX-MIT.txt. All controls respect reduced motion.
mod effects;
mod impact;
mod progress;
mod tabs;
mod toast;
mod tooltip;

pub use impact::impact_button;
pub use progress::storm_progress;
pub use tabs::streak_tabs;
pub use toast::StreakToast;
pub use tooltip::speech_tooltip;

use plico::Color;
const PAPER: Color = Color::Literal(0xfffdf9);
const INK: Color = Color::Literal(0x301d30);
const BLUSH: Color = Color::Literal(0xffccd9);
const ACCENT: Color = Color::Accent;
const PINK: Color = Color::Literal(0xe93466);
