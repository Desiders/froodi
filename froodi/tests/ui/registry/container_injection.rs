use froodi::{Container, registry, DefaultScope::App, Inject, InjectTransient};

fn main() {
    let _ = Container::new(registry! {
        provide(App, |_: Inject<Container>| Ok(())),
    });
    let _ = Container::new(registry! {
        provide(App, |_: InjectTransient<Container>| Ok(())),
    });
}
