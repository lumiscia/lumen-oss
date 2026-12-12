//! Params that name media: declared with `#[media(...)]` on a node's param struct, and read from
//! a node by [`Node::for_each_media_source`](super::Node::for_each_media_source).

use crate::{expr::Expression, media::AssetKind};

use super::Deferred;

/// What `#[media(...)]` declares about a param: which kinds of media it reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MediaParam {
    pub param: &'static str,
    /// Every kind the param accepts, in the order the declaration lists them.
    pub kinds: &'static [AssetKind],
}

/// A media param of a node, with what the node holds in it.
#[derive(Debug, Clone, PartialEq)]
pub struct MediaSource<'a> {
    pub param: &'static str,
    /// The kinds the param reads, any of which the source may be.
    pub kinds: Vec<AssetKind>,
    pub value: MediaValue<'a>,
}

/// What a media param holds.
#[derive(Debug, Clone, PartialEq)]
pub enum MediaValue<'a> {
    /// A source as written: a path, a URL or a name the host binds. Empty when unset.
    Literal(&'a str),
    /// An expression, whose source is known only when it is evaluated.
    Expression(&'a Expression),
}

/// A param type that can name media.
pub trait MediaSourceField {
    fn media_value(&self) -> MediaValue<'_>;
}

impl MediaSourceField for Deferred<String> {
    fn media_value(&self) -> MediaValue<'_> {
        match self {
            Self::Value(source) => MediaValue::Literal(source),
            Self::Expr(expression) => MediaValue::Expression(expression),
        }
    }
}

impl MediaSourceField for String {
    fn media_value(&self) -> MediaValue<'_> {
        MediaValue::Literal(self)
    }
}

impl<'a> MediaSource<'a> {
    /// The source `field` holds for `param`.
    // Called by the derive macros' output.
    #[doc(hidden)]
    pub fn new<F: MediaSourceField>(param: &MediaParam, field: &'a F) -> Self {
        Self {
            param: param.param,
            kinds: param.kinds.to_vec(),
            value: field.media_value(),
        }
    }
}
