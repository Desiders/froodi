use alloc::{boxed::Box, collections::btree_set::BTreeSet, sync::Arc, vec};
#[cfg(not(feature = "async"))]
use core::borrow::Borrow;
use core::future::Future;
use dptree::{
    di::{Asyncify, CompiledFn, DependencyMap, Injectable as InjectableTrait},
    Type,
};

#[cfg(feature = "async")]
use crate::async_impl::Container as AsyncContainer;
use crate::{
    any::TypeInfo,
    dependency_resolver::DependencyResolver,
    Container, Context,
    DefaultScope::{self, Request as RequestScope},
    ResolveErrorKind, Scope,
};

#[derive(Clone)]
pub struct MapInject<T>(pub Arc<T>);

impl<T: Send + Sync + 'static> DependencyResolver for MapInject<T> {
    type Error = ResolveErrorKind;

    fn resolve(container: &Container) -> Result<Self, Self::Error> {
        let map = container.get::<DependencyMap>()?;
        match map.try_get::<T>() {
            Some(val) => Ok(Self(val)),
            None => Err(Self::Error::NoInstantiator {
                type_info: TypeInfo::of::<T>(),
            }),
        }
    }

    #[cfg(feature = "async")]
    async fn resolve_async(container: &AsyncContainer) -> Result<Self, Self::Error> {
        let map = container.get::<DependencyMap>().await?;
        match map.try_get::<T>() {
            Some(val) => Ok(Self(val)),
            None => Err(Self::Error::NoInstantiator {
                type_info: TypeInfo::of::<T>(),
            }),
        }
    }
}

pub struct Injectable<F, const PREFER_SYNC_OVER_ASYNC: bool = true>(F);

pub struct FallibleInjectable<F, const PREFER_SYNC_OVER_ASYNC: bool = true>(F);

#[derive(Debug, thiserror::Error)]
pub enum InjectErrorKind {
    #[error("Froodi container not found in dptree's dependency map")]
    ContainerNotFound,
    #[error(transparent)]
    Resolve(ResolveErrorKind),
}

impl<F, const PREFER_SYNC_OVER_ASYNC: bool> Injectable<F, PREFER_SYNC_OVER_ASYNC> {
    #[inline]
    pub fn fallible(self) -> FallibleInjectable<F, PREFER_SYNC_OVER_ASYNC> {
        FallibleInjectable(self.0)
    }
}

impl<F> Injectable<F, true> {
    #[inline]
    pub const fn new(this: F) -> Self {
        Self(this)
    }

    #[inline]
    pub const fn new_sync_over_async(this: F) -> Self {
        Self::new(this)
    }
}

impl<F> Injectable<F, false> {
    #[inline]
    pub const fn new_async_over_sync(this: F) -> Self {
        Self(this)
    }
}

macro_rules! impl_setup {
    (
        $StructName:ident,
        $ContainerType:ty
    ) => {
        pub struct $StructName<WithScope> {
            container: $ContainerType,
            scope: WithScope,
        }

        impl<WithScope> InjectableTrait<Option<$ContainerType>, ()> for $StructName<WithScope>
        where
            WithScope: Scope + Clone + Send + Sync + 'static,
        {
            /// # Panics
            /// Function enters child specified scope and panics on failure
            fn inject<'a>(&'a self, map: &'a DependencyMap) -> CompiledFn<'a, Option<$ContainerType>> {
                Arc::new(move || {
                    Box::pin(async move {
                        let mut context = Context::new();
                        context.insert(map.clone());

                        self.container
                            .clone()
                            .enter()
                            .with_scope(self.scope.clone())
                            .with_context(context)
                            .build()
                            .ok()
                    })
                })
            }

            fn input_types() -> BTreeSet<Type> {
                BTreeSet::from_iter(vec![Type::of::<()>()])
            }
        }
    };
}
impl_setup!(Setup, Container);

#[cfg(feature = "async")]
impl_setup!(AsyncSetup, AsyncContainer);

#[inline]
#[must_use]
pub const fn setup<WithScope>(container: Container, scope: WithScope) -> Setup<WithScope>
where
    WithScope: Scope + Clone + Send + Sync + 'static,
{
    Setup { container, scope }
}

#[inline]
#[must_use]
pub const fn setup_default(container: Container) -> Setup<DefaultScope> {
    setup(container, RequestScope)
}

