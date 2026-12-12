// The composition schema is one large `json!` literal.
#![recursion_limit = "256"]

mod api;
mod runtime;

use std::{collections::BTreeMap, fs, path::Path};

use anyhow::{Context, Result, anyhow, bail};
use lumen_engine::{
    audio::AudioClip,
    node::{
        DEFAULT_OUTPUT, EnumDef, InputPortDef, MediaParam, NodeCategory, NodeKind, NodeParams,
        NodeSchemaDef, PortKind, PropertyDef, PropertyKind,
    },
};
use serde_json::{Map, Value, json};

/// The version of the generated definitions' own format.
const SCHEMA_VERSION: u32 = 1;

/// Writes `composition.schema.json`, `runtime.schema.json` and `openapi.json` into `out_dir`.
pub fn generate(out_dir: &Path) -> Result<()> {
    let schema_json = render_composition_schema_json()?;
    let runtime_json = render_runtime_schema_json()?;
    let openapi_json = render_openapi_json()?;
    fs::create_dir_all(out_dir)
        .with_context(|| format!("failed to create output directory `{}`", out_dir.display()))?;
    write_if_changed(&out_dir.join("composition.schema.json"), &schema_json)?;
    write_if_changed(&out_dir.join("runtime.schema.json"), &runtime_json)?;
    write_if_changed(&out_dir.join("openapi.json"), &openapi_json)
}

pub use api::render_openapi_json;
pub use runtime::render_runtime_schema_json;

/// The composition schema, checked to be a valid JSON Schema.
pub fn render_composition_schema_json() -> Result<String> {
    let schema_json = render_schema()?;
    let schema: Value = serde_json::from_str(&schema_json)?;
    jsonschema::meta::validate(&schema)
        .map_err(|error| anyhow!("generated composition schema is invalid: {error}"))?;
    Ok(schema_json)
}

fn render_schema() -> Result<String> {
    let node_schemas = NodeKind::schemas()
        .into_iter()
        .map(|schema| (schema.kind, schema))
        .collect::<BTreeMap<_, _>>();
    let node_variants = node_schemas
        .values()
        .map(node_schema_json)
        .collect::<Result<Vec<_>>>()?;
    let mut schema = lumen_engine::json::root_schema();
    schema["$schema"] = json!("https://json-schema.org/draft/2020-12/schema");
    schema["x-lumen-schemaVersion"] = json!(SCHEMA_VERSION);
    schema["x-lumen-lumenSchemaVersion"] = json!(lumen_engine::json::SCHEMA_VERSION);
    schema["x-lumen-expressions"] = expressions_json();
    schema["x-lumen-portKinds"] = json!(PortKind::ALL.map(PortKind::name));
    schema["properties"]["nodes"]["items"] = json!({ "oneOf": node_variants });
    let mut defs = Map::new();
    defs.extend(
        lumen_engine::json::schema_defs()
            .into_iter()
            .map(|(name, def)| (name.to_string(), def)),
    );
    defs.extend(value_defs_json());
    defs.extend(kind_defs_json()?);
    schema["$defs"] = Value::Object(defs);
    for media in AudioClip::MEDIA_PARAMS {
        schema["$defs"]["audioClip"]["properties"][media.param]["x-lumen-media"] =
            media_json(media);
    }
    Ok(format!("{}\n", serde_json::to_string_pretty(&schema)?))
}

/// `$defs` of the value shapes shared by the document and node params.
fn value_defs_json() -> Map<String, Value> {
    let Value::Object(defs) = json!({
        "expression": {
            "description": "An expression evaluated per frame in place of a literal value.",
            "type": "string",
            "pattern": "^=([^=]|$)"
        },
        "textString": {
            "description": "Text to show. An expression's value shows as text, so a numeric expression shows its number.",
            "type": "string"
        },
        "color": {
            "oneOf": [
                {
                    "type": "array",
                    "minItems": 3,
                    "maxItems": 4,
                    "items": { "type": "integer", "minimum": 0, "maximum": 255 }
                },
                {
                    "type": "string",
                    "pattern": "^#([0-9a-fA-F]{6}|[0-9a-fA-F]{8})$"
                }
            ]
        },
        "vec2": {
            "type": "array",
            "prefixItems": [{ "type": "number" }, { "type": "number" }],
            "items": false,
            "minItems": 2,
            "maxItems": 2
        },
        "vec3": {
            "type": "array",
            "prefixItems": [{ "type": "number" }, { "type": "number" }, { "type": "number" }],
            "items": false,
            "minItems": 3,
            "maxItems": 3
        }
    }) else {
        unreachable!("the literal is an object")
    };
    defs
}

