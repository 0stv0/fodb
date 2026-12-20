use std::sync::Arc;
use crate::access::storage::{DataSpace, CACHE_LIMIT};
use crate::internal::server::Server;
use crate::internal::settings::Settings;

pub mod internal;
pub mod packets;
pub mod access;

#[tokio::main]
async fn main() {
    let settings: Settings = Settings::load().await
        .unwrap_or_else(|_| {
            panic!("Failed to load settings.json")
        });

    CACHE_LIMIT.set(settings.cache_limit).unwrap_or_else(|_| {
        panic!("Failed to set settings cache_limit");
    });

    DataSpace::ensure("kv0").expect("Failed to create default dataspace kv0");

    let server: Arc<Server> = Arc::new(Server::new(settings).await
        .unwrap_or_else(|_| panic!("Failed to create TCP Listener.")));
    server.start().await
        .unwrap_or_else(|_| panic!("Failed to start TCP Listener."));
}
