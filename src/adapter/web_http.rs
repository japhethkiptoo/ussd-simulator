//! HTTP adapters for the browser build, backed by `fetch`.
//!
//! The native adapters use `reqwest::blocking`, which does not exist on wasm32 —
//! and nothing blocking could work on the main thread anyway. This module is the
//! browser equivalent: one adapter covering all three HTTP kinds, driving the
//! browser's own `fetch` and returning the same [`AdapterResponse`] the native
//! adapters return, so the session engine, the event log, and both log formats
//! see no difference between the two frontends.
//!
//! Request shapes are kept deliberately identical to their native counterparts:
//!
//! - `africas_talking` — POST, form-encoded, raw text response
//! - `custom_post`     — POST, JSON body, response read from a configured field
//! - `custom_get`      — GET, query params, response read from a configured field
//!
//! What *is* different is what the browser allows. A page can only reach an
//! endpoint that opts in with CORS headers, cannot reach `http://` from an
//! `https://` page, and gets no detail when either rule is broken — the failure
//! arrives as a bare `TypeError`. [`explain_fetch_failure`] turns that into
//! something actionable rather than passing "Failed to fetch" through.

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

use serde_json::{Value, json};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    AbortController, AbortSignal, Headers, Request, RequestInit, RequestMode, Response,
    UrlSearchParams, Window,
};

use super::{AdapterRequest, AdapterResponse};
use crate::config::{AdapterKind, FieldMap, SimConfig};
use crate::platform::Instant;

const FORM_CONTENT_TYPE: &str = "application/x-www-form-urlencoded;charset=UTF-8";

/// A fetch-backed adapter.
///
/// `Clone` on purpose: the wasm frontend clones it out of the simulator before
/// awaiting, so no `RefCell` borrow is held across an `await`.
#[derive(Clone)]
pub struct HttpAdapter {
    kind: AdapterKind,
    url: String,
    fields: FieldMap,
    headers: HashMap<String, String>,
    timeout_secs: u64,
}

impl HttpAdapter {
    /// Build from a config's `transport` section.
    ///
    /// Rejects `mock` (which has its own adapter) and a missing URL, so that
    /// mistake is reported once when the session starts rather than per turn.
    pub fn from_config(config: &SimConfig) -> Result<Self, String> {
        let transport = &config.transport;

        if transport.adapter == AdapterKind::Mock {
            return Err("HttpAdapter does not serve the mock adapter.".into());
        }

        let url = transport
            .url
            .as_deref()
            .map(str::trim)
            .filter(|u| !u.is_empty())
            .ok_or_else(|| {
                format!(
                    "Adapter '{}' needs a URL — set it under 'Target gateway'.",
                    transport.adapter
                )
            })?
            .to_string();

        Ok(Self {
            kind: transport.adapter.clone(),
            url,
            fields: transport.fields.clone(),
            headers: transport.headers.clone(),
            timeout_secs: transport.timeout_secs,
        })
    }

