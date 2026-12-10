//! Compiles a `wgsl_shader`'s source as a native renderer does, so loading reports a shader that
//! doesn't compile. The browser build leaves this to the browser's WebGPU.

use naga::{
    AddressSpace, ImageClass, ImageDimension, Module, ScalarKind, ShaderStage, Span, StorageAccess,
    StorageFormat, TypeInner,
    front::wgsl::Frontend,
    valid::{Capabilities, ModuleInfo, ValidationFlags, Validator},
};

/// Why `assembled`, the user's `source` followed by what the engine appends, fails to compile with
/// naga's WGSL front end and validator as wgpu runs them, or to bind to the node's layout. Every
/// capability is allowed, so a shader that some device compiles is never refused.
pub(super) fn problem(assembled: &str, source: &str) -> Option<String> {
    lumen_gpu::on_shader_compile_stack(|| compile_problem(assembled, source))
        .unwrap_or_else(|error| Some(format!("could not start compiling the shader: {error}")))
}

fn compile_problem(assembled: &str, source: &str) -> Option<String> {
    let module = match Frontend::new().parse(assembled) {
        Ok(module) => module,
        Err(error) => {
            let spans = error.labels().map(|(span, _)| span);
            return Some(located(assembled, source, spans, error.message()));
        }
    };
    match Validator::new(ValidationFlags::all(), Capabilities::all()).validate(&module) {
        Ok(info) => entry_problem(&module, assembled, source)
            .or_else(|| binding_problem(&module, &info, assembled, source)),
        Err(error) => {
            let spans = error.spans().map(|(span, _)| *span);
            Some(located(assembled, source, spans, &chain(error.as_inner())))
        }
    }
}

/// `message` with the line and column of the first of `spans` in the user's `source`, which
/// `assembled` starts with.
fn located(
    assembled: &str,
    source: &str,
    spans: impl Iterator<Item = Span>,
    message: &str,
) -> String {
    let mut spans = spans.filter(Span::is_defined).peekable();
    if spans.peek().is_none() {
        return message.to_string();
    }
    match spans.find(|span| {
        span.to_range()
            .is_some_and(|range| range.start < source.len())
    }) {
        Some(span) => {
            let at = span.location(assembled);
            format!(
                "line {}, column {}: {message}",
                at.line_number, at.line_position
            )
        }
        None => format!("{message}, in the declarations the engine adds after the shader"),
    }
}

/// `error` and each error it was caused by, joined.
fn chain(error: &dyn std::error::Error) -> String {
    let mut message = error.to_string();
    let mut cause = error.source();
    while let Some(error) = cause {
        message = format!("{message}: {error}");
        cause = error.source();
    }
    message
}

/// Why `cs_main` isn't a compute entry point, located at the function if it's one.
fn entry_problem(module: &Module, assembled: &str, source: &str) -> Option<String> {
    let is_entry =
        |entry: &naga::EntryPoint| entry.name == "cs_main" && entry.stage == ShaderStage::Compute;
    if module.entry_points.iter().any(is_entry) {
        return None;
    }
    let message = "`cs_main` must be a compute entry point: \
                   `@compute @workgroup_size(8, 8, 1) fn cs_main(...)`";
    let span = module
        .functions
        .iter()
        .find(|(_, function)| function.name.as_deref() == Some("cs_main"))
        .map(|(handle, _)| module.functions.get_span(handle))
        .into_iter();
    Some(located(assembled, source, span, message))
}

/// The first binding `cs_main` uses that doesn't fit the node's layout, which binds `input0` as a
/// filterable `texture_2d<f32>`, the uniform struct as a uniform buffer and `output` as a
/// write-only `rgba16float` storage texture. Bindings it doesn't use are not checked, as wgpu
/// doesn't check them.
fn binding_problem(
    module: &Module,
    info: &ModuleInfo,
    assembled: &str,
    source: &str,
) -> Option<String> {
    let entry = module
        .entry_points
        .iter()
        .position(|entry| entry.name == "cs_main")?;
    let used = info.get_entry_point(entry);
    module.global_variables.iter().find_map(|(handle, var)| {
        let binding = var.binding.as_ref().filter(|_| !used[handle].is_empty())?;
        let ty = &module.types[var.ty].inner;
        let (fits, expected) = match binding.binding {
            0 => (
                matches!(
                    ty,
                    TypeInner::Image {
                        dim: ImageDimension::D2,
                        arrayed: false,
                        class: ImageClass::Sampled {
                            kind: ScalarKind::Float,
                            multi: false
                        },
                    }
                ),
                "`texture_2d<f32>`, the first input",
            ),
            1 => (
                var.space == AddressSpace::Uniform,
                "`var<uniform>`, the uniform struct",
            ),
            2 => (
                matches!(
                    ty,
                    TypeInner::Image {
                        dim: ImageDimension::D2,
                        arrayed: false,
                        class: ImageClass::Storage {
                            format: StorageFormat::Rgba16Float,
                            access,
                        },
                    } if *access == StorageAccess::STORE
                ),
                "`texture_storage_2d<rgba16float, write>`, the output",
            ),
            _ => return None,
        };
        if fits {
            return None;
        }
        let name = var.name.as_deref().unwrap_or("the variable");
        let message = format!(
            "`{name}` at `@binding({})` must be declared {expected}",
            binding.binding
        );
        let span = module.global_variables.get_span(handle);
        Some(located(assembled, source, std::iter::once(span), &message))
    })
}
