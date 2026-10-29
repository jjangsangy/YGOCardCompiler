use js_sys::{Reflect, Uint8Array};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = ["window", "__YGO_STORAGE__"], js_name = loadIndexBinWithCache, catch)]
    fn load_index_bin_js() -> Result<js_sys::Promise, JsValue>;

    #[wasm_bindgen(js_namespace = ["window", "__YGO_STORAGE__"], js_name = sleepMs, catch)]
    fn sleep_ms_js(ms: u32) -> Result<js_sys::Promise, JsValue>;
}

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
