//! WebAssembly bindings for the Replicant web interface.
//!
//! Requests and results cross the boundary as JSON strings; the types are in
//! [`session`]. This crate is not published.

pub mod session;

use session::{CompareRequest, CompileRequest, Defaults, Session};
use wasm_bindgen::prelude::*;

/// Returns the library's default limits as JSON.
#[wasm_bindgen]
pub fn defaults() -> String {
    to_json(&Defaults::new())
}

/// Two compiled patterns.
#[wasm_bindgen(js_name = Session)]
pub struct WasmSession(Session);

#[wasm_bindgen(js_class = Session)]
impl WasmSession {
    /// Compiles both patterns from a JSON [`CompileRequest`]. Compilation
    /// errors are reported by [`patterns`](Self::patterns), not thrown.
    #[wasm_bindgen(constructor)]
    pub fn new(request: &str) -> Result<WasmSession, JsError> {
        let request: CompileRequest = serde_json::from_str(request)?;
        Ok(Self(Session::new(&request)))
    }

    /// Reports each pattern's compilation result and whether it matches
    /// `test`, as JSON.
    pub fn patterns(&self, test: Option<String>) -> String {
        to_json(&self.0.patterns(test.as_deref()))
    }

    /// Runs a JSON [`CompareRequest`], returning the outcome as JSON, or
    /// `null` if either pattern failed to compile.
    pub fn compare(&self, request: &str) -> Result<String, JsError> {
        let request: CompareRequest = serde_json::from_str(request)?;
        Ok(to_json(&self.0.compare(&request)))
    }
}

fn to_json(value: &impl serde::Serialize) -> String {
    serde_json::to_string(value).expect("results serialize to JSON")
}