/// `$defs` of the param kinds whose fields are a delegate's `property_defs()`, and the outer
/// shapes around them that the property metadata can't express. Each carries the TypeScript
/// type name `x-lumen-type`.
fn kind_defs_json() -> Result<Map<String, Value>> {
    use lumen_engine::node::{
        processing::{
            color_curves::MAX_CURVE_POINTS,
            palette::{MAX_PALETTE_COLORS, MIN_PALETTE_COLORS},
        },
        scene::{MAX_INSTANCES, MAX_MATTES},
        source::text_content::{
            TextHighlightDelegate, TextLineDelegate, TextSpanDelegate, TextStrokeDelegate,
        },
        vector::{
            dash::{MAX_DASH_LENGTH, MAX_DASH_LENGTHS},
            drawing::{CastShadowDelegate, MAX_INSTANCES_2D, MAX_SHADOWS},
            paint::{GradientPaintDelegate, GradientStopDelegate, MAX_GRADIENT_STOPS},
        },
    };

    let mut defs = Map::new();
    insert_object_def::<TextSpanDelegate>(&mut defs, "TextSpan", &[])?;
    insert_object_def::<TextLineDelegate>(&mut defs, "TextLine", &[])?;
    insert_object_def::<TextHighlightDelegate>(&mut defs, "TextHighlight", &[])?;
    insert_object_def::<TextStrokeDelegate>(&mut defs, "TextStroke", &[])?;
    insert_def(
        &mut defs,
        "TextContent",
        json!({
            "description": "Text to render: a string, or spans that each override the node's text style.",
            "oneOf": [
                { "type": "string" },
                { "type": "array", "items": { "$ref": "#/$defs/textSpan" } }
            ]
        }),
    );

    insert_def(
        &mut defs,
        "Paint",
        json!({
            "description": "A solid color or a gradient.",
            "oneOf": [{ "$ref": "#/$defs/color" }, { "$ref": "#/$defs/gradientPaint" }]
        }),
    );
    insert_object_def::<GradientPaintDelegate>(
        &mut defs,
        "GradientPaint",
        &[
            (
                "radius",
                json!({ "oneOf": [{ "type": "number" }, { "$ref": "#/$defs/vec2" }] }),
            ),
            (
                "stops",
                json!({
                    "type": "array",
                    "minItems": 1,
                    "maxItems": MAX_GRADIENT_STOPS,
                    "items": { "$ref": "#/$defs/gradientStop" }
                }),
            ),
        ],
    )?;
    let stop = object_schema_json::<GradientStopDelegate>(&mut defs, &[])?;
    insert_def(
        &mut defs,
        "GradientStop",
        json!({
            "description": "A color at a point along a gradient: `{ offset, color }` or `[offset, color]`. The offset and color each take a literal or an expression.",
            "oneOf": [
                stop,
                {
                    "type": "array",
                    "prefixItems": [
                        { "anyOf": [{ "type": "number" }, { "$ref": "#/$defs/expression" }] },
                        { "anyOf": [{ "$ref": "#/$defs/color" }, { "$ref": "#/$defs/expression" }] }
                    ],
                    "minItems": 2,
                    "maxItems": 2
                }
            ]
        }),
    );

    insert_def(
        &mut defs,
        "DashPattern",
        json!({
            "description": "Lengths that a stroke alternately draws and skips, starting with a dash. Each takes a literal or an expression.",
            "type": "array",
            "maxItems": MAX_DASH_LENGTHS,
            "items": {
                "anyOf": [
                    { "type": "number", "minimum": 0, "maximum": MAX_DASH_LENGTH },
                    { "$ref": "#/$defs/expression" }
                ]
            }
        }),
    );
    insert_object_def::<CastShadowDelegate>(&mut defs, "CastShadow", &[])?;
    insert_def(
        &mut defs,
        "Shadows",
        json!({
            "description": "Shadows a shadow_2d casts beneath its drawing, the first lowest. Each field takes a literal or an expression.",
            "type": "array",
            "maxItems": MAX_SHADOWS,
            "items": { "$ref": "#/$defs/castShadow" }
        }),
    );
    insert_def(
        &mut defs,
        "Region",
        json!({
            "description": "A rectangle of pixels, `[x, y, width, height]`. Each number takes an integer or an expression.",
            "type": "array",
            "prefixItems": [
                { "anyOf": [{ "type": "integer" }, { "$ref": "#/$defs/expression" }] },
                { "anyOf": [{ "type": "integer" }, { "$ref": "#/$defs/expression" }] },
                { "anyOf": [{ "type": "integer" }, { "$ref": "#/$defs/expression" }] },
                { "anyOf": [{ "type": "integer" }, { "$ref": "#/$defs/expression" }] }
            ],
            "items": false,
            "minItems": 4,
            "maxItems": 4
        }),
    );
    insert_def(
        &mut defs,
        "FontFeatures",
        json!({
            "description": "OpenType features by four-character tag. 0 turns a feature off, 1 turns it on and larger values select an alternate.",
            "type": "object",
            "propertyNames": { "minLength": 4, "maxLength": 4, "pattern": "^[\\x20-\\x7E]+$" },
            "additionalProperties": {
                "anyOf": [
                    { "type": "integer", "minimum": 0, "maximum": u32::MAX },
                    { "$ref": "#/$defs/expression" }
                ]
            }
        }),
    );
    insert_def(
        &mut defs,
        "InstanceCopy",
        json!({
            "description": "One copy of an `instance_3d`: where it sits, how it is scaled and turned, and its tint. Fields left out take the defaults of the `instance_3d` params of the same names. Every value is a literal.",
            "type": "object",
            "properties": {
                "position": { "$ref": "#/$defs/vec3", "default": [0, 0, 0] },
                "rotation": { "$ref": "#/$defs/vec3", "default": [0, 0, 0] },
                "scale": { "$ref": "#/$defs/vec3", "default": [1, 1, 1] },
                "tint": { "$ref": "#/$defs/color", "default": [255, 255, 255] }
            },
            "additionalProperties": false
        }),
    );
    insert_def(
        &mut defs,
        "InstanceCopies",
        json!({
            "description": "Copies an `instance_3d` places, each given literally. The list can't be an expression.",
            "type": "array",
            "maxItems": MAX_INSTANCES,
            "items": { "$ref": "#/$defs/instanceCopy" }
        }),
    );
    insert_def(
        &mut defs,
        "Instance2dCopy",
        json!({
            "description": "One copy of an `instance_2d`: where it sits, how it is scaled and turned, its opacity and its tint. Fields left out take the defaults of the `instance_2d` params of the same names. Every value is a literal.",
            "type": "object",
            "properties": {
                "position": { "$ref": "#/$defs/vec2", "default": [0, 0] },
                "scale": { "$ref": "#/$defs/vec2", "default": [1, 1] },
                "rotation": { "type": "number", "default": 0 },
                "anchor": { "$ref": "#/$defs/vec2", "default": [0, 0] },
                "opacity": { "type": "number", "default": 1 },
                "tint": { "$ref": "#/$defs/color", "default": [255, 255, 255, 255] }
            },
            "additionalProperties": false
        }),
    );
    insert_def(
        &mut defs,
        "Instance2dCopies",
        json!({
            "description": "Copies an `instance_2d` places, each given literally. The list can't be an expression.",
            "type": "array",
            "maxItems": MAX_INSTANCES_2D,
            "items": { "$ref": "#/$defs/instance2dCopy" }
        }),
    );
    insert_def(
        &mut defs,
        "Instance2dData",
        json!({
            "description": "Numbers for the copies of an `instance_2d`, as named lists that its per-copy params read with `instance_data('name')`. Names are identifiers. Every number is a literal.",
            "type": "object",
            "propertyNames": { "pattern": "^[A-Za-z_][A-Za-z0-9_]*$" },
            "additionalProperties": {
                "type": "array",
                "maxItems": MAX_INSTANCES,
                "items": { "type": "number" }
            }
        }),
    );
    insert_def(
        &mut defs,
        "MatteNames",
        json!({
            "description": "Matte names, one for each channel of a `render_3d`'s `matte` output in turn: red, green, blue and alpha. Each is a literal, listed once.",
            "type": "array",
            "maxItems": MAX_MATTES,
            "uniqueItems": true,
            "items": { "type": "string" }
        }),
    );
    insert_def(
        &mut defs,
        "Palette",
        json!({
            "description": "A list of solid sRGB colors. Each is a literal.",
            "type": "array",
            "minItems": MIN_PALETTE_COLORS,
            "maxItems": MAX_PALETTE_COLORS,
            "items": { "$ref": "#/$defs/color" }
        }),
    );
    insert_def(
        &mut defs,
        "ColorCurvePoint",
        json!({
            "description": "A point of a colour curve, `[x, y]`, each in 0..1. Each number takes a literal or an expression.",
            "type": "array",
            "prefixItems": [
                { "anyOf": [{ "type": "number", "minimum": 0, "maximum": 1 }, { "$ref": "#/$defs/expression" }] },
                { "anyOf": [{ "type": "number", "minimum": 0, "maximum": 1 }, { "$ref": "#/$defs/expression" }] }
            ],
            "items": false,
            "minItems": 2,
            "maxItems": 2
        }),
    );
    insert_def(
        &mut defs,
        "ColorCurve",
        json!({
            "description": "A smooth monotone curve through its points, whose `x` must increase. An empty curve is the identity.",
            "type": "array",
            "maxItems": MAX_CURVE_POINTS,
            "items": { "$ref": "#/$defs/colorCurvePoint" }
        }),
    );
    insert_def(
        &mut defs,
        "ColorCurves",
        json!({
            "description": "Tone curves on sRGB-encoded colour: `master` for all channels, then one per channel. A curve left out is the identity. The curves can't be expressions, but their numbers can.",
            "type": "object",
            "properties": {
                "master": { "$ref": "#/$defs/colorCurve" },
                "red": { "$ref": "#/$defs/colorCurve" },
                "green": { "$ref": "#/$defs/colorCurve" },
                "blue": { "$ref": "#/$defs/colorCurve" }
            },
            "additionalProperties": false
        }),
    );
    insert_def(
        &mut defs,
        "ShaderUniformComponent",
        json!({ "anyOf": [{ "type": "number" }, { "$ref": "#/$defs/expression" }] }),
    );
    insert_def(
        &mut defs,
        "ShaderUniformValue",
        json!({
            "description": "A shader uniform field value: a number, a 2-4 component vector, an expression, or a hex colour for vec3<f32> and vec4<f32> fields. An array field takes an array of such values, one per element.",
            "anyOf": [
                { "type": "number" },
                {
                    "type": "array",
                    "minItems": 2,
                    "maxItems": 4,
                    "items": { "$ref": "#/$defs/shaderUniformComponent" }
                },
                {
                    "type": "array",
                    "items": {
                        "anyOf": [
                            { "$ref": "#/$defs/shaderUniformComponent" },
                            { "type": "string", "pattern": "^#([0-9a-fA-F]{6}|[0-9a-fA-F]{8})$" },
                            {
                                "type": "array",
                                "minItems": 3,
                                "maxItems": 4,
                                "items": { "$ref": "#/$defs/shaderUniformComponent" }
                            }
                        ]
                    }
                },
                { "$ref": "#/$defs/expression" },
                { "type": "string", "pattern": "^#([0-9a-fA-F]{6}|[0-9a-fA-F]{8})$" }
            ]
        }),
    );
    insert_def(
        &mut defs,
        "ShaderUniforms",
        json!({
            "description": "Shader uniform values by field name, checked against the shader's uniform struct when the node compiles.",
            "type": "object",
            "additionalProperties": { "$ref": "#/$defs/shaderUniformValue" }
        }),
    );
    insert_def(
        &mut defs,
        "ClipPropValue",
        json!({
            "description": "A value for a template prop: a literal of the prop's type, or an expression in the clip's time.",
            "anyOf": [
                { "type": "number" },
                { "type": "string" },
                { "$ref": "#/$defs/vec2" },
                { "$ref": "#/$defs/vec3" },
                { "$ref": "#/$defs/color" }
            ]
        }),
    );
    insert_def(
        &mut defs,
        "ClipProps",
        json!({
            "description": "Prop values a `clip` passes to its template, by prop name.",
            "type": "object",
            "additionalProperties": { "$ref": "#/$defs/clipPropValue" }
        }),
    );
    Ok(defs)
}

