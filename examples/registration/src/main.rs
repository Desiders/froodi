#![allow(unused)]

use froodi::{
    Construct, Container,
    DefaultScope::{App, Request},
    registry,
};
use std::sync::Arc;

#[derive(Construct)]
struct APIClient;

#[derive(Construct)]
struct Conn;

trait UserDao: Send + Sync {}

#[derive(Construct)]
struct MemoryUserDao {
    conn: Arc<Conn>,
}

impl UserDao for MemoryUserDao {}

#[derive(Construct)]
struct Service {
    #[di(inject)]
    client: Arc<APIClient>,
    #[di(inject_transient)]
    dao: Box<dyn UserDao>,
}

fn main() {
    let registry = registry! {
        provide::<APIClient>(App),
        scope(Request) [
            provide::<Conn>(),
            provide::<MemoryUserDao>(boxed = dyn UserDao),
            provide::<Service>(),
        ]
    };
    let container = Container::new_with_start_scope(registry, Request);

    let _service = container.get_transient::<Service>().unwrap();

    container.close();
}
