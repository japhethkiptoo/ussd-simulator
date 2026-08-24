use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

// ── Adapter kind ──────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AdapterKind {
    AfricasTalking,
    CustomPost,
    CustomGet,
    Mock,
}

impl std::fmt::Display for AdapterKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AdapterKind::AfricasTalking => write!(f, "AfricasTalking POST"),
            AdapterKind::CustomPost => write!(f, "Custom POST JSON"),
            AdapterKind::CustomGet => write!(f, "Custom GET"),
            AdapterKind::Mock => write!(f, "Mock (offline)"),
        }
    }
}

// ── Field-name mapping (how request/response fields are named) ────────────────

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct FieldMap {
    #[serde(default = "field_session_id")]
    pub session_id: String,
    #[serde(default = "field_msisdn")]
    pub msisdn: String,
    #[serde(default = "field_input")]
    pub input: String,
    #[serde(default = "field_service_code")]
    pub service_code: String,
    #[serde(default = "field_response")]
    pub response: String,
}

fn field_session_id() -> String {
    "sessionId".into()
}
fn field_msisdn() -> String {
    "phoneNumber".into()
}
fn field_input() -> String {
    "text".into()
}
fn field_service_code() -> String {
    "serviceCode".into()
}
fn field_response() -> String {
    "response".into()
}

impl Default for FieldMap {
    fn default() -> Self {
        Self {
            session_id: field_session_id(),
            msisdn: field_msisdn(),
            input: field_input(),
            service_code: field_service_code(),
            response: field_response(),
        }
    }
}

// ── Text mode — how the input field is built each turn ───────────────────────

/// Controls how the `text` / `input` field is constructed on each turn.
///
/// Different USSD gateways have different conventions:
///
/// - `Latest`  — send only the current input e.g. "1", then "7654321"
///               Use for: custom services that track state server-side
///
/// - `Chained` — concatenate all inputs with '*' e.g. "", then "1", then "1*7654321"
///               Use for: Africa's Talking and most standard USSD gateways
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TextMode {
    Latest,
    Chained,
}

impl Default for TextMode {
    fn default() -> Self {
        TextMode::Chained
    }
}

impl std::fmt::Display for TextMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TextMode::Latest => write!(f, "latest"),
            TextMode::Chained => write!(f, "chained"),
        }
    }
}

fn default_text_mode() -> TextMode {
    TextMode::Chained
}

// ── Transport config ──────────────────────────────────────────────────────────

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct TransportConfig {
    pub adapter: AdapterKind,
    pub url: Option<String>,
    #[serde(default = "default_timeout")]
    pub timeout_secs: u64,
    /// Controls how the text/input field is built: "chained" or "latest"
    #[serde(default = "default_text_mode")]
    pub text_mode: TextMode,
    /// Extra HTTP headers (e.g. Authorization, API keys)
    #[serde(default)]
    pub headers: HashMap<String, String>,
    #[serde(default)]
    pub fields: FieldMap,
}

fn default_timeout() -> u64 {
    30
}

impl Default for TransportConfig {
    fn default() -> Self {
        Self {
            adapter: AdapterKind::Mock,
            url: None,
            timeout_secs: default_timeout(),
            text_mode: TextMode::Chained,
            headers: HashMap::new(),
            fields: FieldMap::default(),
        }
    }
}