#[inline]
#[must_use]
#[cfg(feature = "async")]
pub const fn setup_async<WithScope>(container: AsyncContainer, scope: WithScope) -> AsyncSetup<WithScope>
where
    WithScope: Scope + Clone + Send + Sync + 'static,
{
    AsyncSetup { container, scope }
}

#[inline]
#[must_use]
#[cfg(feature = "async")]
pub const fn setup_async_default(container: AsyncContainer) -> AsyncSetup<DefaultScope> {
    setup_async(container, RequestScope)
}

macro_rules! impl_injectable {
    (
        [$($ty:ident),*]
    ) => {
        #[allow(non_snake_case)]
        impl<F, Output, Fut, const PREFER_SYNC_OVER_ASYNC: bool, $($ty,)*> InjectableTrait<Output, ($($ty,)*)> for Injectable<F, PREFER_SYNC_OVER_ASYNC>
        where
            F: Fn($($ty,)*) -> Fut + Sync,
            Fut: Future<Output = Output> + Send + 'static,
            Output: Send + 'static,
            $($ty: DependencyResolver + Send + 'static),*
        {
            #[cfg(not(feature = "async"))]
            #[allow(non_snake_case, unused_variables)]
            fn inject<'a>(&'a self, map: &'a DependencyMap) -> CompiledFn<'a, Output> {
                let Self(this) = self;
                Arc::new( move ||  {
                    let container = Borrow::<Container>::borrow(&map.get()).clone();
                    $( let $ty = $ty::resolve(&container).map_err(Into::into).unwrap(); )*
                    Box::pin(async move {
                        let res = this( $( $ty ),* ).await;
                        container.close();
                        res
                    })
                })
            }

            #[cfg(feature = "async")]
            #[allow(non_snake_case, unused_variables)]
            fn inject<'a>(&'a self, map: &'a DependencyMap) -> CompiledFn<'a, Output> {
                let Self(this) = self;
                Arc::new(move || Box::pin(async move {
                    let container_sync = map.try_get::<Container>();
                    let container_async = map.try_get::<AsyncContainer>();

                    $( let $ty =
                        if PREFER_SYNC_OVER_ASYNC {
                            match container_sync {
                                Some(ref container) => $ty::resolve(&container).map_err(Into::into).unwrap(),
                                None => match container_async {
                                    Some(ref container) => $ty::resolve_async(&container).await.map_err(Into::into).unwrap(),
                                    None => panic!("sync and async containers are not found"),
                                },
                            }
                        } else {
                            match container_async {
                                Some(ref container) => $ty::resolve_async(&container).await.map_err(Into::into).unwrap(),
                                None => match container_sync {
                                    Some(ref container) => $ty::resolve(&container).map_err(Into::into).unwrap(),
                                    None => panic!("sync and async containers are not found"),
                                },
                            }
                        };
                    )*
                    let res = this( $( $ty ),* ).await;
                    if let Some(container) = container_async {
                        container.close().await;
                    }
                    if let Some(container) = container_sync {
                        container.close();
                    }
                    res
                }))
            }

            fn input_types() -> BTreeSet<Type> {
                BTreeSet::from_iter(vec![
                    $(Type::of::<$ty>()),*
                ])
            }
        }

        #[allow(non_snake_case)]
        impl<F, Output, const PREFER_SYNC_OVER_ASYNC: bool, $($ty,)*> InjectableTrait<Output, ($($ty,)*)> for Injectable<Asyncify<F>, PREFER_SYNC_OVER_ASYNC>
        where
            F: Fn($($ty,)*) -> Output + Sync,
            Output: Send + 'static,
            $($ty: DependencyResolver + Send + 'static),*
        {
            #[cfg(not(feature = "async"))]
            #[allow(non_snake_case, unused_variables)]
            fn inject<'a>(&'a self, map: &'a DependencyMap) -> CompiledFn<'a, Output> {
                let Self(Asyncify(this)) = self;
                Arc::new( move ||  {
                    let container = Borrow::<Container>::borrow(&map.get()).clone();
                    $( let $ty = $ty::resolve(&container).map_err(Into::into).unwrap(); )*
                    Box::pin(async move {
                        let res = this( $( $ty ),* );
                        container.close();
                        res
                    })
                })
            }

            #[cfg(feature = "async")]
            #[allow(non_snake_case, unused_variables)]
            fn inject<'a>(&'a self, map: &'a DependencyMap) -> CompiledFn<'a, Output> {
                let Self(Asyncify(this)) = self;
                Arc::new(move || Box::pin(async move {
                    let container_sync = map.try_get::<Container>();
                    let container_async = map.try_get::<AsyncContainer>();

                    $( let $ty =
                        if PREFER_SYNC_OVER_ASYNC {
                            match container_sync {
                                Some(ref container) => $ty::resolve(&container).map_err(Into::into).unwrap(),
                                None => match container_async {
                                    Some(ref container) => $ty::resolve_async(&container).await.map_err(Into::into).unwrap(),
                                    None => panic!("sync and async containers are not found"),
                                },
                            }
                        } else {
                            match container_async {
                                Some(ref container) => $ty::resolve_async(&container).await.map_err(Into::into).unwrap(),
                                None => match container_sync {
                                    Some(ref container) => $ty::resolve(&container).map_err(Into::into).unwrap(),
                                    None => panic!("sync and async containers are not found"),
                                },
                            }
                        };
                    )*
                    let res = this( $( $ty ),* );
                    if let Some(container) = container_async {
                        container.close().await;
                    }
                    if let Some(container) = container_sync {
                        container.close();
                    }
                    res
                }))
            }

            fn input_types() -> BTreeSet<Type> {
                BTreeSet::from_iter(vec![
                    $(Type::of::<$ty>()),*
                ])
            }
        }
    };
}

all_the_tuples!(impl_injectable);

#[cfg_attr(not(feature = "async"), allow(clippy::unused_async))]
async fn resolve_dependency<T: DependencyResolver, const PREFER_SYNC_OVER_ASYNC: bool>(
    container_sync: Option<&Container>,
    #[cfg(feature = "async")] container_async: Option<&AsyncContainer>,
) -> Result<T, InjectErrorKind> {
    #[cfg(feature = "async")]
    if let Some(container) = container_async {
        if !PREFER_SYNC_OVER_ASYNC || container_sync.is_none() {
            return T::resolve_async(container)
                .await
                .map_err(|err| InjectErrorKind::Resolve(err.into()));
        }
    }

    let container = container_sync.ok_or(InjectErrorKind::ContainerNotFound)?;
    T::resolve(container).map_err(|err| InjectErrorKind::Resolve(err.into()))
}

macro_rules! impl_fallible_injectable {
    (
        @inject $map:ident, $prefer_sync:ident, [$($ty:ident),*], $call:expr
    ) => {
        Arc::new(move || {
            Box::pin(async move {
                let container_sync = $map.try_get::<Container>();
                #[cfg(feature = "async")]
                let container_async = $map.try_get::<AsyncContainer>();

                let res = async {
                    $(
                        let $ty = resolve_dependency::<$ty, $prefer_sync>(
                            container_sync.as_deref(),
                            #[cfg(feature = "async")]
                            container_async.as_deref(),
                        ).await?;
                    )*
                    Ok($call)
                }.await;

                #[cfg(feature = "async")]
                if let Some(container) = container_async {
                    container.close().await;
                }
                if let Some(container) = container_sync {
                    container.close();
                }
                res
            })
        })
    };
    (
        [$($ty:ident),*]
    ) => {
        #[allow(non_snake_case)]
        impl<F, Output, Fut, const PREFER_SYNC_OVER_ASYNC: bool, $($ty,)*> InjectableTrait<Result<Output, InjectErrorKind>, ($($ty,)*)>
            for FallibleInjectable<F, PREFER_SYNC_OVER_ASYNC>
        where
            F: Fn($($ty,)*) -> Fut + Sync,
            Fut: Future<Output = Output> + Send + 'static,
            Output: Send + 'static,
            $($ty: DependencyResolver + Send + 'static),*
        {
            fn inject<'a>(&'a self, map: &'a DependencyMap) -> CompiledFn<'a, Result<Output, InjectErrorKind>> {
                let Self(this) = self;
                impl_fallible_injectable!(@inject map, PREFER_SYNC_OVER_ASYNC, [$($ty),*], this($($ty),*).await)
            }

            fn input_types() -> BTreeSet<Type> {
                BTreeSet::from_iter(vec![
                    $(Type::of::<$ty>()),*
                ])
            }
        }

        #[allow(non_snake_case)]
        impl<F, Output, const PREFER_SYNC_OVER_ASYNC: bool, $($ty,)*> InjectableTrait<Result<Output, InjectErrorKind>, ($($ty,)*)>
            for FallibleInjectable<Asyncify<F>, PREFER_SYNC_OVER_ASYNC>
        where
            F: Fn($($ty,)*) -> Output + Sync,
            Output: Send + 'static,
            $($ty: DependencyResolver + Send + 'static),*
        {
            fn inject<'a>(&'a self, map: &'a DependencyMap) -> CompiledFn<'a, Result<Output, InjectErrorKind>> {
                let Self(Asyncify(this)) = self;
                impl_fallible_injectable!(@inject map, PREFER_SYNC_OVER_ASYNC, [$($ty),*], this($($ty),*))
            }

            fn input_types() -> BTreeSet<Type> {
                BTreeSet::from_iter(vec![
                    $(Type::of::<$ty>()),*
                ])
            }
        }
    };
}

all_the_tuples!(impl_fallible_injectable);

#[cfg(test)]
mod tests {
    #[cfg(feature = "async")]
    use super::{setup_async_default, setup_default, AsyncContainer};
    use super::{Arc, Asyncify, Container, InjectErrorKind, Injectable, InjectableTrait, MapInject, RequestScope, ResolveErrorKind};
    use crate::{registry, Inject, InjectTransient};
    use core::{
        ops::ControlFlow,
        sync::atomic::{AtomicUsize, Ordering},
    };

    #[test]
    fn test_bounds() {
        fn impl_bounds<Output: 'static, Args, T: InjectableTrait<Output, Args>>(_val: T) {}

        impl_bounds(Injectable::new(
            async |_val1: MapInject<()>, _val2: Inject<()>, _val3: InjectTransient<()>| (),
        ));
        impl_bounds(Injectable::new(Asyncify(
            |_val1: MapInject<()>, _val2: Inject<()>, _val3: InjectTransient<()>| (),
        )));
    }

    #[tokio::test]
    async fn fallible_endpoint_reports_missing_container() {
        let endpoint: dptree::Endpoint<'_, Result<(), InjectErrorKind>> =
            dptree::endpoint(Injectable::new(async |_: Inject<u32>| panic!("handler should be skipped")).fallible());

        assert!(matches!(
            endpoint.dispatch(dptree::deps![]).await,
            ControlFlow::Break(Err(InjectErrorKind::ContainerNotFound))
        ));
    }

    #[tokio::test]
    async fn fallible_endpoint_closes_scope_after_resolution_error() {
        let finalized = Arc::new(AtomicUsize::new(0));
        let finalizer_count = finalized.clone();
        let container = Container::new(registry! {
            provide(RequestScope, || Ok(42u32), finalizer = move |_: Arc<u32>| {
                finalizer_count.fetch_add(1, Ordering::SeqCst);
            }),
        });
        let child = container.enter().with_scope(RequestScope).build().unwrap();
        let endpoint: dptree::Endpoint<'_, Result<(), InjectErrorKind>> =
            dptree::endpoint(Injectable::new(Asyncify(|_: Inject<u32>, _: Inject<bool>| panic!("handler should be skipped"))).fallible());

        assert!(matches!(
            endpoint.dispatch(dptree::deps![child.clone()]).await,
            ControlFlow::Break(Err(InjectErrorKind::Resolve(ResolveErrorKind::NoInstantiator { .. })))
        ));
        assert_eq!(finalized.load(Ordering::SeqCst), 1);
    }

    #[cfg(feature = "async")]
    #[tokio::test]
    async fn fallible_endpoint_prefers_async_container_and_falls_back_to_sync() {
        let sync = Container::new(registry! { provide(RequestScope, || Ok(1u32)), });
        let asynchronous = AsyncContainer::new(registry! { provide(RequestScope, || async { Ok(2u32) }), });
        let handler = async |Inject(value): Inject<u32>| *value;
        let prefer_async: dptree::Endpoint<'_, _> = dptree::filter_map_async(setup_default(sync.clone()))
            .filter_map_async(setup_async_default(asynchronous))
            .endpoint(Injectable::new_async_over_sync(handler).fallible());
        let sync_only: dptree::Endpoint<'_, _> =
            dptree::filter_map_async(setup_default(sync)).endpoint(Injectable::new_async_over_sync(handler).fallible());

        assert!(matches!(prefer_async.dispatch(dptree::deps![]).await, ControlFlow::Break(Ok(2))));
        assert!(matches!(sync_only.dispatch(dptree::deps![]).await, ControlFlow::Break(Ok(1))));
    }
}
