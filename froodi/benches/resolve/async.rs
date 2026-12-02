#![allow(dead_code)]

use criterion::{criterion_group, criterion_main, Criterion};
use froodi::registry;
use froodi::{async_impl::Container, utils::thread_safety::RcThreadSafety, DefaultScope::*, Inject, InjectTransient};
use tokio::runtime::Builder;

fn criterion_benchmark(c: &mut Criterion) {
    c.bench_function("async_get_single", |b| {
        struct A;

        let container = Container::new(registry! {
            scope(App) [
                provide(async || Ok(A)),
            ],
        });
        b.to_async(Builder::new_current_thread().build().unwrap()).iter(|| {
            let container = container.clone();
            async move { container.get::<A>().await.unwrap() }
        });
    })
    .bench_function("async_get_many", |b| {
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
                provide(async || Ok(Caaaaa)),
            ],
            scope(App) [
                provide(async |Inject(caaaaa): Inject<Caaaaa>| Ok(Caaaa(caaaaa))),
            ],
            scope(Session) [
                provide(async |Inject(caaaa): Inject<Caaaa>| Ok(Caaa(caaaa))),
            ],
            scope(Request) [
                provide(async |Inject(caaa): Inject<Caaa>| Ok(Caa(caaa))),
                provide(async |Inject(caa): Inject<Caa>| Ok(Ca(caa))),
            ],
            scope(Action) [
                provide(async |Inject(ca): Inject<Ca>| Ok(C(ca))),
                provide(async || Ok(B(2))),
            ],
            scope(Step) [
                provide(async |Inject(b): Inject<B>, Inject(c): Inject<C>| Ok(A(b, c))),
            ],
        });
        let scope_container = container.enter().with_scope(Step).build().unwrap();
        b.to_async(Builder::new_current_thread().build().unwrap()).iter(|| {
            let scope_container = scope_container.clone();
            async move { scope_container.get::<A>().await.unwrap() }
        });
    })
    .bench_function("async_get_transient_single", |b| {
        struct A;

        let container = Container::new(registry! {
            scope(App) [
                provide(async || Ok(A)),
            ],
        });
        b.to_async(Builder::new_current_thread().build().unwrap()).iter(|| {
            let container = container.clone();
            async move { container.get_transient::<A>().await.unwrap() }
        });
    })
    .bench_function("async_get_transient_many", |b| {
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
                provide(async || Ok(Caaaaa)),
            ],
            scope(App) [
                provide(async |InjectTransient(caaaaa): InjectTransient<Caaaaa>| Ok(Caaaa(caaaaa))),
            ],
            scope(Session) [
                provide(async |InjectTransient(caaaa): InjectTransient<Caaaa>| Ok(Caaa(caaaa))),
            ],
            scope(Request) [
                provide(async |InjectTransient(caaa): InjectTransient<Caaa>| Ok(Caa(caaa))),
                provide(async |InjectTransient(caa): InjectTransient<Caa>| Ok(Ca(caa))),
            ],
            scope(Action) [
                provide(async |InjectTransient(ca): InjectTransient<Ca>| Ok(C(ca))),
                provide(async || Ok(B(2))),
            ],
            scope(Step) [
                provide(async |InjectTransient(b): InjectTransient<B>, InjectTransient(c): InjectTransient<C>| Ok(A(b, c))),
            ],
        });
        let scope_container = container.enter().with_scope(Step).build().unwrap();
        b.to_async(Builder::new_current_thread().build().unwrap()).iter(|| {
            let scope_container = scope_container.clone();
            async move { scope_container.get_transient::<A>().await.unwrap() }
        });
    });
}

criterion_group!(benches, criterion_benchmark);
criterion_main!(benches);