fn def_key(type_name: &str) -> String {
    let mut chars = type_name.chars();
    chars
        .next()
        .map(|first| first.to_lowercase().chain(chars).collect())
        .unwrap_or_default()
}

fn insert_def(defs: &mut Map<String, Value>, type_name: &str, mut schema: Value) {
    schema["x-lumen-type"] = json!(type_name);
    defs.insert(def_key(type_name), schema);
}

fn insert_object_def<P: NodeParams>(
    defs: &mut Map<String, Value>,
    type_name: &str,
    value_schemas: &[(&str, Value)],
) -> Result<()> {
    let schema = object_schema_json::<P>(defs, value_schemas)?;
    insert_def(defs, type_name, schema);
    Ok(())
}

/// An object schema with a field per param of `P`, described like node params. Fields marked
/// `required` must be present and have no default. Enum fields reference a `$def` of their
/// enum, and `value_schemas` replaces the value schemas of fields the metadata can't describe.
fn object_schema_json<P: NodeParams>(
    defs: &mut Map<String, Value>,
    value_schemas: &[(&str, Value)],
) -> Result<Value> {
    let defaults = P::default().json_properties();
    let mut fields = Map::new();
    let mut required = Vec::new();
    for property in &P::property_defs() {
        let default = if property.required {
            required.push(property.id);
            None
        } else {
            default_json(property, &defaults)
        };
        let replaced = value_schemas.iter().find(|(id, _)| *id == property.id);
        let value_schema = match (replaced, property.enum_def) {
            (Some((_, schema)), _) => schema.clone(),
            (None, Some(enum_def)) => {
                insert_def(
                    defs,
                    enum_def.name,
                    enum_def_schema_json(property, enum_def),
                );
                json!({ "$ref": format!("#/$defs/{}", def_key(enum_def.name)) })
            }
            (None, None) => value_schema_json(property),
        };
        let mut field = field_schema_json(property, default, value_schema);
        // The param kind describes the field's Rust type, not the replaced shape.
        if let (Some(_), Value::Object(object)) = (replaced, &mut field) {
            object.remove("x-lumen-kind");
        }
        fields.insert(property.id.to_string(), field);
    }
    if let Some(id) = value_schemas
        .iter()
        .map(|(id, _)| id)
        .find(|id| !fields.contains_key(**id))
    {
        bail!("`{id}` is not a field");
    }
    let mut schema =
        json!({ "type": "object", "properties": fields, "additionalProperties": false });
    if !required.is_empty() {
        schema["required"] = json!(required);
    }
    Ok(schema)
}