    /// Send one turn.
    ///
    /// A non-2xx status is an error, matching the native adapters — the body of a
    /// 500 is not a USSD response.
    pub async fn execute(&self, req: &AdapterRequest) -> Result<AdapterResponse, String> {
        let text_value = req.text_value();

        // The four fields every kind sends, under whatever names the config maps
        // them to. Doubles as the logged request payload.
        let pairs = [
            (self.fields.session_id.as_str(), req.session_key.as_str()),
            (self.fields.msisdn.as_str(), req.msisdn.as_str()),
            (self.fields.service_code.as_str(), req.service_code.as_str()),
            (self.fields.input.as_str(), text_value.as_str()),
        ];

        let raw_request: Value = json!({
            &self.fields.session_id:   req.session_key,
            &self.fields.msisdn:       req.msisdn,
            &self.fields.service_code: req.service_code,
            &self.fields.input:        text_value,
        });

        let window = web_sys::window().ok_or("No window object — is this a browser?")?;

        // `fetch` has no timeout of its own, so every request carries an abort
        // signal armed by a timer. The flag is what tells a timeout apart from a
        // network failure afterwards: both reject with the same opaque error.
        let controller = AbortController::new()
            .map_err(|e| format!("Could not build an AbortController: {}", js(&e)))?;
        let timed_out = Rc::new(Cell::new(false));
        let timer = self.arm_timeout(&window, &controller, Rc::clone(&timed_out))?;

        let signal = controller.signal();
        let request = match self.kind {
            AdapterKind::AfricasTalking => {
                self.post(&self.url, &encode_pairs(&pairs), FORM_CONTENT_TYPE, &signal)?
            }
            AdapterKind::CustomPost => {
                self.post(&self.url, &raw_request.to_string(), "application/json", &signal)?
            }
            AdapterKind::CustomGet => self.get(&with_query(&self.url, &pairs), &signal)?,
            AdapterKind::Mock => return Err("HttpAdapter does not serve the mock adapter.".into()),
        };

        let started = Instant::now();
        let result = JsFuture::from(window.fetch_with_request(&request)).await;

        // Cancel the timer so a finished turn doesn't leave one live per request.
        if let Some(handle) = timer {
            window.clear_timeout_with_handle(handle);
        }

        let response: Response = result
            .map_err(|e| {
                if timed_out.get() {
                    format!(
                        "Timed out after {}s waiting for {}",
                        self.timeout_secs, self.url
                    )
                } else {
                    explain_fetch_failure(&self.url, &e)
                }
            })?
            .dyn_into()
            .map_err(|_| "fetch resolved with something that is not a Response.".to_string())?;

        let http_status = response.status();
        // Read the clock where the native adapters do: at the response head,
        // before the body is drained.
        let latency_ms = started.elapsed().as_millis();

        if !(200..300).contains(&http_status) {
            return Err(format!("HTTP {} from service", http_status));
        }

        Ok(AdapterResponse {
            raw_body: self.extract_ussd_text(read_text(&response).await?),
            raw_request,
            latency_ms,
            http_status,
        })
    }

    /// Pull the USSD text out of a response body.
    ///
    /// Africa's Talking answers in plain text. The custom adapters answer with
    /// JSON and the text lives in a configured field — but a service replying in
    /// plain text is common enough that the whole body is the fallback, which is
    /// what the native adapters do too.
    fn extract_ussd_text(&self, body: String) -> String {
        if self.kind == AdapterKind::AfricasTalking {
            return body;
        }

        match serde_json::from_str::<Value>(&body) {
            Ok(json) => json
                .get(&self.fields.response)
                .and_then(|v| v.as_str())
                .map(str::to_string)
                .unwrap_or(body),
            Err(_) => body,
        }
    }

    // ── Request construction ──────────────────────────────────────────────────

    fn get(&self, url: &str, signal: &AbortSignal) -> Result<Request, String> {
        let init = RequestInit::new();
        init.set_method("GET");
        init.set_mode(RequestMode::Cors);
        init.set_signal(Some(signal));
        init.set_headers(&self.header_list(None)?);

        Request::new_with_str_and_init(url, &init).map_err(|e| bad_request(url, &e))
    }

    fn post(
        &self,
        url: &str,
        body: &str,
        content_type: &str,
        signal: &AbortSignal,
    ) -> Result<Request, String> {
        let init = RequestInit::new();
        init.set_method("POST");
        init.set_mode(RequestMode::Cors);
        init.set_signal(Some(signal));
        init.set_headers(&self.header_list(Some(content_type))?);
        init.set_body(&JsValue::from_str(body));

        Request::new_with_str_and_init(url, &init).map_err(|e| bad_request(url, &e))
    }

    /// The configured headers, plus `Content-Type` when there is a body.
    ///
    /// Set in that order so a configured `Content-Type` wins — a service wanting
    /// a vendor JSON media type can still be reached.
    fn header_list(&self, content_type: Option<&str>) -> Result<JsValue, String> {
        let headers = Headers::new().map_err(|e| format!("Could not build headers: {}", js(&e)))?;

        if let Some(value) = content_type {
            headers
                .set("Content-Type", value)
                .map_err(|e| format!("Could not set Content-Type: {}", js(&e)))?;
        }

        for (name, value) in &self.headers {
            headers
                .set(name, value)
                .map_err(|e| format!("Header '{}' was rejected: {}", name, js(&e)))?;
        }

        Ok(headers.into())
    }

