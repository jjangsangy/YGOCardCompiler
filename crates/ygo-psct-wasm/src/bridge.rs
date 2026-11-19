#[cfg(target_arch = "wasm32")]
use js_sys::{Float64Array, Uint32Array};
use js_sys::{Function, Reflect, Uint8Array};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = ["window", "__YGO_STORAGE__"], js_name = loadIndexBinWithCache, catch)]
    fn load_index_bin_js(force_refresh: bool) -> Result<js_sys::Promise, JsValue>;

    #[wasm_bindgen(js_namespace = ["window", "__YGO_STORAGE__"], js_name = loadLocalPopularityWithCache, catch)]
    fn load_local_popularity_data_js() -> Result<js_sys::Promise, JsValue>;

    #[wasm_bindgen(js_namespace = ["window", "__YGO_STORAGE__"], js_name = loadPopularityDataWithCache, catch)]
    fn load_popularity_data_js() -> Result<js_sys::Promise, JsValue>;

    #[wasm_bindgen(js_namespace = ["window", "__YGO_STORAGE__"], js_name = sleepMs, catch)]
    fn sleep_ms_js(ms: u32) -> Result<js_sys::Promise, JsValue>;

    #[wasm_bindgen(js_namespace = ["window", "__YGO_STORAGE__"], js_name = getCachedArtworkUrl, catch)]
    fn get_cached_artwork_url_js(url: &str) -> Result<JsValue, JsValue>;

    #[wasm_bindgen(js_namespace = ["window", "__YGO_STORAGE__"], js_name = computeHoverPlacement, catch)]
    fn compute_hover_placement_js(
        card_id: u32,
        client_x: f64,
        client_y: f64,
        is_dense: bool,
    ) -> Result<JsValue, JsValue>;

    #[wasm_bindgen(js_namespace = ["window", "__YGO_STORAGE__"], js_name = registerHoverCallbacks, catch)]
    fn register_hover_callbacks_js(
        on_show: &Function,
        on_dismiss: &Function,
    ) -> Result<(), JsValue>;

    #[wasm_bindgen(js_namespace = ["window", "__YGO_STORAGE__"], js_name = clearHoverTargetTracking, catch)]
    fn clear_hover_target_tracking_js() -> Result<(), JsValue>;

    #[wasm_bindgen(js_namespace = ["window", "__YGO_STORAGE__"], js_name = measureGridLayoutMetrics, catch)]
    fn measure_grid_layout_metrics_js() -> Result<JsValue, JsValue>;

    #[wasm_bindgen(js_namespace = ["window", "__YGO_STORAGE__"], js_name = registerGridResizeCallback, catch)]
    fn register_grid_resize_callback_js(on_resize: &Function) -> Result<(), JsValue>;

    #[wasm_bindgen(js_namespace = ["window", "__YGO_STORAGE__"], js_name = isCoarseTouchEnvironment, catch)]
    fn is_coarse_touch_environment_js() -> Result<bool, JsValue>;

    #[wasm_bindgen(js_namespace = ["window", "__YGO_STORAGE__"], js_name = saveBrowseSessionState, catch)]
    fn save_browse_session_state_js(
        q: &str,
        page: u32,
        per_page: u32,
        anchor_idx: u32,
    ) -> Result<(), JsValue>;

    #[wasm_bindgen(js_namespace = ["window", "__YGO_STORAGE__"], js_name = loadBrowseSessionState, catch)]
    fn load_browse_session_state_js(expected_q: &str) -> Result<JsValue, JsValue>;

    #[wasm_bindgen(js_namespace = ["window", "__YGO_STORAGE__"], js_name = focusExplorerSearchInput, catch)]
    fn focus_explorer_search_input_js() -> Result<(), JsValue>;

    #[wasm_bindgen(js_namespace = ["window", "__YGO_STORAGE__"], js_name = blurExplorerSearchInput, catch)]
    fn blur_explorer_search_input_js() -> Result<(), JsValue>;
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GridLayoutMetrics {
    pub explorer_grid_width: f64,
    pub explorer_avail_height: f64,
    pub drawer_grid_width: f64,
}