fn expressions_json() -> Value {
    use lumen_engine::expr::{BUILTINS, FORMS, GLOBALS, NamedEasing, reserved_names};
    let builtins = BUILTINS
        .iter()
        .map(|spec| {
            let args = spec
                .args
                .iter()
                .map(|arg| json!({ "name": arg.name, "kind": arg.kind.name() }))
                .collect::<Vec<_>>();
            json!({
                "name": spec.name,
                "minArgs": spec.min_args,
                "maxArgs": spec.max_args,
                "args": args,
                "returns": spec.returns.name(),
                "doc": spec.doc,
            })
        })
        .collect::<Vec<_>>();
    let globals = GLOBALS
        .iter()
        .map(|global| json!({ "name": global.name, "doc": global.doc }))
        .collect::<Vec<_>>();
    let easings = NamedEasing::ALL
        .into_iter()
        .map(NamedEasing::name)
        .collect::<Vec<_>>();
    let forms = FORMS
        .iter()
        .map(|form| json!({ "name": form.name, "signature": form.signature, "doc": form.doc }))
        .collect::<Vec<_>>();
    let reserved = reserved_names().collect::<Vec<_>>();
    json!({
        "builtins": builtins,
        "easings": easings,
        "forms": forms,
        "globals": globals,
        "reserved": reserved,
    })
}

