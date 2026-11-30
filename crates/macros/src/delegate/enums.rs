use super::*;

fn enum_delegate_variant_tokens(variant: &Variant) -> Result<proc_macro2::TokenStream> {
    let ident = &variant.ident;
    Ok(match &variant.fields {
        Fields::Unit => quote!(#ident),
        Fields::Unnamed(fields) => {
            let fields = fields.unnamed.iter().map(|field| {
                let ty = &field.ty;
                quote!(<#ty as ::lumen_engine::node::Delegated>::Delegate)
            });
            quote!(#ident(#(#fields),*))
        }
        Fields::Named(fields) => {
            let fields = fields.named.iter().map(|field| {
                let ident = field.ident.as_ref().expect("named field");
                let ty = &field.ty;
                quote!(#ident: <#ty as ::lumen_engine::node::Delegated>::Delegate)
            });
            quote!(#ident { #(#fields),* })
        }
    })
}

fn enum_from_match_tokens(
    enum_ident: &Ident,
    variant: &Variant,
) -> Result<proc_macro2::TokenStream> {
    let ident = &variant.ident;
    Ok(match &variant.fields {
        Fields::Unit => quote!(#enum_ident::#ident => Self::#ident),
        Fields::Unnamed(fields) => {
            let vars = (0..fields.unnamed.len())
                .map(|index| format_ident!("field_{index}"))
                .collect::<Vec<_>>();
            quote!(
                #enum_ident::#ident(#(#vars),*) => Self::#ident(
                    #(::lumen_engine::node::Delegated::into_delegate(#vars)),*
                )
            )
        }
        Fields::Named(fields) => {
            let vars = fields
                .named
                .iter()
                .map(|field| field.ident.clone().expect("named field"))
                .collect::<Vec<_>>();
            quote!(
                #enum_ident::#ident { #(#vars),* } => Self::#ident {
                    #(#vars: ::lumen_engine::node::Delegated::into_delegate(#vars)),*
                }
            )
        }
    })
}

fn enum_eval_match_tokens(
    enum_ident: &Ident,
    variant: &Variant,
) -> Result<proc_macro2::TokenStream> {
    let ident = &variant.ident;
    Ok(match &variant.fields {
        Fields::Unit => quote!(Self::#ident => Ok(#enum_ident::#ident)),
        Fields::Unnamed(fields) => {
            let vars = (0..fields.unnamed.len())
                .map(|index| format_ident!("field_{index}"))
                .collect::<Vec<_>>();
            quote!(
                Self::#ident(#(#vars),*) => Ok(#enum_ident::#ident(
                    #(::lumen_engine::node::DelegateEvaluable::eval(#vars, ctx)?),*
                ))
            )
        }
        Fields::Named(fields) => {
            let vars = fields
                .named
                .iter()
                .map(|field| field.ident.clone().expect("named field"))
                .collect::<Vec<_>>();
            quote!(
                Self::#ident { #(#vars),* } => Ok(#enum_ident::#ident {
                    #(#vars: ::lumen_engine::node::DelegateEvaluable::eval(#vars, ctx)?),*
                })
            )
        }
    })
}

fn enum_for_each_expression_match_tokens(variant: &Variant) -> proc_macro2::TokenStream {
    let ident = &variant.ident;
    match &variant.fields {
        Fields::Unit => quote!(Self::#ident => {}),
        Fields::Unnamed(fields) => {
            let vars = (0..fields.unnamed.len())
                .map(|index| format_ident!("field_{index}"))
                .collect::<Vec<_>>();
            quote!(
                Self::#ident(#(#vars),*) => {
                    #(::lumen_engine::node::DelegateEvaluable::for_each_expression(#vars, f);)*
                }
            )
        }
        Fields::Named(fields) => {
            let vars = fields
                .named
                .iter()
                .map(|field| field.ident.clone().expect("named field"))
                .collect::<Vec<_>>();
            quote!(
                Self::#ident { #(#vars),* } => {
                    #(::lumen_engine::node::DelegateEvaluable::for_each_expression(#vars, f);)*
                }
            )
        }
    }
}