impl Default for GridLayoutMetrics {
    fn default() -> Self {
        Self {
            explorer_grid_width: ygo_psct_core::rate_limiter::DEFAULT_EXPLORER_GRID_WIDTH_PX,
            explorer_avail_height: ygo_psct_core::rate_limiter::DEFAULT_VIEWPORT_HEIGHT_PX,
            drawer_grid_width: ygo_psct_core::rate_limiter::DEFAULT_DRAWER_GRID_WIDTH_PX,
        }
    }
}

#[cfg(target_arch = "wasm32")]
pub fn measure_grid_layout_from_dom() -> GridLayoutMetrics {
    let Ok(val) = measure_grid_layout_metrics_js() else {
        return GridLayoutMetrics::default();
    };
    if val.is_null() || val.is_undefined() {
        return GridLayoutMetrics::default();
    }
    let Ok(arr) = val.dyn_into::<Float64Array>() else {
        return GridLayoutMetrics::default();
    };
    if arr.length() < 3 {
        return GridLayoutMetrics::default();
    }
    let mut buf = [0.0f64; 3];
    arr.copy_to(&mut buf);
    GridLayoutMetrics {
        explorer_grid_width: buf[0],
        explorer_avail_height: buf[1],
        drawer_grid_width: buf[2],
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn measure_grid_layout_from_dom() -> GridLayoutMetrics {
    GridLayoutMetrics::default()
}

#[cfg(target_arch = "wasm32")]
pub fn register_grid_resize_callback(on_resize: &Function) {
    let _ = register_grid_resize_callback_js(on_resize);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn register_grid_resize_callback(_on_resize: &Function) {}

#[cfg(target_arch = "wasm32")]
pub fn is_coarse_touch_environment() -> bool {
    is_coarse_touch_environment_js().unwrap_or(false)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn is_coarse_touch_environment() -> bool {
    false
}

#[cfg(target_arch = "wasm32")]
pub fn save_browse_session_state(q: &str, page: usize, per_page: usize, anchor_idx: usize) {
    let _ = save_browse_session_state_js(q, page as u32, per_page as u32, anchor_idx as u32);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn save_browse_session_state(_q: &str, _page: usize, _per_page: usize, _anchor_idx: usize) {}

#[cfg(target_arch = "wasm32")]
pub fn load_browse_session_state(expected_q: &str) -> Option<(usize, usize, usize)> {
    let val = load_browse_session_state_js(expected_q).ok()?;
    if val.is_null() || val.is_undefined() {
        return None;
    }
    let arr = val.dyn_into::<Uint32Array>().ok()?;
    if arr.length() < 3 {
        return None;
    }
    let mut buf = [0u32; 3];
    arr.copy_to(&mut buf);
    Some((buf[0] as usize, buf[1] as usize, buf[2] as usize))
}

#[cfg(not(target_arch = "wasm32"))]
pub fn load_browse_session_state(_expected_q: &str) -> Option<(usize, usize, usize)> {
    None
}

#[cfg(target_arch = "wasm32")]
pub fn focus_explorer_search_input() {
    let _ = focus_explorer_search_input_js();
}

#[cfg(not(target_arch = "wasm32"))]
pub fn focus_explorer_search_input() {}

#[cfg(target_arch = "wasm32")]
pub fn blur_explorer_search_input() {
    let _ = blur_explorer_search_input_js();
}

#[cfg(not(target_arch = "wasm32"))]
pub fn blur_explorer_search_input() {}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HoverPlacement {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
    pub viewport_height: f64,
    pub placement: &'static str,
    pub vertical_align: &'static str,
}

#[cfg(target_arch = "wasm32")]
thread_local! {
    static CACHED_ARTWORK_URLS: std::cell::RefCell<std::collections::HashMap<String, String>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

#[cfg(target_arch = "wasm32")]
pub fn resolve_cached_artwork_url(url: &str) -> Option<String> {
    if url.is_empty() {
        return None;
    }
    if let Some(hit) = CACHED_ARTWORK_URLS.with(|cache| cache.borrow().get(url).cloned()) {
        return Some(hit);
    }
    let val = get_cached_artwork_url_js(url).ok()?;
    let resolved = val.as_string()?;
    CACHED_ARTWORK_URLS.with(|cache| {
        cache.borrow_mut().insert(url.to_string(), resolved.clone());
    });
    Some(resolved)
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
    is_dense: bool,
) -> Option<HoverPlacement> {
    let val = compute_hover_placement_js(card_id, client_x, client_y, is_dense).ok()?;
    if val.is_null() || val.is_undefined() {
        return None;
    }
    let arr = val.dyn_into::<Float64Array>().ok()?;
    let len = arr.length();
    if len < 6 {
        return None;
    }
    let mut buf = [0.0f64; 7];
    for (i, slot) in buf.iter_mut().enumerate().take((len as usize).min(7)) {
        *slot = arr.get_index(i as u32);
    }
    let placement = match buf[4].round() as i32 {
        1 => "left",
        2 => "below",
        3 => "above",
        _ => "right",
    };
    let vertical_align = if buf[5] >= 1.5 {
        "bottom"
    } else if buf[5] >= 0.5 {
        "top"
    } else {
        "center"
    };
    let viewport_height = if len >= 7 && buf[6] > 0.0 {
        buf[6]
    } else {
        1080.0
    };
    Some(HoverPlacement {
        left: buf[0],
        top: buf[1],
        width: buf[2],
        height: buf[3],
        viewport_height,
        placement,
        vertical_align,
    })
}

#[cfg(not(target_arch = "wasm32"))]
pub fn compute_hover_placement_from_dom(
    _card_id: u32,
    _client_x: f64,
    _client_y: f64,
    _is_dense: bool,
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
    fetch_index_with_refresh_mode(false).await
}

pub async fn fetch_index_from_network_bypass_cache() -> Option<IndexCachePayload> {
    fetch_index_with_refresh_mode(true).await
}

async fn fetch_index_with_refresh_mode(force_refresh: bool) -> Option<IndexCachePayload> {
    let promise = load_index_bin_js(force_refresh).ok()?;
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

#[derive(Debug, Clone, Default)]
pub struct PopularityCachePayload {
    pub sidecar_bytes: Option<Vec<u8>>,
    pub sidecar_source: String,
}

pub fn start_local_popularity_fetch() -> Option<js_sys::Promise> {
    load_local_popularity_data_js()
        .or_else(|_| load_popularity_data_js())
        .ok()
}

pub fn start_popularity_fetch() -> Option<js_sys::Promise> {
    load_popularity_data_js().ok()
}

pub async fn await_popularity_fetch(
    promise_opt: Option<js_sys::Promise>,
) -> Option<PopularityCachePayload> {
    let promise = promise_opt?;
    let val = JsFuture::from(promise).await.ok()?;
    if val.is_null() || val.is_undefined() {
        return None;
    }

    let sidecar_source = Reflect::get(&val, &JsValue::from_str("sidecarSource"))
        .ok()
        .and_then(|v| v.as_string())
        .unwrap_or_else(|| "unavailable".to_string());

    let sidecar_bytes = Reflect::get(&val, &JsValue::from_str("sidecarBytes"))
        .ok()
        .and_then(|v| {
            if v.is_null() || v.is_undefined() {
                None
            } else {
                v.dyn_into::<Uint8Array>().ok().map(|arr| arr.to_vec())
            }
        });

    Some(PopularityCachePayload {
        sidecar_bytes,
        sidecar_source,
    })
}

pub async fn fetch_popularity_from_browser_cache() -> Option<PopularityCachePayload> {
    await_popularity_fetch(start_popularity_fetch()).await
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
