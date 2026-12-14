mod demux;
mod log;
mod media;
mod preview;
mod renderer;
mod utils;

use std::sync::Once;
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
use wasm_bindgen::JsValue;

pub use demux::{MediaIndex, MediaIndexer};
pub use preview::LumenPreviewController;

/// What is wrong with a composition, without loading or rendering it: an array of diagnostics,
/// errors and warnings both. The page can load only the fonts the composition declares, so a text
/// family that names no declared `font` asset and isn't the bundled one is a `font.fallback`
/// warning. Sources and the values of `media_*` calls aren't checked, since the page passes its
/// media only when it loads the composition.
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn check(composition_json: &str) -> wasm_bindgen::JsValue {
    utils::diagnostics_value(&lumen_engine::json::check_with_declared_fonts(
        composition_json,
    ))
}

/// What a composition needs before it renders: `{ media, fonts }`, as
/// `Composition::media_dependencies` lists them, with the assets its `media_*` calls read the
/// metadata of in `timing`, and its declared kinds in `assets`. Throws as `loadComposition` would
/// on a composition the engine rejects, with its `diagnostics`.
#[wasm_bindgen::prelude::wasm_bindgen(js_name = "mediaDependencies")]
pub fn media_dependencies(
    composition_json: &str,
) -> Result<wasm_bindgen::JsValue, wasm_bindgen::JsValue> {
    let dependencies = lumen_engine::json::read_document(composition_json)
        .and_then(|root| lumen_engine::json::dependencies(&root))
        .map_err(|error| utils::js_parse_error(&error))?;
    Inventory::from(dependencies).to_js()
}

/// What `mediaDependencies` returns for a composition's `Dependencies`.
#[derive(serde::Serialize)]
struct Inventory {
    #[serde(flatten)]
    inventory: lumen_engine::media::MediaInventory,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    timing: std::collections::BTreeMap<String, Vec<lumen_engine::media::AssetKind>>,
    /// The kind each name is declared as, which is how the page loads what it binds to it.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    assets: std::collections::BTreeMap<String, lumen_engine::media::AssetKind>,
}

impl From<lumen_engine::json::Dependencies> for Inventory {
    fn from(dependencies: lumen_engine::json::Dependencies) -> Self {
        Self {
            inventory: dependencies.inventory,
            timing: (dependencies.metadata.into_iter())
                .map(|(name, kind)| (name, vec![kind]))
                .collect(),
            assets: dependencies.assets,
        }
    }
}

impl Inventory {
    fn to_js(&self) -> Result<wasm_bindgen::JsValue, wasm_bindgen::JsValue> {
        serde_json::to_string(self)
            .ok()
            .and_then(|json| js_sys::JSON::parse(&json).ok())
            .ok_or_else(|| {
                js_sys::Error::new("the composition's media could not be returned").into()
            })
    }
}

/// One param of a root node, evaluated as a render would at a frame, without rendering. The
/// composition is JSON text or an object, and `request` is `{ node, param, frame, instance? }`, as
/// text or an object. The result is the value in the JSON that sets the param. Throws, with
/// `diagnostics`, on a composition the engine rejects, on a node or param it doesn't have, and on an
/// expression that fails, which includes one that needs media. Text measures in the bundled font.
#[wasm_bindgen::prelude::wasm_bindgen(js_name = "evaluate")]
pub fn evaluate(
    composition: wasm_bindgen::JsValue,
    request: wasm_bindgen::JsValue,
) -> Result<wasm_bindgen::JsValue, wasm_bindgen::JsValue> {
    let composition = utils::json_text(&composition)
        .ok_or_else(|| js_sys::Error::new("the composition must be JSON text or an object"))?;
    let request = utils::json_text(&request)
        .ok_or_else(|| js_sys::Error::new("the evaluate request must be an object"))?;
    let request: lumen_engine::json::EvaluateRequest =
        serde_json::from_str(&request).map_err(|error| {
            js_sys::Error::new(&format!("the evaluate request is invalid: {error}"))
        })?;
    let value = lumen_engine::json::evaluate_param(&composition, &request)
        .map_err(|diagnostics| utils::js_diagnostics_error(&diagnostics))?;
    serde_json::to_string(&value)
        .ok()
        .and_then(|json| js_sys::JSON::parse(&json).ok())
        .ok_or_else(|| js_sys::Error::new("the param's value could not be returned").into())
}

/// The animation clips and materials of a binary glTF (`.glb`), which a `model_3d` selects with
/// `animation` and `texture_material`: `{ animations: [{ index, name?, duration }], materials:
/// [{ index, name?, hasBaseColorTexture }] }`, with `duration` in seconds. Throws as a render
/// would on a file that isn't a model it can read.
#[cfg(feature = "3d")]
#[wasm_bindgen::prelude::wasm_bindgen(js_name = "modelInfo")]
pub fn model_info(bytes: &[u8]) -> Result<wasm_bindgen::JsValue, wasm_bindgen::JsValue> {
    let info = lumen_3d::model::ModelInfo::from_glb(bytes)
        .map_err(|error| js_sys::Error::new(&format!("the model could not be read: {error}")))?;
    serde_json::to_string(&info)
        .ok()
        .and_then(|json| js_sys::JSON::parse(&json).ok())
        .ok_or_else(|| js_sys::Error::new("the model's info could not be returned").into())
}

/// Throws: this build has no 3D support.
#[cfg(not(feature = "3d"))]
#[wasm_bindgen::prelude::wasm_bindgen(js_name = "modelInfo")]
pub fn model_info(_bytes: &[u8]) -> Result<wasm_bindgen::JsValue, wasm_bindgen::JsValue> {
    Err(js_sys::Error::new("this build of Lumen has no 3D support").into())
}

static INSTALL_RUNTIME_HOOKS: Once = Once::new();

pub(crate) use log::set_log_level;

pub(crate) fn debug_error(message: &str) {
    #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
    web_sys::console::error_1(&JsValue::from_str(message));
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    let _ = message;
}

pub(crate) fn install_panic_hook() {
    INSTALL_RUNTIME_HOOKS.call_once(|| {
        #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
        log::install();

        std::panic::set_hook(Box::new(|panic_info| {
            let location = panic_info
                .location()
                .map(|location| {
                    format!(
                        "{}:{}:{}",
                        location.file(),
                        location.line(),
                        location.column()
                    )
                })
                .unwrap_or_else(|| "unknown location".to_string());
            debug_error(&format!("[lumen-wasm panic] {panic_info} @ {location}"));
        }));
    });
}