fn node_schema_json(schema: &NodeSchemaDef) -> Result<Value> {
    let mut properties = Map::new();
    for property in &schema.properties {
        let default = default_json(property, &schema.default_properties);
        properties.insert(
            property.id.to_string(),
            property_schema_json(property, default),
        );
    }
    let mut params = json!({
        "type": "object",
        "properties": properties,
        "additionalProperties": false
    });
    if let Some(replaced) = replaced_params_json(&schema.properties) {
        params["not"] = replaced;
    }
    Ok(json!({
        "title": schema.name,
        "description": schema.description,
        "x-lumen-category": category_name(schema.category),
        "x-lumen-inputs": schema.inputs.iter().map(input_port_json).collect::<Vec<_>>(),
        "x-lumen-outputs": output_ports_json(schema),
        "type": "object",
        "required": ["id", "type"],
        "properties": {
            "id": { "type": "integer", "minimum": 0 },
            "type": { "const": schema.kind },
            "params": params
        },
        "additionalProperties": false
    }))
}

/// What params set together must not match: a param's non-empty list beside any param it
/// replaces. `None` when no param replaces others.
fn replaced_params_json(properties: &[PropertyDef]) -> Option<Value> {
    let rules = properties
        .iter()
        .filter(|property| !property.replaces.is_empty())
        .map(|property| {
            let replaced = property
                .replaces
                .iter()
                .map(|id| json!({ "required": [id] }));
            json!({
                "required": [property.id],
                "properties": { (property.id): { "minItems": 1 } },
                "anyOf": replaced.collect::<Vec<_>>()
            })
        })
        .collect::<Vec<_>>();
    (!rules.is_empty()).then(|| json!({ "anyOf": rules }))
}

