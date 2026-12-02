#![allow(dead_code)]

use criterion::{criterion_group, criterion_main, BenchmarkId, Criterion};
use froodi::registry;
use froodi::{async_impl::Container, DefaultScope::*, Inject, InjectTransient};
use std::{
    future::Future,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use tokio::{runtime::Builder, sync::Barrier};

const THREADS: usize = 10;
const SCALING_THREADS: [usize; 4] = [1, 2, 4, 8];

async fn run_async_bench_threads<W, F, Fut>(threads: usize, mut make_test_fn: W, iters: u64) -> Duration
where
    W: FnMut() -> F,
    F: FnMut() -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    let barrier = Arc::new(Barrier::new(threads + 1));
    let elapsed_handles = Arc::new((0..threads).map(|_| AtomicU64::default()).collect::<Box<[_]>>());

    let mut handles = Vec::with_capacity(threads);

    for i in 0..threads {
        let barrier = barrier.clone();
        let elapsed_handles = elapsed_handles.clone();
        let mut test_fn = make_test_fn();

        handles.push(tokio::spawn(async move {
            barrier.wait().await;
            let start = Instant::now();
            for _ in 0..iters {
                test_fn().await;
            }
            elapsed_handles[i].store(start.elapsed().as_nanos() as u64, Ordering::Relaxed);
        }));
    }

    barrier.wait().await;

    for handle in handles {
        handle.await.unwrap();
    }

    let mut nanos = Vec::with_capacity(threads);
    for elapsed_handle in elapsed_handles.iter() {
        nanos.push(elapsed_handle.load(Ordering::Relaxed));
    }
    Duration::from_nanos(nanos.iter().sum::<u64>() / nanos.len() as u64)
}

fn criterion_benchmark(c: &mut Criterion) {
    let rt = Builder::new_multi_thread().worker_threads(THREADS).enable_all().build().unwrap();

    let mut group = c.benchmark_group("async_concurrent");
    group.sample_size(30);
    group.warm_up_time(Duration::from_secs(3));

    group.bench_function(BenchmarkId::new("get_single", THREADS), |b| {
        struct A;

        let container = Container::new(registry! {
            scope(App) [ provide(async || Ok(A)) ]
        });

        b.to_async(&rt).iter_custom(|iters| {
            let container = container.clone();
            run_async_bench_threads(
                THREADS,
                move || {
                    let container = container.clone();
                    move || {
                        let container = container.clone();
                        async move {
                            container.get::<A>().await.unwrap();
                        }
                    }
                },
                (iters + THREADS as u64 - 1) / THREADS as u64,
            )
        });
    });

    group.bench_function(BenchmarkId::new("get_many", THREADS), |b| {
        struct A(Arc<B>, Arc<C>);
        struct B(i32);
        struct C(Arc<Ca>);
        struct Ca(Arc<Caa>);
        struct Caa(Arc<Caaa>);
        struct Caaa(Arc<Caaaa>);
        struct Caaaa(Arc<Caaaaa>);
        struct Caaaaa;

        let container = Container::new(registry! {
            scope(Runtime) [ provide(async || Ok(Caaaaa)) ],
            scope(App) [ provide(async |Inject(caaaaa): Inject<Caaaaa>| Ok(Caaaa(caaaaa))) ],
            scope(Session) [ provide(async |Inject(caaaa): Inject<Caaaa>| Ok(Caaa(caaaa))) ],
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
        })
        .enter()
        .with_scope(Step)
        .build()
        .unwrap();

        b.to_async(&rt).iter_custom(|iters| {
            let container = container.clone();
            async move {
                run_async_bench_threads(
                    THREADS,
                    || {
                        let container = container.clone();
                        move || {
                            let container = container.clone();
                            async move {
                                container.get::<A>().await.unwrap();
                            }
                        }
                    },
                    (iters + THREADS as u64 - 1) / THREADS as u64,
                )
                .await
            }
        });
    });

    group.bench_function(BenchmarkId::new("get_transient_single", THREADS), |b| {
        struct A;

        let container = Container::new(registry! {
            scope(App) [ provide(async || Ok(A)) ]
        });

        b.to_async(&rt).iter_custom(|iters| {
            let container = container.clone();
            async move {
                run_async_bench_threads(
                    THREADS,
                    || {
                        let container = container.clone();
                        move || {
                            let container = container.clone();
                            async move {
                                container.get_transient::<A>().await.unwrap();
                            }
                        }
                    },
                    (iters + THREADS as u64 - 1) / THREADS as u64,
                )
                .await
            }
        });
    });

    group.bench_function(BenchmarkId::new("get_transient_many", THREADS), |b| {
        struct A(B, C);
        struct B(i32);
        struct C(Ca);
        struct Ca(Caa);
        struct Caa(Caaa);
        struct Caaa(Caaaa);
        struct Caaaa(Caaaaa);
        struct Caaaaa;

        let container = Container::new(registry! {
            scope(Runtime) [ provide(async || Ok(Caaaaa)) ],
            scope(App) [ provide(async |InjectTransient(caaaaa): InjectTransient<Caaaaa>| Ok(Caaaa(caaaaa))) ],
            scope(Session) [ provide(async |InjectTransient(caaaa): InjectTransient<Caaaa>| Ok(Caaa(caaaa))) ],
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
        })
        .enter()
        .with_scope(Step)
        .build()
        .unwrap();

        b.to_async(&rt).iter_custom(|iters| {
            let container = container.clone();
            async move {
                run_async_bench_threads(
                    THREADS,
                    || {
                        let container = container.clone();
                        move || {
                            let container = container.clone();
                            async move {
                                container.get_transient::<A>().await.unwrap();
                            }
                        }
                    },
                    (iters + THREADS as u64 - 1) / THREADS as u64,
                )
                .await
            }
        });
    });

    for thread_count in SCALING_THREADS {
        group.bench_with_input(BenchmarkId::new("scaling", thread_count), &thread_count, |b, thread_count| {
            struct A(Arc<B>);
            struct B(Arc<C>);
            struct C;

            let container = Container::new(registry! {
                scope(App) [ provide(async || Ok(C)) ],
                scope(Request) [
                    provide(async |Inject(c): Inject<C>| Ok(B(c))),
                    provide(async |Inject(b): Inject<B>| Ok(A(b))),
                ],
            })
            .enter()
            .with_scope(Request)
            .build()
            .unwrap();

            b.to_async(&rt).iter_custom(|iters| {
                let container = container.clone();
                async move {
                    run_async_bench_threads(
                        *thread_count,
                        || {
                            let container = container.clone();
                            move || {
                                let container = container.clone();
                                async move {
                                    container.get::<A>().await.unwrap();
                                }
                            }
                        },
                        (iters + *thread_count as u64 - 1) / *thread_count as u64,
                    )
                    .await
                }
            });
        });
    }

    group.finish();
}

criterion_group!(async_concurrent_benches, criterion_benchmark);
criterion_main!(async_concurrent_benches);
