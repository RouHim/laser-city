//! Coordination of map requests: debounce timing and latest-request wins.

use std::cell::Cell;
use wasm_bindgen::JsValue;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_futures::JsFuture;

pub const MAP_DEBOUNCE_MS: i32 = 500;

/// Generates request identities so stale responses can never win a race.
#[derive(Default)]
pub struct RequestGate {
    latest: Cell<u64>,
}

impl RequestGate {
    pub fn next(&self) -> u64 {
        let next = self.latest.get().wrapping_add(1);
        self.latest.set(next);
        next
    }

    pub fn is_current(&self, request_id: u64) -> bool {
        self.latest.get() == request_id
    }
}

#[cfg(target_arch = "wasm32")]
pub async fn sleep(milliseconds: i32) -> Result<(), JsValue> {
    let window = web_sys::window()
        .ok_or_else(|| JsValue::from_str("Window is not available for map debounce"))?;
    let promise = js_sys::Promise::new(&mut move |resolve, reject| {
        if let Err(error) =
            window.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, milliseconds)
        {
            let _ = reject.call1(&JsValue::NULL, &error);
        }
    });
    JsFuture::from(promise).await.map(|_| ())
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn sleep(_milliseconds: i32) -> Result<(), JsValue> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn given_rapid_selection_changes_when_checking_requests_then_only_latest_is_current() {
        let gate = RequestGate::default();

        let first = gate.next();
        let second = gate.next();
        let latest = gate.next();

        assert!(!gate.is_current(first));
        assert!(!gate.is_current(second));
        assert!(gate.is_current(latest));
    }
}
