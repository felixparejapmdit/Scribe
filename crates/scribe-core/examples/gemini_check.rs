//! Administrator diagnostic: lists the Gemini models the stored key can use and pings the given
//! models with one line of plain text. Never sends letter content and never prints the key.
//!
//!   cargo run --release -p scribe-core --example gemini_check -- gemini-3.8-flash gemini-3.6-flash

use scribe_core::teacher::{self, TeacherConfig};
use std::time::Duration;

fn main() {
    let Some(key) = teacher::api_key() else {
        eprintln!("no Gemini API key in GEMINI_API_KEY or Windows Credential Manager");
        std::process::exit(1);
    };
    let base = TeacherConfig::default().base_url;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(60)))
        .http_status_as_error(false)
        .build()
        .into();
    match agent.get(&format!("{base}/v1beta/models?pageSize=200")).header("x-goog-api-key", &key).call() {
        Ok(mut r) => {
            let status = r.status().as_u16();
            let body = r.body_mut().read_to_string().unwrap_or_default();
            let v: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
            let names: Vec<String> = v["models"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|m| m["supportedGenerationMethods"].as_array().is_some_and(|a| a.iter().any(|x| x == "generateContent")))
                .filter_map(|m| m["name"].as_str().map(|n| n.trim_start_matches("models/").to_owned()))
                .filter(|n| n.starts_with("gemini"))
                .collect();
            println!("models list: HTTP {status}, {} Gemini models support generateContent:", names.len());
            println!("  {}", names.join(", "));
        }
        Err(e) => println!("models list failed: {e}"),
    }
    for model in std::env::args().skip(1) {
        let cfg = TeacherConfig { model: model.clone(), ..TeacherConfig::default() };
        match teacher::check_connection(&cfg, &key) {
            Ok(msg) => println!("OK    {msg}"),
            Err(e) => println!("FAIL  {model}: {e}"),
        }
    }
}