    /// Schedule the abort. Returns the timer handle so a completed request can
    /// clear it.
    fn arm_timeout(
        &self,
        window: &Window,
        controller: &AbortController,
        timed_out: Rc<Cell<bool>>,
    ) -> Result<Option<i32>, String> {
        // 0 would abort instantly; read it as "no limit" rather than "fail now".
        if self.timeout_secs == 0 {
            return Ok(None);
        }

        let ms = i32::try_from(self.timeout_secs.saturating_mul(1000)).unwrap_or(i32::MAX);
        let controller = controller.clone();

        let on_timeout = Closure::once_into_js(move || {
            timed_out.set(true);
            controller.abort();
        });

        window
            .set_timeout_with_callback_and_timeout_and_arguments_0(on_timeout.unchecked_ref(), ms)
            .map(Some)
            .map_err(|e| format!("Could not arm the request timeout: {}", js(&e)))
    }
}

// ── Encoding ──────────────────────────────────────────────────────────────────

/// Percent-encode field pairs with the browser's own URL encoder, so the wire
/// format matches what a gateway expects for both form bodies and query strings.
fn encode_pairs(pairs: &[(&str, &str)]) -> String {
    let params = UrlSearchParams::new().expect("URLSearchParams is always available");
    for (name, value) in pairs {
        params.append(name, value);
    }
    String::from(params.to_string())
}

/// Append the fields as a query string, keeping any query the URL already has.
fn with_query(url: &str, pairs: &[(&str, &str)]) -> String {
    let separator = if url.contains('?') { '&' } else { '?' };
    format!("{}{}{}", url, separator, encode_pairs(pairs))
}

// ── Errors ────────────────────────────────────────────────────────────────────

/// Best-effort message out of a `JsValue` — a string, an `Error.message`, or the
/// debug form as a last resort.
fn js(value: &JsValue) -> String {
    value
        .as_string()
        .or_else(|| {
            js_sys::Reflect::get(value, &JsValue::from_str("message"))
                .ok()
                .and_then(|m| m.as_string())
        })
        .unwrap_or_else(|| format!("{:?}", value))
}

fn bad_request(url: &str, error: &JsValue) -> String {
    format!("Could not build a request for '{}': {}", url, js(error))
}

/// Turn a rejected `fetch` into a message that names the likely cause.
///
/// The browser deliberately withholds the reason: a CORS refusal, a DNS failure,
/// a TLS error and a refused connection all arrive as `TypeError: Failed to
/// fetch`, with the detail visible only in the devtools console. Listing the
/// causes is more use than repeating the browser's non-answer.
fn explain_fetch_failure(url: &str, error: &JsValue) -> String {
    let detail = js(error);

    let mixed_content = url.starts_with("http://")
        && web_sys::window()
            .and_then(|w| w.location().protocol().ok())
            .is_some_and(|protocol| protocol == "https:");

    if mixed_content {
        return format!(
            "Blocked: this page is served over HTTPS and '{}' is plain HTTP, which the \
             browser will not allow. Serve the simulator over HTTP, or give the service \
             a TLS endpoint. ({})",
            url, detail
        );
    }

    format!(
        "Could not reach '{}'. The browser blocks cross-origin requests unless the service \
         sends CORS headers (Access-Control-Allow-Origin, plus Access-Control-Allow-Headers \
         when you set a custom header). Also check the host is up and the URL is right — the \
         browser console has the detail. ({})",
        url, detail
    )
}

// ── Body ──────────────────────────────────────────────────────────────────────

async fn read_text(response: &Response) -> Result<String, String> {
    let promise = response
        .text()
        .map_err(|e| format!("Could not read the response body: {}", js(&e)))?;

    let value = JsFuture::from(promise)
        .await
        .map_err(|e| format!("Could not read the response body: {}", js(&e)))?;

    Ok(value.as_string().unwrap_or_default())
}
