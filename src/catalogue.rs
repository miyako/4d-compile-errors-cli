//! Compiler diagnostic catalogue, built from the 4D compiler XLIFF
//! localizations and embedded into the binary.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

const MESSAGES_JSON: &str = include_str!("../data/messages.json");

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Family {
    pub label: String,
    #[serde(default)]
    pub symptoms: Vec<String>,
    #[serde(default)]
    pub steps: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guard: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub example_bad: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub example_good: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub example_alt: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Message {
    pub id: String,
    pub group: String,
    #[serde(rename = "en")]
    pub en: String,
    #[serde(default)]
    pub localizations: HashMap<String, String>,
    pub family: String,
    pub family_label: String,
    pub group_label: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Catalogue {
    #[serde(default)]
    pub source: serde_json::Value,
    pub family_definitions: HashMap<String, Family>,
    pub messages: Vec<Message>,
}

pub fn load() -> Catalogue {
    serde_json::from_str(MESSAGES_JSON).expect("embedded compiler catalogue is valid JSON")
}
