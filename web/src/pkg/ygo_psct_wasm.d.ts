/* tslint:disable */
/* eslint-disable */

export class JSOwner {
    private constructor();
    free(): void;
    [Symbol.dispose](): void;
}

export class WasmPsctEngine {
    free(): void;
    [Symbol.dispose](): void;
    card_count(): number;
    /**
     * Compiles a card by its 8-digit Passcode and returns the full `CompiledCardBundle` JSON.
     */
    compile_card_by_id_json(card_id: number, art_url?: string | null): string;
    /**
     * Compiles arbitrary custom PSCT text live and returns a `CompiledCardBundle` JSON.
     */
    compile_custom_text_json(name: string, raw_text: string, card_type_bits: number, level: number, atk: number, def: number): string;
    /**
     * Evaluates a serialized `CardQuery` JSON against the in-memory `CardIndex`.
     */
    evaluate_query_json(query_json: string): string;
    /**
     * Returns the O(1) `ArtPointer` (`{ chunk_id, offset, length }`) for a card as JSON.
     */
    get_art_pointer_json(card_id: number): string;
    /**
     * Loads a binary `cards-index.bin` snapshot into WASM memory, replacing the built-in starter index.
     */
    load_index_bytes(bytes: Uint8Array): number;
    constructor();
    /**
     * Returns all cards in the index belonging to the given archetype.
     */
    query_archetype_json(name: string, setcode?: number | null): string;
    /**
     * Returns all cards in the index that mention `card_id` (`EntitySpan::Card`), enforcing *The Eye of Timaeus* rule.
     */
    query_mentions_card_json(card_id: number): string;
    /**
     * Searches cards by fuzzy card-name matching and returns a ranked JSON array of `CardSummary`
     * capped to `MAX_PAGE_DOWNLOAD_CARDS` (256) per page.
     */
    search_cards_json(query: string, limit: number): string;
}

/**
 * Mounts the declarative Dioxus web application onto `#app` in the browser DOM.
 */
export function mount_dioxus_app(): void;

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly __wbg_jsowner_free: (a: number, b: number) => void;
    readonly __wbg_wasmpsctengine_free: (a: number, b: number) => void;
    readonly mount_dioxus_app: () => void;
    readonly wasmpsctengine_card_count: (a: number) => number;
    readonly wasmpsctengine_compile_card_by_id_json: (a: number, b: number, c: number, d: number) => [number, number, number, number];
    readonly wasmpsctengine_compile_custom_text_json: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number) => [number, number];
    readonly wasmpsctengine_evaluate_query_json: (a: number, b: number, c: number) => [number, number, number, number];
    readonly wasmpsctengine_get_art_pointer_json: (a: number, b: number) => [number, number];
    readonly wasmpsctengine_load_index_bytes: (a: number, b: number, c: number) => [number, number, number];
    readonly wasmpsctengine_new: () => number;
    readonly wasmpsctengine_query_archetype_json: (a: number, b: number, c: number, d: number) => [number, number];
    readonly wasmpsctengine_query_mentions_card_json: (a: number, b: number) => [number, number];
    readonly wasmpsctengine_search_cards_json: (a: number, b: number, c: number, d: number) => [number, number];
    readonly wasm_bindgen_a0d0d1ea8a14323a___convert__closures_____invoke___js_sys_652dfd22b8b5d81d___Function_fn_wasm_bindgen_a0d0d1ea8a14323a___JsValue_____wasm_bindgen_a0d0d1ea8a14323a___sys__Undefined___js_sys_652dfd22b8b5d81d___Function_fn_wasm_bindgen_a0d0d1ea8a14323a___JsValue_____wasm_bindgen_a0d0d1ea8a14323a___sys__Undefined_______true_: (a: number, b: number, c: any, d: any) => void;
    readonly wasm_bindgen_a0d0d1ea8a14323a___convert__closures_____invoke___wasm_bindgen_a0d0d1ea8a14323a___JsValue__core_ed718c3d60ebd546___result__Result_____wasm_bindgen_a0d0d1ea8a14323a___JsError___true_: (a: number, b: number, c: any) => [number, number];
    readonly wasm_bindgen_a0d0d1ea8a14323a___convert__closures________invoke___web_sys_3b01dabf45aa732___features__gen_Event__Event______true_: (a: number, b: number, c: any) => void;
    readonly wasm_bindgen_a0d0d1ea8a14323a___convert__closures_____invoke___web_sys_3b01dabf45aa732___features__gen_Event__Event______true_: (a: number, b: number, c: any) => void;
    readonly wasm_bindgen_a0d0d1ea8a14323a___convert__closures_____invoke_______true_: (a: number, b: number) => void;
    readonly __wbindgen_malloc: (a: number, b: number) => number;
    readonly __wbindgen_realloc: (a: number, b: number, c: number, d: number) => number;
    readonly __wbindgen_exn_store: (a: number) => void;
    readonly __externref_table_alloc: () => number;
    readonly __wbindgen_externrefs: WebAssembly.Table;
    readonly __externref_drop_slice: (a: number, b: number) => void;
    readonly __wbindgen_free: (a: number, b: number, c: number) => void;
    readonly __wbindgen_destroy_closure: (a: number, b: number) => void;
    readonly __externref_table_dealloc: (a: number) => void;
    readonly __wbindgen_start: () => void;
}

export type SyncInitInput = BufferSource | WebAssembly.Module;

/**
 * Instantiates the given `module`, which can either be bytes or
 * a precompiled `WebAssembly.Module`.
 *
 * @param {{ module: SyncInitInput }} module - Passing `SyncInitInput` directly is deprecated.
 *
 * @returns {InitOutput}
 */
export function initSync(module: { module: SyncInitInput } | SyncInitInput): InitOutput;

/**
 * If `module_or_path` is {RequestInfo} or {URL}, makes a request and
 * for everything else, calls `WebAssembly.instantiate` directly.
 *
 * @param {{ module_or_path: InitInput | Promise<InitInput> }} module_or_path - Passing `InitInput` directly is deprecated.
 *
 * @returns {Promise<InitOutput>}
 */
export default function __wbg_init (module_or_path?: { module_or_path: InitInput | Promise<InitInput> } | InitInput | Promise<InitInput>): Promise<InitOutput>;
