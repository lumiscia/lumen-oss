use super::ids::NodeId;
use super::media_source::MediaParam;
use super::ports::{InputPortDef, OutputPortDef, OutputRef, PortKind};

/// What a param holds. The scalar kinds are variants; a compound type declares its own
/// [`ParamTypeDef`] beside its parser.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PropertyKind {
    Float,
    Int,
    Bool,
    String,
    Color,
    Vec2,
    Vec3,
    Enum,
    Custom(&'static ParamTypeDef),
}

/// A param type of its own: one Rust type with its own JSON shape.
#[derive(Debug, Clone, Copy)]
pub struct ParamTypeDef {
    /// The name published as `x-lumen-kind`, e.g. "text_content".
    pub name: &'static str,
    /// The JSON schema of a value of this type.
    #[cfg(feature = "metadata")]
    pub schema: fn() -> serde_json::Value,
}

impl PartialEq for ParamTypeDef {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
    }
}

impl Eq for ParamTypeDef {}

impl std::hash::Hash for ParamTypeDef {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.name.hash(state);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnumOptionDef {
    pub name: &'static str,
    pub label: &'static str,
    pub value: i64,
    /// Other names JSON accepts for the option, from its `#[serde(alias)]` attributes.
    pub aliases: &'static [&'static str],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnumDef {
    pub name: &'static str,
    pub options: &'static [EnumOptionDef],
}

pub trait NodeEnum {
    fn enum_def() -> &'static EnumDef;
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PropertyDef {
    pub id: &'static str,
    pub expected: PropertyKind,
    pub enum_def: Option<&'static EnumDef>,
    /// What `#[media(...)]` declares, for a param that names media.
    pub media: Option<MediaParam>,
    #[cfg(feature = "metadata")]
    pub name: &'static str,
    #[cfg(feature = "metadata")]
    pub description: &'static str,
    #[cfg(feature = "metadata")]
    pub constraints: PropertyConstraints,
    /// The whole numbers an integer param's type holds. The engine refuses literals outside them,
    /// and the schema then does too.
    #[cfg(feature = "metadata")]
    pub integer_range: Option<(i64, i64)>,
    /// Whether the param accepts an `"=..."` expression in place of a literal.
    #[cfg(feature = "metadata")]
    pub accepts_expressions: bool,
    /// Whether JSON `null` is accepted: as a value of its own for `Override` fields, and as no
    /// value for fields marked `nullable`.
    #[cfg(feature = "metadata")]
    pub nullable: bool,
    /// Whether a nested object must set the field. Applies to fields without a default.
    #[cfg(feature = "metadata")]
    pub required: bool,
}

#[cfg(feature = "metadata")]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PropertyConstraints {
    pub min: Option<f64>,
    /// Whether the engine refuses literals below `min`, which the schema then does too. Other
    /// ranges are editor hints.
    pub enforced_min: bool,
    pub max: Option<f64>,
    /// Whether the engine refuses literals above `max`, which the schema then does too.
    pub enforced_max: bool,
    /// Literals strictly between these two, which the engine refuses and the schema then does
    /// too.
    pub gap: Option<(f64, f64)>,
    pub step: Option<f64>,
    pub format: Option<&'static str>,
    pub multiline: bool,
    pub recommended_rows: Option<u32>,
    pub role: Option<&'static str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum NodeCategory {
    Compositing = 0,
    Processing = 1,
    Source = 2,
    Output = 3,
    Vector = 4,
    Scene = 5,
}

#[derive(Debug, Clone)]
pub struct NodeSchemaDef {
    pub kind: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub category: NodeCategory,
    pub inputs: &'static [InputPortDef],
    /// What the default `output` outputs.
    pub output: PortKind,
    /// The outputs named beside `output`.
    pub outputs: &'static [OutputPortDef],
    pub properties: Vec<PropertyDef>,
    pub default_properties: Vec<(&'static str, serde_json::Value)>,
}

#[cfg(feature = "metadata")]
pub trait NodeSchema: Default {
    fn schema() -> NodeSchemaDef;
}

pub trait JsonNode: Default {
    /// The node's `type` in JSON.
    const KIND: &'static str;

    fn from_json(
        id: NodeId,
        params: Option<&serde_json::Map<String, serde_json::Value>>,
    ) -> Result<Self, Vec<crate::error::DocumentError>>
    where
        Self: Sized;

    fn set_input_json(
        &mut self,
        port: &str,
        source: OutputRef,
    ) -> Result<(), crate::error::GraphValidationError>;
}
