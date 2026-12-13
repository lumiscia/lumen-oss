//! The playback params `media_in` and `clip` share.

use lumen_media::frames::RangeEnd;

/// What fills the time past the end of the selected content. It is a literal, so whether
/// playback needs the content's length is known before the first frame.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Default,
    serde::Deserialize,
    lumen_macros::NodeEnum,
    lumen_macros::Delegate,
)]
#[serde(rename_all = "snake_case")]
#[repr(i64)]
#[delegate(kind = "enum")]
pub enum PlaybackEnd {
    /// Nothing.
    #[default]
    Hide = 0,
    /// The content's last frame.
    Hold = 1,
    /// The content again from its start.
    Loop = 2,
    /// The content backwards, then forwards again, showing its first and last frames once a
    /// turn.
    PingPong = 3,
}

impl From<PlaybackEnd> for RangeEnd {
    fn from(end: PlaybackEnd) -> Self {
        match end {
            PlaybackEnd::Hide => Self::Hide,
            PlaybackEnd::Hold => Self::Hold,
            PlaybackEnd::Loop => Self::Loop,
            PlaybackEnd::PingPong => Self::PingPong,
        }
    }
}

/// The param that needs the content's length when `reverse` and `on_end` are set this way, or
/// `None` when playback works without it.
pub(crate) fn needs_length(reverse: bool, on_end: PlaybackEnd) -> Option<&'static str> {
    if reverse {
        Some("reverse")
    } else if matches!(on_end, PlaybackEnd::Loop | PlaybackEnd::PingPong) {
        Some("on_end")
    } else {
        None
    }
}
