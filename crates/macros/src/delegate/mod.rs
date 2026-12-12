use quote::{format_ident, quote};
use syn::{
    Attribute, Data, DeriveInput, Fields, Ident, LitStr, Path, Result, Token, Type, Variant,
    punctuated::Punctuated, spanned::Spanned,
};

use crate::common::{
    MediaAttr, PropertyConstraintsAttr, PropertyDefTokens, doc_lines, ident_value, optional_attr,
    optional_bool, property_kind_tokens, title_from_ident,
};

pub(crate) fn expand_delegate(input: DeriveInput) -> Result<proc_macro2::TokenStream> {
    let structural_hash = crate::structural_hash::expand(&input)?;
    let delegate = match &input.data {
        Data::Struct(data) => structure::expand_struct_delegate(&input, &data.fields),
        Data::Enum(data) => enums::expand_enum_delegate(&input, &data.variants),
        Data::Union(_) => Err(syn::Error::new(
            input.ident.span(),
            "Delegate derive does not support unions",
        )),
    }?;
    Ok(quote!(#structural_hash #delegate))
}

mod enums;
mod structure;

struct DelegateField {
    ident: Ident,
    ty: Type,
    property: PropertyAttr,
}

struct PropertyAttr {
    id: LitStr,
    name: LitStr,
    kind: Option<Ident>,
    enum_type: Option<Path>,
    constraints: PropertyConstraintsAttr,
    constant: bool,
    /// JSON `null` stands for the field being unset, for an `Option` field.
    nullable: bool,
    /// The field must be set when parsing a `properties` struct's JSON.
    required: bool,
    docs: Vec<String>,
    /// The field's type is a group whose params are this struct's own, with no path segment.
    flatten: bool,
    /// Docs that a flattened group's params have in this struct, by param id.
    doc_overrides: Vec<(LitStr, LitStr)>,
    /// What `#[media(...)]` declares about the param.
    media: Option<MediaAttr>,
    /// The param is a length in canvas pixels, scaled by the render scale once evaluated.
    pixels: bool,
    /// The params a non-empty list in this one replaces, which can't be set beside it.
    replaces: Vec<LitStr>,
}

struct DelegateAttr {
    name: Ident,
    kind: Option<Ident>,
    /// Adds an `Expr` variant evaluated through the enum's `ParamValue` impl.
    expressions: bool,
    /// The evaluated struct scales its own pixel lengths through its `PixelScale` impl.
    pixels: bool,
}

fn parse_delegate_attr(input: &DeriveInput) -> Result<DelegateAttr> {
    let mut name = None;
    let mut kind = None;
    let mut expressions = false;
    let mut pixels = false;
    if let Some(attr) = optional_attr(&input.attrs, "delegate") {
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("name") {
                name = Some(meta.value()?.parse::<Ident>()?);
            } else if meta.path.is_ident("kind") {
                kind = Some(ident_value(&meta)?);
            } else if meta.path.is_ident("expressions") {
                expressions = true;
            } else if meta.path.is_ident("pixels") {
                pixels = true;
            } else {
                return Err(meta.error("unknown delegate attribute key"));
            }
            Ok(())
        })?;
    }
    Ok(DelegateAttr {
        name: name.unwrap_or_else(|| format_ident!("{}Delegate", input.ident)),
        kind,
        expressions,
        pixels,
    })
}

