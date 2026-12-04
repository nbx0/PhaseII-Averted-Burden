//! Estimating the direct impact of influenza vaccination and vaccine-averted
//! illnesses (Phase II static compartmental model).
//!
//! Re-implementation of the Excel workbook and R scripts in this repository.

pub mod api;
pub mod engine;
pub mod inputs;
pub mod model;
pub mod results;
pub mod rng;
pub mod scenarios;
pub mod waning;

#[cfg(target_arch = "wasm32")]
mod wasm {
    use std::cell::RefCell;

    #[link(wasm_import_module = "env")]
    extern "C" {
        /// Provided by the JavaScript host; reports Monte Carlo progress.
        fn avb_progress(done: u32, total: u32);
    }

    thread_local! {
        static RESULT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    }

    #[no_mangle]
    pub extern "C" fn avb_alloc(len: usize) -> *mut u8 {
        let mut v = Vec::<u8>::with_capacity(len);
        let p = v.as_mut_ptr();
        std::mem::forget(v);
        p
    }

    /// # Safety
    /// `ptr`/`cap` must come from a previous `avb_alloc(cap)` call.
    #[no_mangle]
    pub unsafe extern "C" fn avb_free(ptr: *mut u8, cap: usize) {
        drop(Vec::from_raw_parts(ptr, 0, cap));
    }

    /// Runs a JSON request; returns the byte length of the JSON response,
    /// readable at `avb_result_ptr()` until the next call.
    ///
    /// # Safety
    /// `ptr` must point to `len` readable bytes.
    #[no_mangle]
    pub unsafe extern "C" fn avb_call(ptr: *const u8, len: usize) -> usize {
        let bytes = std::slice::from_raw_parts(ptr, len);
        let out = match std::str::from_utf8(bytes) {
            Ok(s) => crate::api::handle(s, &mut |d, t| avb_progress(d as u32, t as u32)),
            Err(_) => r#"{"ok":false,"errors":[{"field":"","msg":"Request is not valid UTF-8."}]}"#.to_string(),
        };
        RESULT.with(|r| {
            let mut r = r.borrow_mut();
            *r = out.into_bytes();
            r.len()
        })
    }

    #[no_mangle]
    pub extern "C" fn avb_result_ptr() -> *const u8 {
        RESULT.with(|r| r.borrow().as_ptr())
    }
}
