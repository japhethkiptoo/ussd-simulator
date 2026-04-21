use std::collections::HashMap;
use std::time::Instant;

use reqwest::blocking::Client;

use super::{AdapterRequest, AdapterResponse, UssdAdapter};
use crate::config::FieldMap;

/// Africa's Talking USSD gateway adapter.
///
/// Sends a POST request with form-encoded body:
///   sessionId=xxx&phoneNumber=254712...&serviceCode=*123#&text=1
///
/// The response body is plain text: "CON ..." or "END ..."
pub struct AfricasTalkingAdapter {
    url: String,
    fields: FieldMap,
    headers: HashMap<String, String>,
    timeout: u64,
}

impl AfricasTalkingAdapter {
    pub fn new(
        url: String,
        fields: FieldMap,
        headers: HashMap<String, String>,
        timeout: u64,
    ) -> Self {
        Self {
            url,
            fields,
            headers,
            timeout,
        }
    }
}

impl UssdAdapter for AfricasTalkingAdapter {
    fn execute(&self, req: &AdapterRequest) -> Result<AdapterResponse, String> {
        let client = Client::builder()
            .timeout(std::time::Duration::from_secs(self.timeout))
            .build()
            .map_err(|e| format!("Failed to build HTTP client: {}", e))?;

        let text_val = req.text_value();

        // ── Build form body ───────────────────────────────────────────────────
        let mut form: HashMap<&str, &str> = HashMap::new();
        form.insert(&self.fields.session_id, &req.session_key);
        form.insert(&self.fields.msisdn, &req.msisdn);
        form.insert(&self.fields.service_code, &req.service_code);
        form.insert(&self.fields.input.as_str(), text_val.as_str());

        // Log the request payload
        let raw_request = serde_json::json!({
            &self.fields.session_id:   req.session_key,
            &self.fields.msisdn:       req.msisdn,
            &self.fields.service_code: req.service_code,
            &self.fields.input:        text_val,
        });

        // ── Add custom headers ────────────────────────────────────────────────
        let mut builder = client.post(&self.url).form(&form);
        for (k, v) in &self.headers {
            builder = builder.header(k.as_str(), v.as_str());
        }

        // ── Send and measure latency ──────────────────────────────────────────
        let start = Instant::now();
        let response = builder
            .send()
            .map_err(|e| format!("HTTP request failed: {}", e))?;

        let latency_ms = start.elapsed().as_millis();
        let http_status = response.status().as_u16();

        if !response.status().is_success() {
            return Err(format!("HTTP {} from service", http_status));
        }

        let raw_body = response
            .text()
            .map_err(|e| format!("Failed to read response body: {}", e))?;

        Ok(AdapterResponse {
            raw_body,
            raw_request,
            latency_ms,
            http_status,
        })
    }
}