fn parse_meta_attr(attrs: &[Attribute], field: &Ident) -> Result<PropertyAttr> {
    let attr = optional_attr(attrs, "meta")
        .ok_or_else(|| syn::Error::new(field.span(), "Delegate fields require #[meta]"))?;
    let mut id = None;
    let mut name = None;
    let mut kind = None;
    let mut enum_type = None;
    let mut constant = false;
    let mut required = false;
    let mut nullable = false;
    let mut constraints = PropertyConstraintsAttr::default();
    let mut flatten = false;
    let mut doc_overrides = Vec::new();
    let mut param_keys = false;
    let mut pixels = false;
    let mut replaces = Vec::new();

    attr.parse_nested_meta(|meta| {
        if meta.path.is_ident("flatten") {
            flatten = true;
            return Ok(());
        }
        if meta.path.is_ident("doc") {
            return meta.parse_nested_meta(|param| {
                let id = param
                    .path
                    .get_ident()
                    .ok_or_else(|| param.error("expected a param id"))?;
                let id = LitStr::new(&id.to_string(), id.span());
                doc_overrides.push((id, param.value()?.parse()?));
                Ok(())
            });
        }
        param_keys = true;
        if meta.path.is_ident("replaces") {
            return meta.parse_nested_meta(|param| {
                let id = param
                    .path
                    .get_ident()
                    .ok_or_else(|| param.error("expected a param id"))?;
                replaces.push(LitStr::new(&id.to_string(), id.span()));
                Ok(())
            });
        }
        if meta.path.is_ident("id") {
            id = Some(meta.value()?.parse()?);
        } else if meta.path.is_ident("name") {
            name = Some(meta.value()?.parse()?);
        } else if meta.path.is_ident("kind") {
            kind = Some(ident_value(&meta)?);
        } else if meta.path.is_ident("enum_type") {
            enum_type = Some(meta.value()?.parse()?);
        } else if meta.path.is_ident("constant") {
            constant = optional_bool(&meta)?;
        } else if meta.path.is_ident("nullable") {
            nullable = optional_bool(&meta)?;
        } else if meta.path.is_ident("required") {
            required = optional_bool(&meta)?;
        } else if meta.path.is_ident("pixels") {
            pixels = optional_bool(&meta)?;
        } else if !constraints.parse_key(&meta)? {
            return Err(meta.error("unknown meta attribute key"));
        }
        Ok(())
    })?;
    constraints.validate(attr)?;
    if flatten && param_keys {
        return Err(syn::Error::new_spanned(
            attr,
            "a `flatten` field's params are the group's own, so it only takes `doc(...)`",
        ));
    }
    if !flatten && !doc_overrides.is_empty() {
        return Err(syn::Error::new_spanned(
            attr,
            "`doc(...)` requires `flatten`",
        ));
    }

    let media = MediaAttr::parse(attrs)?;
    if flatten && media.is_some() {
        return Err(syn::Error::new_spanned(
            attr,
            "`flatten` fields have no media of their own: declare #[media(...)] on the group's fields",
        ));
    }

    Ok(PropertyAttr {
        id: id.unwrap_or_else(|| LitStr::new(&field.to_string(), field.span())),
        name: name
            .unwrap_or_else(|| LitStr::new(&title_from_ident(&field.to_string()), field.span())),
        kind,
        enum_type,
        constraints,
        constant,
        nullable,
        required,
        docs: doc_lines(attrs),
        flatten,
        doc_overrides,
        media,
        pixels,
        replaces,
    })
}

/// The `PropertyDef` of a param. `media` is its `MediaParam`, if it declares one.
fn property_def_tokens(
    property: &PropertyAttr,
    ty: &Type,
    media: proc_macro2::TokenStream,
) -> proc_macro2::TokenStream {
    let (kind, integer_range) = match &property.kind {
        Some(kind) => (property_kind_tokens(kind), quote!(None)),
        None => (
            quote!(<#ty as ::lumen_engine::node::NodeParamType>::property_kind()),
            quote!(<#ty as ::lumen_engine::node::NodeParamType>::integer_range()),
        ),
    };
    let enum_def = match &property.enum_type {
        Some(enum_type) => quote!(Some(<#enum_type as ::lumen_engine::node::NodeEnum>::enum_def())),
        None => quote!(<#ty as ::lumen_engine::node::NodeParamType>::enum_def()),
    };
    let delegate = quote!(<#ty as ::lumen_engine::node::Delegated>::Delegate);
    // Constant fields reject expressions at parse time.
    let accepts_expressions = if property.constant {
        quote!(false)
    } else {
        quote!(<#delegate as ::lumen_engine::node::DelegateEvaluable>::ACCEPTS_EXPRESSIONS)
    };
    let own_nullable = property.nullable;
    let nullable =
        quote!(#own_nullable || <#delegate as ::lumen_engine::node::DelegateEvaluable>::NULLABLE);
    PropertyDefTokens {
        id: &property.id,
        name: &property.name,
        kind,
        integer_range,
        enum_def,
        media,
        docs: &property.docs,
        constraints: &property.constraints,
        accepts_expressions,
        nullable,
        required: property.required,
        replaces: &property.replaces,
    }
    .tokens()
}

fn named_fields(fields: &Fields) -> Result<&Punctuated<syn::Field, Token![,]>> {
    match fields {
        Fields::Named(fields) => Ok(&fields.named),
        _ => Err(syn::Error::new(
            fields.span(),
            "Delegate derive requires named struct fields",
        )),
    }
}