fn enum_to_int_match_tokens(variant: &Variant) -> Result<proc_macro2::TokenStream> {
    let ident = &variant.ident;
    Ok(quote!(Self::#ident => Self::#ident as i64))
}

fn enum_from_int_match_tokens(variant: &Variant) -> Result<proc_macro2::TokenStream> {
    let ident = &variant.ident;
    Ok(quote!(value if value == Self::#ident as i64 => ::core::option::Option::Some(Self::#ident)))
}

fn enum_field_types(variants: &Punctuated<Variant, Token![,]>) -> Vec<Type> {
    variants
        .iter()
        .flat_map(|variant| match &variant.fields {
            Fields::Unit => Vec::new(),
            Fields::Unnamed(fields) => fields
                .unnamed
                .iter()
                .map(|field| field.ty.clone())
                .collect::<Vec<_>>(),
            Fields::Named(fields) => fields
                .named
                .iter()
                .map(|field| field.ty.clone())
                .collect::<Vec<_>>(),
        })
        .collect()
}
pub(crate) fn expand_enum_delegate(
    input: &DeriveInput,
    variants: &Punctuated<Variant, Token![,]>,
) -> Result<proc_macro2::TokenStream> {
    let ident = &input.ident;
    let delegate = parse_delegate_attr(input)?;
    let delegate_ident = delegate.name.clone();
    let expressions = delegate.expressions;
    let is_enum_kind = delegate
        .kind
        .as_ref()
        .is_some_and(|kind| kind == "enum" || kind == "Enum");
    // Without a `kind`, the type implements `NodeParamType` itself.
    let node_meta_type_impl = delegate.kind.as_ref().map(|kind| {
        let property_kind = property_kind_tokens(kind);
        let enum_def_method = is_enum_kind.then(|| {
            quote! {
                fn enum_def() -> ::core::option::Option<&'static ::lumen_engine::node::EnumDef> {
                    ::core::option::Option::Some(<#ident as ::lumen_engine::node::NodeEnum>::enum_def())
                }
            }
        });
        quote! {
            impl ::lumen_engine::node::NodeParamType for #ident {
                fn property_kind() -> ::lumen_engine::node::PropertyKind {
                    #property_kind
                }
                #enum_def_method
            }
        }
    });
    let mut delegate_variants = variants
        .iter()
        .map(enum_delegate_variant_tokens)
        .collect::<Result<Vec<_>>>()?;
    let mut eval_matches = variants
        .iter()
        .map(|variant| enum_eval_match_tokens(ident, variant))
        .collect::<Result<Vec<_>>>()?;
    let mut for_each_expression_matches = variants
        .iter()
        .map(enum_for_each_expression_match_tokens)
        .collect::<Vec<_>>();
    if expressions {
        for_each_expression_matches.push(quote!(
            Self::Expr(deferred) => ::lumen_engine::node::DelegateEvaluable::for_each_expression(deferred, f)
        ));
        delegate_variants.push(quote!(Expr(::lumen_engine::node::Deferred<#ident>)));
        eval_matches.push(quote!(
            Self::Expr(deferred) => ::lumen_engine::node::DelegateEvaluable::eval(deferred, ctx)
        ));
    }
    let from_matches = variants
        .iter()
        .map(|variant| enum_from_match_tokens(ident, variant))
        .collect::<Result<Vec<_>>>()?;
    let assert_field_types = enum_field_types(variants)
        .into_iter()
        .map(|ty| quote!(__lumen_delegate_assert_delegated::<#ty>();))
        .collect::<Vec<_>>();
    let deferred_value_impl = if is_enum_kind {
        let to_int_matches = variants
            .iter()
            .map(enum_to_int_match_tokens)
            .collect::<Result<Vec<_>>>()?;
        let from_int_matches = variants
            .iter()
            .map(enum_from_int_match_tokens)
            .collect::<Result<Vec<_>>>()?;
        quote! {
            impl ::lumen_engine::node::ParamValue for #ident {
                const ACCEPTS_EXPRESSIONS: bool = true;

                fn from_json_value(
                    value: &::serde_json::Value,
                    path: &str,
                ) -> ::core::result::Result<Self, ::std::string::String> {
                    let name = value
                        .as_str()
                        .ok_or_else(|| ::std::format!("`{path}` expected enum string"))?;
                    <Self as ::lumen_engine::node::NodeEnum>::enum_def()
                        .options
                        .iter()
                        .find(|option| option.name == name || option.aliases.contains(&name))
                        .and_then(|option| Self::from_i64(option.value))
                        .ok_or_else(|| ::std::format!("`{path}` unknown enum value `{name}`"))
                }

                fn from_expression(
                    value: ::lumen_engine::expr::ExpressionValue,
                ) -> ::core::result::Result<Self, ::lumen_engine::error::LumenError> {
                    let value = ::lumen_engine::node::enum_value(
                        value,
                        <Self as ::lumen_engine::node::NodeEnum>::enum_def(),
                    )?;
                    Self::from_i64(value).ok_or_else(|| {
                        ::lumen_engine::error::LumenError::evaluate(::std::format!(
                            "{value} is not a value of {}",
                            ::core::stringify!(#ident)
                        ))
                    })
                }

                fn to_json_value(&self) -> ::serde_json::Value {
                    let value = self.to_i64();
                    let option = <Self as ::lumen_engine::node::NodeEnum>::enum_def()
                        .options
                        .iter()
                        .find(|option| option.value == value)
                        .expect("every variant has an enum option");
                    ::serde_json::Value::from(option.name)
                }

                fn to_expression(&self) -> ::core::option::Option<::lumen_engine::expr::ExpressionValue> {
                    ::core::option::Option::Some(::lumen_engine::expr::ExpressionValue::Number(self.to_i64() as f64))
                }
            }

            impl #ident {
                pub fn to_i64(self) -> i64 {
                    match self {
                        #(#to_int_matches,)*
                    }
                }

                pub fn from_i64(value: i64) -> ::core::option::Option<Self> {
                    match value {
                        #(#from_int_matches,)*
                        _ => ::core::option::Option::None,
                    }
                }
            }
        }
    } else {
        quote! {}
    };

    let expr_parse_arm = if expressions {
        quote! {
            deferred @ ::lumen_engine::node::Deferred::Expr(_) => Ok(Self::Expr(deferred)),
        }
    } else {
        quote! {
            ::lumen_engine::node::Deferred::Expr(_) => {
                Err(::lumen_engine::json::expression_unsupported(path))
            }
        }
    };
    let expr_json_arm = expressions.then(|| {
        quote! {
            Self::Expr(deferred) => ::lumen_engine::node::DelegateEvaluable::to_json_value(deferred),
        }
    });
    let expr_read_arm = expressions.then(|| {
        quote! {
            Self::Expr(deferred) => ::lumen_engine::node::DelegateEvaluable::read(deferred),
        }
    });
    let accepts_expressions = if expressions {
        quote!(<#ident as ::lumen_engine::node::ParamValue>::ACCEPTS_EXPRESSIONS)
    } else {
        quote!(false)
    };

    Ok(quote! {
        #[derive(Debug, Clone, ::lumen_engine::fingerprint::StructuralHash)]
        pub enum #delegate_ident {
            #(#delegate_variants,)*
        }

        impl ::core::convert::From<#ident> for #delegate_ident {
            fn from(value: #ident) -> Self {
                match value {
                    #(#from_matches,)*
                }
            }
        }

        impl ::core::default::Default for #delegate_ident {
            fn default() -> Self {
                <#ident as ::core::default::Default>::default().into()
            }
        }

        impl #delegate_ident {
            pub fn try_into_evaluated(
                &self,
                ctx: &::lumen_engine::node::DelegateEvalContext<'_>,
            ) -> ::core::result::Result<#ident, ::lumen_engine::error::LumenError> {
                match self {
                    #(#eval_matches,)*
                }
            }

            pub fn into_evaluated(
                self,
            ) -> ::core::result::Result<#ident, ::lumen_engine::error::LumenError> {
                let expr = ::lumen_engine::expr::ExpressionContext::default();
                let ctx = ::lumen_engine::node::DelegateEvalContext::new(
                    ::lumen_engine::node::NodeId::new(0),
                    &expr,
                );
                self.try_into_evaluated(&ctx)
            }
        }

        impl ::lumen_engine::node::Delegated for #ident {
            type Delegate = #delegate_ident;

            fn into_delegate(self) -> Self::Delegate {
                self.into()
            }
        }

        impl ::lumen_engine::node::DelegateEvaluable for #delegate_ident {
            type Evaluated = #ident;

            const ACCEPTS_EXPRESSIONS: bool = #accepts_expressions;

            fn eval(
                &self,
                ctx: &::lumen_engine::node::DelegateEvalContext<'_>,
            ) -> ::core::result::Result<Self::Evaluated, ::lumen_engine::error::LumenError> {
                self.try_into_evaluated(ctx)
            }

            #[allow(unused_variables)]
            fn for_each_expression(&self, f: &mut dyn FnMut(&::lumen_engine::expr::Expression)) {
                match self {
                    #(#for_each_expression_matches,)*
                }
            }

            fn from_json_value(
                value: &::serde_json::Value,
                path: &str,
            ) -> ::core::result::Result<Self, ::std::string::String> {
                match <::lumen_engine::node::Deferred<#ident> as ::lumen_engine::node::DelegateEvaluable>::from_json_value(value, path)? {
                    ::lumen_engine::node::Deferred::Value(value) => Ok(value.into()),
                    #expr_parse_arm
                }
            }

            fn to_json_value(&self) -> ::core::option::Option<::serde_json::Value> {
                match self {
                    #expr_json_arm
                    _ => Some(::lumen_engine::node::ParamValue::to_json_value(
                        &self
                            .clone()
                            .into_evaluated()
                            .expect("delegate enum literals cannot contain expressions"),
                    )),
                }
            }

            fn read(&self) -> ::core::option::Option<::lumen_engine::node::PropertyRead<'_>> {
                match self {
                    #expr_read_arm
                    _ => Some(::lumen_engine::node::PropertyRead::Value(
                        ::lumen_engine::node::ParamValue::to_expression(
                            &self
                                .clone()
                                .into_evaluated()
                                .expect("delegate enum literals cannot contain expressions"),
                        ),
                    )),
                }
            }
        }

        #node_meta_type_impl
        #deferred_value_impl

        const _: fn() = || {
            fn __lumen_delegate_assert_delegated<T: ::lumen_engine::node::Delegated>() {}
            #(#assert_field_types)*
        };
    })
}