/// `output`, then the outputs the kind names beside it, in the order their ports count.
fn output_ports_json(schema: &NodeSchemaDef) -> Vec<Value> {
    let port = |name: &str, kind: PortKind| {
        let mut spec = json!({ "name": name, "kind": kind.name() });
        if kind == PortKind::Raster {
            spec["semantic"] = json!(match name {
                DEFAULT_OUTPUT => "color",
                "matte" => "packed_mattes",
                other => other,
            });
        }
        spec
    };
    let default = port(DEFAULT_OUTPUT, schema.output);
    let named = schema
        .outputs
        .iter()
        .map(|output| port(output.name, output.kind));
    std::iter::once(default).chain(named).collect()
}

fn input_port_json(input: &InputPortDef) -> Value {
    json!({
        "name": input.name,
        "kind": input.kind.name(),
        "optional": input.optional,
        "variadic": input.variadic,
    })
}

fn property_schema_json(property: &PropertyDef, default: Option<Value>) -> Value {
    let mut schema = field_schema_json(property, default, value_schema_json(property));
    // An enum reads as its numeric index rather than the declared value.
    let read = match property.expected {
        PropertyKind::Int | PropertyKind::Float => "number",
        PropertyKind::Bool => "boolean",
        PropertyKind::Color | PropertyKind::String | PropertyKind::Vec2 | PropertyKind::Vec3 => {
            property_kind_name(property.expected)
        }
        PropertyKind::Enum | PropertyKind::Custom(_) => return schema,
    };
    schema["x-lumen-readType"] = json!(read);
    schema
}

