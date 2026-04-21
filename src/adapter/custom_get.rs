use std::collections::HashMap;
use std::time::Instant;

use reqwest::blocking::Client;
use serde_json::{Value, json};

use super::{AdapterRequest, AdapterResponse, UssdAdapter};
use crate::config::FieldMap;

/// Custom GET adapter.
///
/// Sends a GET request with all fields as query parameters:
///   GET /ussd?sessionId=SIM-...&phoneNumber=254712...&serviceCode=*123%23&text=1
///
/// Reads the response text from a configurable JSON field,
/// or treats the full body as the USSD text if not JSON.
pub struct CustomGetAdapter {
    url: String,
    fields: FieldMap,
    headers: HashMap<String, String>,
    timeout: u64,
}

impl CustomGetAdapter {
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

impl UssdAdapter for CustomGetAdapter {
    fn execute(&self, req: &AdapterRequest) -> Result<AdapterResponse, String> {
        let client = Client::builder()
            .timeout(std::time::Duration::from_secs(self.timeout))
            .build()
            .map_err(|e| format!("Failed to build HTTP client: {}", e))?;

        let text_val = req.text_value();

        // ── Build query params ────────────────────────────────────────────────
        let params = [
            (self.fields.session_id.as_str(), req.session_key.as_str()),
            (self.fields.msisdn.as_str(), req.msisdn.as_str()),
            (self.fields.service_code.as_str(), req.service_code.as_str()),
            (self.fields.input.as_str(), text_val.as_str()),
        ];

        // Log what we sent
        let raw_request = json!({
            &self.fields.session_id:   req.session_key,
            &self.fields.msisdn:       req.msisdn,
            &self.fields.service_code: req.service_code,
            &self.fields.input:        text_val,
        });

        // ── Add custom headers ────────────────────────────────────────────────
        let mut builder = client.get(&self.url).query(&params);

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

        let raw_body_str = response
            .text()
            .map_err(|e| format!("Failed to read response body: {}", e))?;

        // ── Extract response field ────────────────────────────────────────────
        // Try JSON first, fall back to raw body
        let ussd_text = match serde_json::from_str::<Value>(&raw_body_str) {
            Ok(json_val) => json_val
                .get(&self.fields.response)
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .unwrap_or_else(|| raw_body_str.clone()),
            Err(_) => raw_body_str.clone(),
        };

        Ok(AdapterResponse {
            raw_body: ussd_text,
            raw_request,
            latency_ms,
            http_status,
        })
    }
}
