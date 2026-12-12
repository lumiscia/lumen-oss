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
    /// The params a non-empty list in this one replaces, which can't be set beside it.
    #[cfg(feature = "metadata")]
    pub replaces: &'static [&'static str],
}

#[cfg(feature = "metadata")]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PropertyConstraints {
    /// The range an editor offers. `bounds` is the range the engine holds literals to.
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub bounds: LiteralBounds,
    pub step: Option<f64>,
    pub format: Option<&'static str>,
    pub multiline: bool,
    pub recommended_rows: Option<u32>,
    pub role: Option<&'static str>,
}

/// The numbers a param's literals may be, which the engine checks as it parses them and the
/// schema states. Expressions are not held to them.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct LiteralBounds {
    pub min: Option<f64>,
    /// Whether `min` itself is refused.
    pub exclusive_min: bool,
    pub max: Option<f64>,
    /// Literals strictly between these two are refused.
    pub gap: Option<(f64, f64)>,
}

impl LiteralBounds {
    pub fn contains(&self, value: f64) -> bool {
        let above_min = match self.min {
            Some(min) if self.exclusive_min => value > min,
            Some(min) => value >= min,
            None => true,
        };
        let in_gap = self
            .gap
            .is_some_and(|(from, to)| value > from && value < to);
        above_min && self.max.is_none_or(|max| value <= max) && !in_gap
    }

    /// What is wrong with the literal `value` of the param at `path`, if anything.
    pub fn check(&self, value: f64, path: &str) -> Result<(), String> {
        if self.contains(value) {
            Ok(())
        } else {
            Err(format!(
                "`{path}` must be {}, got {}",
                self.describe(),
                number_text(value)
            ))
        }
    }

    /// The numbers within the bounds, in words: "at least 0", "0 or from 3 to 16".
    fn describe(&self) -> String {
        if let Some((from, to)) = self.gap {
            let below = Self {
                max: Some(from),
                gap: None,
                ..*self
            };
            let above = Self {
                min: Some(to),
                exclusive_min: false,
                gap: None,
                ..*self
            };
            let below = if self.min == Some(from) && !self.exclusive_min {
                number_text(from)
            } else {
                below.describe()
            };
            return format!("{below} or {}", above.describe());
        }
        let min = self.min.map(number_text);
        let max = self.max.map(number_text);
        match (min, max) {
            (Some(min), Some(max)) if self.exclusive_min => {
                format!("greater than {min} and at most {max}")
            }
            (Some(min), Some(max)) => format!("from {min} to {max}"),
            (Some(min), None) if self.exclusive_min => format!("greater than {min}"),
            (Some(min), None) => format!("at least {min}"),
            (None, Some(max)) => format!("at most {max}"),
            (None, None) => "a number".to_string(),
        }
    }
}

/// `value` as a message shows it, in exponent form when it is too long to read otherwise.
fn number_text(value: f64) -> String {
    if value != 0.0 && !(1e-6..1e15).contains(&value.abs()) {
        format!("{value:e}")
    } else {
        value.to_string()
    }
}

/// [`LiteralBounds::check`] for the literal `value` parses to, if it is a number.
pub fn check_literal_bounds<D: super::DelegateEvaluable>(
    value: &D,
    bounds: &LiteralBounds,
    path: &str,
) -> Result<(), String> {
    match value.read() {
        Some(super::PropertyRead::Value(Some(crate::expr::ExpressionValue::Number(number)))) => {
            bounds.check(number, path)
        }
        _ => Ok(()),
    }
}

/// What is wrong with params `fields` that set `param` to a non-empty list beside any of
/// `replaced`, the params that list replaces, if anything is.
pub fn replaced_params_error(
    fields: &serde_json::Map<String, serde_json::Value>,
    param: &str,
    replaced: &[&str],
) -> Option<String> {
    let lists_any = fields
        .get(param)
        .and_then(serde_json::Value::as_array)
        .is_some_and(|items| !items.is_empty());
    if !lists_any {
        return None;
    }
    let set: Vec<String> = replaced
        .iter()
        .filter(|name| fields.contains_key(**name))
        .map(|name| format!("`{name}`"))
        .collect();
    (!set.is_empty()).then(|| {
        format!(
            "`{param}` has entries of its own, so it can't be set together with {}",
            set.join(", ")
        )
    })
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

#[cfg(test)]
mod tests {
    use super::LiteralBounds;

    #[test]
    fn literal_bounds_name_the_numbers_they_allow() {
        let blades = LiteralBounds {
            min: Some(0.0),
            max: Some(16.0),
            gap: Some((0.0, 3.0)),
            ..Default::default()
        };
        assert!(
            [0.0, 3.0, 16.0]
                .into_iter()
                .all(|value| blades.contains(value))
        );
        assert!(
            ![1.0, 2.9, 17.0]
                .into_iter()
                .any(|value| blades.contains(value))
        );
        let rows = [
            (
                LiteralBounds {
                    min: Some(0.0),
                    exclusive_min: true,
                    ..Default::default()
                },
                0.0,
                "greater than 0",
            ),
            (
                LiteralBounds {
                    min: Some(1.0),
                    max: Some(64.0),
                    ..Default::default()
                },
                65.0,
                "from 1 to 64",
            ),
            (
                LiteralBounds {
                    min: Some(-1.0),
                    gap: Some((-1.0, 0.0)),
                    ..Default::default()
                },
                -0.5,
                "-1 or at least 0",
            ),
            (blades, 2.0, "0 or from 3 to 16"),
            (
                LiteralBounds {
                    max: Some(1e6),
                    ..Default::default()
                },
                1e40,
                "at most 1000000",
            ),
        ];
        for (bounds, value, allowed) in rows {
            let error = bounds.check(value, "p").unwrap_err();
            assert!(
                error.starts_with(&format!("`p` must be {allowed}, got ")),
                "{error}"
            );
        }
    }
}
