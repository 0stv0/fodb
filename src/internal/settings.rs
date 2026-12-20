use serde::{Deserialize, Serialize};
use std::fs;
use std::fs::File;
use std::io::{Error};
use std::string::ToString;

#[derive(Serialize, Deserialize, Debug)]
pub struct Settings {
    pub port: i16,
    pub access: Vec<String>,
    pub cache_limit: usize
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            port: 7748,
            access: vec!["admin:password".to_string()],
            cache_limit: 64 * 1024 * 1024
        }
    }
}

impl Settings {
    pub async fn load() -> Result<Self, Error> {
        let mut valid: bool = true;
        let raw = fs::read_to_string("settings.json")
            .unwrap_or_else(|_| {
                valid = false;
                String::new()
            });
        let settings = serde_json::from_str(&raw)
            .unwrap_or_else(|_| {
                valid = false;
                Settings::default()
            });

        if !valid {
            let file = File::create("settings.json")?;
            serde_json::to_writer_pretty(file, &settings)?;
        }

        Ok(settings)
    }
}