fn value_schema_json(property: &PropertyDef) -> Value {
    match property.expected {
        PropertyKind::Float => number_schema_json(property, "number"),
        PropertyKind::Int => number_schema_json(property, "integer"),
        PropertyKind::Bool => json!({ "type": "boolean" }),
        // A single leading `=` parses as an expression; `==` escapes a literal `=`.
        PropertyKind::String if !property.accepts_expressions => {
            json!({ "type": "string", "not": { "pattern": "^=([^=]|$)" } })
        }
        PropertyKind::String if property.constraints.role == Some("text") => {
            json!({ "$ref": "#/$defs/textString" })
        }
        PropertyKind::String => json!({ "type": "string" }),
        PropertyKind::Color => json!({ "$ref": "#/$defs/color" }),
        PropertyKind::Vec2 => json!({ "$ref": "#/$defs/vec2" }),
        PropertyKind::Vec3 => json!({ "$ref": "#/$defs/vec3" }),
        PropertyKind::Enum => enum_schema_json(property),
        PropertyKind::Custom(def) => (def.schema)(),
    }
}

/// A number param's schema with the bounds the engine enforces: its own, else its type's range.
fn number_schema_json(property: &PropertyDef, kind: &str) -> Value {
    let bounds = &property.constraints.bounds;
    let (low, high) = property
        .integer_range
        .map_or((None, None), |(low, high)| (Some(low), Some(high)));
    let mut schema = json!({ "type": kind });
    match (bounds.min, low) {
        (Some(minimum), _) if bounds.exclusive_min => schema["exclusiveMinimum"] = json!(minimum),
        (Some(minimum), _) => schema["minimum"] = json!(minimum),
        (None, Some(low)) => schema["minimum"] = json!(low),
        (None, None) => {}
    }
    if let Some(maximum) = bounds.max {
        schema["maximum"] = json!(maximum);
    } else if let Some(high) = high {
        schema["maximum"] = json!(high);
    }
    if let Some((from, to)) = bounds.gap {
        schema["not"] = json!({ "exclusiveMinimum": from, "exclusiveMaximum": to });
    }
    schema
}

/// The schema of an enum param, which names its Rust enum as `x-lumen-type` so that params
/// sharing an enum share a generated type.
fn enum_schema_json(property: &PropertyDef) -> Value {
    let Some(enum_def) = property.enum_def else {
        return json!({ "type": "string", "enum": [] });
    };
    let values = enum_def.options.iter().map(|option| option.name);
    json!({
        "type": "string",
        "enum": values.collect::<Vec<_>>(),
        "x-lumen-type": enum_def.name,
    })
}

/// The schema of an enum `$def`, which also lists the serde aliases the engine accepts.
fn enum_def_schema_json(property: &PropertyDef, enum_def: &EnumDef) -> Value {
    let mut schema = enum_schema_json(property);
    if let Some(values) = schema["enum"].as_array_mut() {
        let aliases = enum_def.options.iter().flat_map(|option| option.aliases);
        values.extend(aliases.map(|alias| json!(alias)));
    }
    schema
}

/// The schema of an `Override` field: absent inherits, `null` switches the inherited value off.
fn nullable_schema_json(schema: Value) -> Value {
    json!({ "anyOf": [schema, { "type": "null" }] })
}

