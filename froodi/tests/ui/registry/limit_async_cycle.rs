use froodi::{async_impl::Container, registry, DefaultScope::App, Inject, InstantiateErrorKind};

include!("../../fixtures/padding.rs");

struct Cycle;

fn main() {
    // Cycle and 1,023 padding leaves reach the static validation limit.
    let _ = Container::new(registry! {
        provide(App, async |_: Inject<Cycle>| Ok::<_, InstantiateErrorKind>(Cycle)),
        extend(padding_1023!()),
    });
}
