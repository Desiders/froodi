//! Pipe this example into `froodi graph` to draw the application's registrations.

use froodi::{
    Construct,
    DefaultScope::{App, Request},
    Inject, InstantiateErrorKind, declare, registry,
};
use std::sync::Arc;

#[derive(Construct)]
struct Settings;

#[derive(Construct)]
struct Client {
    _settings: Arc<Settings>,
}

struct Database;

async fn connect(_: Inject<Settings>) -> Result<Database, InstantiateErrorKind> {
    Ok(Database)
}

struct RequestId;

#[derive(Construct)]
#[di(async)]
struct Service {
    _database: Arc<Database>,
    _client: Arc<Client>,
    _request_id: Arc<RequestId>,
}

fn main() {
    let registry = registry! {
        scope(App) [
            provide::<Settings>(),
            provide::<Client>(),
            provide(connect),
        ],
        scope(Request) [
            provide(declare::<RequestId>()),
            provide::<Service>(),
        ],
    };

    // Export metadata without connecting to a database or entering a request.
    let graph = registry.into_registry().graph();
    println!("{}", graph.to_json().unwrap());
}
