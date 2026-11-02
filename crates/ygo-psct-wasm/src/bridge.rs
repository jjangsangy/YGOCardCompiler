#[cfg(target_arch = "wasm32")]
use js_sys::Float64Array;
use js_sys::{Function, Reflect, Uint8Array};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = ["window", "__YGO_STORAGE__"], js_name = loadIndexBinWithCache, catch)]
    fn load_index_bin_js() -> Result<js_sys::Promise, JsValue>;

    #[wasm_bindgen(js_namespace = ["window", "__YGO_STORAGE__"], js_name = sleepMs, catch)]
    fn sleep_ms_js(ms: u32) -> Result<js_sys::Promise, JsValue>;

    #[wasm_bindgen(js_namespace = ["window", "__YGO_STORAGE__"], js_name = getCachedArtworkUrl, catch)]
    fn get_cached_artwork_url_js(url: &str) -> Result<JsValue, JsValue>;

    #[wasm_bindgen(js_namespace = ["window", "__YGO_STORAGE__"], js_name = computeHoverPlacement, catch)]
    fn compute_hover_placement_js(
        card_id: u32,
        client_x: f64,
        client_y: f64,
    ) -> Result<JsValue, JsValue>;

    #[wasm_bindgen(js_namespace = ["window", "__YGO_STORAGE__"], js_name = registerHoverCallbacks, catch)]
    fn register_hover_callbacks_js(
        on_show: &Function,
        on_dismiss: &Function,
    ) -> Result<(), JsValue>;

    #[wasm_bindgen(js_namespace = ["window", "__YGO_STORAGE__"], js_name = clearHoverTargetTracking, catch)]
    fn clear_hover_target_tracking_js() -> Result<(), JsValue>;
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HoverPlacement {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
    pub placement: &'static str,
    pub vertical_align: &'static str,
}

#[cfg(target_arch = "wasm32")]
pub fn resolve_cached_artwork_url(url: &str) -> Option<String> {
    if url.is_empty() {
        return None;
    }
    let val = get_cached_artwork_url_js(url).ok()?;
    val.as_string()
}

#[cfg(not(target_arch = "wasm32"))]
pub fn resolve_cached_artwork_url(_url: &str) -> Option<String> {
    None
}

#[cfg(target_arch = "wasm32")]
pub fn compute_hover_placement_from_dom(
    card_id: u32,
    client_x: f64,
    client_y: f64,
) -> Option<HoverPlacement> {
    let val = compute_hover_placement_js(card_id, client_x, client_y).ok()?;
    if val.is_null() || val.is_undefined() {
        return None;
    }
    let arr = val.dyn_into::<Float64Array>().ok()?;
    if arr.length() < 6 {
        return None;
    }
    let mut buf = [0.0f64; 6];
    arr.copy_to(&mut buf);
    let placement = if buf[4] >= 0.5 { "left" } else { "right" };
    let vertical_align = if buf[5] >= 1.5 {
        "bottom"
    } else if buf[5] >= 0.5 {
        "top"
    } else {
        "center"
    };
    Some(HoverPlacement {
        left: buf[0],
        top: buf[1],
        width: buf[2],
        height: buf[3],
        placement,
        vertical_align,
    })
}

#[cfg(not(target_arch = "wasm32"))]
pub fn compute_hover_placement_from_dom(
    _card_id: u32,
    _client_x: f64,
    _client_y: f64,
) -> Option<HoverPlacement> {
    None
}

#[cfg(target_arch = "wasm32")]
pub fn register_hover_callbacks(on_show: &Function, on_dismiss: &Function) {
    let _ = register_hover_callbacks_js(on_show, on_dismiss);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn register_hover_callbacks(_on_show: &Function, _on_dismiss: &Function) {}

#[cfg(target_arch = "wasm32")]
pub fn clear_hover_target_tracking() {
    let _ = clear_hover_target_tracking_js();
}

#[cfg(not(target_arch = "wasm32"))]
pub fn clear_hover_target_tracking() {}

#[derive(Debug, Clone)]
pub struct IndexCachePayload {
    pub bytes: Option<Vec<u8>>,
    pub source: String,
    pub byte_length: usize,
}

pub async fn fetch_index_from_browser_cache() -> Option<IndexCachePayload> {
    let promise = load_index_bin_js().ok()?;
    let val = JsFuture::from(promise).await.ok()?;
    if val.is_null() || val.is_undefined() {
        return None;
    }

    let source = Reflect::get(&val, &JsValue::from_str("source"))
        .ok()
        .and_then(|v| v.as_string())
        .unwrap_or_else(|| "builtin".to_string());

    let byte_length = Reflect::get(&val, &JsValue::from_str("byteLength"))
        .ok()
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0) as usize;

    let bytes = Reflect::get(&val, &JsValue::from_str("bytes"))
        .ok()
        .and_then(|v| {
            if v.is_null() || v.is_undefined() {
                None
            } else {
                v.dyn_into::<Uint8Array>().ok().map(|arr| arr.to_vec())
            }
        });

    Some(IndexCachePayload {
        bytes,
        source,
        byte_length,
    })
}

pub async fn sleep_ms(ms: u32) {
    let slept = match sleep_ms_js(ms) {
        Ok(p) => JsFuture::from(p).await.is_ok(),
        Err(_) => false,
    };
    if !slept {
        let promise = js_sys::Promise::new(&mut |resolve, _| {
            if let Some(win) = web_sys::window() {
                let _ =
                    win.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms as i32);
            }
        });
        let _ = JsFuture::from(promise).await;
    }
}