/// `value_schema` with the param's expression, `null` and metadata keywords.
fn field_schema_json(property: &PropertyDef, default: Option<Value>, value_schema: Value) -> Value {
    let mut schema = if property.accepts_expressions {
        json!({ "anyOf": [value_schema, { "$ref": "#/$defs/expression" }] })
    } else {
        value_schema
    };
    if property.nullable {
        schema = nullable_schema_json(schema);
    }
    if let Value::Object(object) = &mut schema {
        object.insert("title".to_string(), json!(property.name));
        object.insert("description".to_string(), json!(property.description));
        object.insert(
            "x-lumen-kind".to_string(),
            json!(property_kind_name(property.expected)),
        );
        if let Some(default) = default {
            object.insert("default".to_string(), default);
        }
        if let Some(enum_def) = property.enum_def
            && !enum_def.options.is_empty()
        {
            let options = enum_def.options.iter().map(|option| {
                json!({ "name": option.name, "label": option.label, "value": option.value })
            });
            object.insert(
                "x-lumen-enumOptions".to_string(),
                options.collect::<Vec<_>>().into(),
            );
        }
        if let Some(constraints) = constraints_json(property) {
            object.insert("x-lumen-constraints".to_string(), constraints);
        }
        if let Some(media) = &property.media {
            object.insert("x-lumen-media".to_string(), media_json(media));
        }
        if !property.replaces.is_empty() {
            object.insert("x-lumen-replaces".to_string(), json!(property.replaces));
        }
    }
    schema
}

/// The `x-lumen-media` of a param that names media: the kinds it accepts, and the param whose
/// value picks among them.
fn media_json(media: &MediaParam) -> Value {
    let mut json =
        json!({ "kinds": media.kinds.iter().map(|kind| kind.name()).collect::<Vec<_>>() });
    if let Some(selector) = media.selector {
        json["selectedBy"] = json!(selector);
    }
    json
}

/// The editor hints and literal bounds a property sets, or `None` when it sets none.
fn constraints_json(property: &PropertyDef) -> Option<Value> {
    let constraints = &property.constraints;
    let mut hints = Map::new();
    if let Some(min) = constraints.min {
        hints.insert("min".to_string(), json!(min));
    }
    if constraints.bounds.exclusive_min {
        hints.insert("exclusiveMin".to_string(), json!(true));
    }
    if let Some(max) = constraints.max {
        hints.insert("max".to_string(), json!(max));
    }
    if let Some((from, to)) = constraints.bounds.gap {
        hints.insert("gap".to_string(), json!([from, to]));
    }
    if let Some(step) = constraints.step {
        hints.insert("step".to_string(), json!(step));
    }
    if let Some(format) = constraints.format {
        hints.insert("format".to_string(), json!(format));
    }
    if constraints.multiline {
        hints.insert("multiline".to_string(), json!(true));
    }
    if let Some(rows) = constraints.recommended_rows {
        hints.insert("recommendedRows".to_string(), json!(rows));
    }
    if let Some(role) = constraints.role {
        hints.insert("role".to_string(), json!(role));
    }
    (!hints.is_empty()).then_some(Value::Object(hints))
}

fn category_name(category: NodeCategory) -> &'static str {
    match category {
        NodeCategory::Compositing => "compositing",
        NodeCategory::Processing => "processing",
        NodeCategory::Source => "source",
        NodeCategory::Output => "output",
        NodeCategory::Vector => "vector",
        NodeCategory::Scene => "scene",
    }
}

fn property_kind_name(kind: PropertyKind) -> &'static str {
    match kind {
        PropertyKind::Float => "float",
        PropertyKind::Int => "int",
        PropertyKind::Bool => "bool",
        PropertyKind::String => "string",
        PropertyKind::Color => "color",
        PropertyKind::Vec2 => "vec2",
        PropertyKind::Vec3 => "vec3",
        PropertyKind::Enum => "enum",
        PropertyKind::Custom(def) => def.name,
    }
}

/// `property`'s entry in `defaults`, which is absent for optional params and for optional fields
/// of a param kind, since they are unset unless given.
fn default_json(property: &PropertyDef, defaults: &[(&'static str, Value)]) -> Option<Value> {
    defaults
        .iter()
        .find(|(name, _)| *name == property.id)
        .map(|(_, value)| value.clone())
}

fn write_if_changed(path: &Path, content: &str) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("failed to create `{}`", parent.display()))?;
    }
    if matches!(fs::read_to_string(path), Ok(existing) if existing == content) {
        return Ok(());
    }
    fs::write(path, content).with_context(|| format!("failed to write `{}`", path.display()))
}