// ── Mock flow (inline offline flow for the Mock adapter) ─────────────────────

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct MockNode {
    /// Full response text including CON/END prefix e.g. "CON Choose:\n1. Foo"
    pub text: String,
    #[serde(default)]
    pub options: HashMap<String, String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct MockFlow {
    pub entry: String,
    pub nodes: HashMap<String, MockNode>,
}

// ── Top-level simulator config ────────────────────────────────────────────────

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct SimConfig {
    pub name: String,
    pub msisdn: String,
    pub service_code: String,
    pub transport: TransportConfig,
    /// Where session logs are written; defaults to "./logs"
    pub log_dir: Option<String>,
    /// Required when adapter == Mock
    pub mock_flow: Option<MockFlow>,
}

impl SimConfig {
    /// Parse a config from YAML text. The browser build uses this directly,
    /// since it has no filesystem to read from.
    pub fn from_yaml_str(text: &str) -> Result<Self> {
        let cfg: SimConfig = serde_yaml::from_str(text)?;
        Ok(cfg)
    }

    /// Serialise back to YAML — lets the browser export a config that drops
    /// straight into `config/` for the terminal build to use.
    pub fn to_yaml(&self) -> Result<String> {
        Ok(serde_yaml::to_string(self)?)
    }

    #[cfg(feature = "native")]
    pub fn from_file(path: &str) -> Result<Self> {
        let text = std::fs::read_to_string(path)?;
        Self::from_yaml_str(&text)
    }

    pub fn log_dir(&self) -> String {
        self.log_dir.clone().unwrap_or_else(|| "logs".into())
    }
}

// ── Built-in demo config ──────────────────────────────────────────────────────

impl Default for SimConfig {
    fn default() -> Self {
        let mut nodes: HashMap<String, MockNode> = HashMap::new();

        nodes.insert(
            "main".into(),
            MockNode {
                text: "CON Welcome to SimBank\n1. Account\n2. Transfer\n3. Airtime\n0. Exit".into(),
                options: [
                    ("1", "account"),
                    ("2", "transfer"),
                    ("3", "airtime"),
                    ("0", "bye"),
                ]
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            },
        );
        nodes.insert(
            "account".into(),
            MockNode {
                text: "CON Account Services\n1. Balance\n2. Mini Statement\n9. Back".into(),
                options: [("1", "balance"), ("2", "statement"), ("9", "main")]
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
            },
        );
        nodes.insert(
            "balance".into(),
            MockNode {
                text: "CON Balance: KES 12,450.00\n\n0. Main Menu".into(),
                options: [("0", "main")]
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
            },
        );
        nodes.insert(
            "statement".into(),
            MockNode {
                text: "CON Last 3 Txns:\n+2000 Salary\n-500 Transfer\n-150 Airtime\n\n0. Back"
                    .into(),
                options: [("0", "account")]
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
            },
        );
        nodes.insert(
            "transfer".into(),
            MockNode {
                text: "CON Transfer Money\n1. To Mobile\n2. To Bank\n9. Back".into(),
                options: [
                    ("1", "transfer_confirm"),
                    ("2", "transfer_bank"),
                    ("9", "main"),
                ]
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            },
        );
        nodes.insert(
            "transfer_confirm".into(),
            MockNode {
                text: "CON Send KES 100 to 0712345678?\n1. Confirm\n2. Cancel".into(),
                options: [("1", "transfer_ok"), ("2", "transfer")]
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
            },
        );
        nodes.insert(
            "transfer_bank".into(),
            MockNode {
                text: "END Bank transfer coming soon.".into(),
                options: HashMap::new(),
            },
        );
        nodes.insert(
            "transfer_ok".into(),
            MockNode {
                text: "END Transfer OK!\nKES 100 sent to 0712345678\nRef: TXN20240418001".into(),
                options: HashMap::new(),
            },
        );
        nodes.insert(
            "airtime".into(),
            MockNode {
                text: "CON Buy Airtime\n1. KES 10\n2. KES 50\n3. KES 100\n9. Back".into(),
                options: [
                    ("1", "airtime_ok"),
                    ("2", "airtime_ok"),
                    ("3", "airtime_ok"),
                    ("9", "main"),
                ]
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            },
        );
        nodes.insert(
            "airtime_ok".into(),
            MockNode {
                text: "END Airtime purchased!\nNew balance: KES 12,350.00".into(),
                options: HashMap::new(),
            },
        );
        nodes.insert(
            "bye".into(),
            MockNode {
                text: "END Thank you for using SimBank. Goodbye!".into(),
                options: HashMap::new(),
            },
        );

        SimConfig {
            name: "SimBank Demo".into(),
            msisdn: "254712000000".into(),
            service_code: "*123#".into(),
            transport: TransportConfig::default(),
            log_dir: None,
            mock_flow: Some(MockFlow {
                entry: "main".into(),
                nodes,
            }),
        }
    }
}
