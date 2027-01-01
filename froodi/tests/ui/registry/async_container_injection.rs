use froodi::{async_impl::Container, registry, DefaultScope::App, Inject, InjectTransient};

fn main() {
    let _ = Container::new(registry! {
        provide(App, async |_: Inject<Container>| Ok(())),
    });
    let _ = Container::new(registry! {
        provide(App, async |_: InjectTransient<Container>| Ok(())),
    });
}
