#![allow(dead_code)]

use criterion::{criterion_group, criterion_main, Criterion};
use froodi::registry;
use froodi::{utils::thread_safety::RcThreadSafety, Container, DefaultScope::*, Inject, InjectTransient};

fn criterion_benchmark(c: &mut Criterion) {
    c.bench_function("sync_get_single", |b| {
        struct A;

        let container = Container::new(registry! {
            scope(App) [
                provide(|| Ok(A)),
            ],
        });
        b.iter(|| container.get::<A>().unwrap());
    })
    .bench_function("sync_get_many", |b| {
        struct A(RcThreadSafety<B>, RcThreadSafety<C>);
        struct B(i32);
        struct C(RcThreadSafety<Ca>);
        struct Ca(RcThreadSafety<Caa>);
        struct Caa(RcThreadSafety<Caaa>);
        struct Caaa(RcThreadSafety<Caaaa>);
        struct Caaaa(RcThreadSafety<Caaaaa>);
        struct Caaaaa;

        let container = Container::new(registry! {
            scope(Runtime) [
                provide(|| Ok(Caaaaa)),
            ],
            scope(App) [
                provide(|Inject(caaaaa): Inject<Caaaaa>| Ok(Caaaa(caaaaa))),
            ],
            scope(Session) [
                provide(|Inject(caaaa): Inject<Caaaa>| Ok(Caaa(caaaa))),
            ],
            scope(Request) [
                provide(|Inject(caaa): Inject<Caaa>| Ok(Caa(caaa))),
                provide(|Inject(caa): Inject<Caa>| Ok(Ca(caa))),
            ],
            scope(Action) [
                provide(|Inject(ca): Inject<Ca>| Ok(C(ca))),
                provide(|| Ok(B(2))),
            ],
            scope(Step) [
                provide(|Inject(b): Inject<B>, Inject(c): Inject<C>| Ok(A(b, c))),
            ],
        });
        let scope_container = container.enter().with_scope(Step).build().unwrap();
        b.iter(|| scope_container.get::<A>().unwrap());
    })
    .bench_function("sync_get_transient_single", |b| {
        struct A;

        let container = Container::new(registry! {
            scope(App) [
                provide(|| Ok(A)),
            ],
        });
        b.iter(|| container.get_transient::<A>().unwrap());
    })
    .bench_function("sync_get_transient_many", |b| {
        struct A(B, C);
        struct B(i32);
        struct C(Ca);
        struct Ca(Caa);
        struct Caa(Caaa);
        struct Caaa(Caaaa);
        struct Caaaa(Caaaaa);
        struct Caaaaa;

        let container = Container::new(registry! {
            scope(Runtime) [
                provide(|| Ok(Caaaaa)),
            ],
            scope(App) [
                provide(|InjectTransient(caaaaa): InjectTransient<Caaaaa>| Ok(Caaaa(caaaaa))),
            ],
            scope(Session) [
                provide(|InjectTransient(caaaa): InjectTransient<Caaaa>| Ok(Caaa(caaaa))),
            ],
            scope(Request) [
                provide(|InjectTransient(caaa): InjectTransient<Caaa>| Ok(Caa(caaa))),
                provide(|InjectTransient(caa): InjectTransient<Caa>| Ok(Ca(caa))),
            ],
            scope(Action) [
                provide(|InjectTransient(ca): InjectTransient<Ca>| Ok(C(ca))),
                provide(|| Ok(B(2))),
            ],
            scope(Step) [
                provide(
                    |InjectTransient(b): InjectTransient<B>, InjectTransient(c): InjectTransient<C>| Ok(A(b, c)),
                ),
            ],
        });
        let scope_container = container.enter().with_scope(Step).build().unwrap();
        b.iter(|| scope_container.get_transient::<A>().unwrap());
    });
}

criterion_group!(benches, criterion_benchmark);
criterion_main!(benches);
