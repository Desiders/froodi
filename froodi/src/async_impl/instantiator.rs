use alloc::{boxed::Box, collections::btree_set::BTreeSet};
use core::{any::Any, future::Future};
use tracing::debug;

use super::{
    service::{service_fn, BoxCloneService, Service},
    Container,
};
mod linked;

use self::linked::ErasedInstantiator;
use crate::{
    dependency::Dependency,
    dependency_resolver::DependencyResolver,
    errors::{InstantiateErrorKind, InstantiatorErrorKind},
    registry::RegistrationId,
    utils::{
        future::BoxFuture,
        thread_safety::{RcAnyThreadSafety, RcThreadSafety, SendSafety, SyncSafety},
    },
    ResolveErrorKind, TypeInfo,
};

pub trait Instantiator<Deps>: Clone + 'static
where
    Deps: DependencyResolver,
{
    type Provides: 'static;
    type Error: Into<InstantiateErrorKind>;

    fn instantiate(&mut self, dependencies: Deps) -> impl Future<Output = Result<Self::Provides, Self::Error>> + SendSafety;

    #[doc(hidden)]
    fn instantiate_linked(
        &self,
        container: &Container,
        edges: &[RegistrationId],
    ) -> impl Future<Output = Result<Self::Provides, InstantiatorErrorKind<ResolveErrorKind, InstantiateErrorKind>>> + SendSafety
    where
        Self: SendSafety,
    {
        let mut instantiator = self.clone();
        async move {
            let dependencies = Deps::resolve_async_linked(container, &mut edges.iter())
                .await
                .map_err(|err| InstantiatorErrorKind::Deps(err.into()))?;
            instantiator
                .instantiate(dependencies)
                .await
                .map_err(|err| InstantiatorErrorKind::Factory(err.into()))
        }
    }

    fn dependencies() -> BTreeSet<Dependency>;
}

pub(crate) type BoxedCloneInstantiator<DepsErr, FactoryErr> =
    BoxCloneService<Container, Box<dyn Any>, InstantiatorErrorKind<DepsErr, FactoryErr>>;

#[must_use]
pub(crate) fn boxed_instantiator<Inst, Deps>(instantiator: Inst) -> BoxedCloneInstantiator<Deps::Error, Inst::Error>
where
    Inst: Instantiator<Deps> + SendSafety + SyncSafety,
    Deps: DependencyResolver,
{
    BoxCloneService::new(Box::new(service_fn({
        move |container| {
            let mut instantiator = instantiator.clone();

            async move {
                let dependencies = match Deps::resolve_async(&container).await {
                    Ok(dependencies) => dependencies,
                    Err(err) => return Err(InstantiatorErrorKind::Deps(err)),
                };
                let dependency = match instantiator.instantiate(dependencies).await {
                    Ok(dependency) => dependency,
                    Err(err) => return Err(InstantiatorErrorKind::Factory(err)),
                };

                debug!("Resolved");

                Ok(Box::new(dependency) as _)
            }
        }
    })))
}

#[must_use]
pub(crate) fn boxed_container_instantiator() -> BoxedCloneInstantiator<ResolveErrorKind, InstantiateErrorKind> {
    BoxCloneService::new(Box::new(service_fn(async move |container| Ok(Box::new(container) as _))))
}

macro_rules! impl_instantiator {
    (
        [$($ty:ident),*]
    ) => {
        #[allow(non_snake_case)]
        impl<F, Fut, Response, Err, $($ty,)*> Instantiator<($($ty,)*)> for F
        where
            F: FnMut($($ty,)*) -> Fut + SendSafety + Clone + 'static,
            Fut: Future<Output = Result<Response, Err>> + SendSafety,
            Response: 'static,
            Err: Into<InstantiateErrorKind>,
            $( $ty: DependencyResolver + SendSafety + 'static, )*
        {
            type Provides = Response;
            type Error = Err;

            #[inline]
            fn instantiate(&mut self, ($($ty,)*): ($($ty,)*)) -> impl Future<Output = Result<Self::Provides, Self::Error>> + SendSafety  {
                async move { self($($ty,)*).await }
            }

            #[inline]
            fn dependencies() -> BTreeSet<Dependency> {
                BTreeSet::from_iter([
                    $(
                        Dependency {
                            type_info: $ty::type_info(),
                        }
                    ),*
                ])
            }
        }
    };
}

all_the_tuples!(impl_instantiator);

#[derive(Clone)]
pub(crate) enum RegistrationInstantiator {
    Runtime(BoxedCloneInstantiator<ResolveErrorKind, InstantiateErrorKind>),
    Linked(ErasedInstantiator),
}

impl From<BoxedCloneInstantiator<ResolveErrorKind, InstantiateErrorKind>> for RegistrationInstantiator {
    fn from(inst: BoxedCloneInstantiator<ResolveErrorKind, InstantiateErrorKind>) -> Self {
        Self::Runtime(inst)
    }
}

type InstError = InstantiatorErrorKind<ResolveErrorKind, InstantiateErrorKind>;
pub(super) type InstantiatorFuture<'a> = BoxFuture<'a, Result<Box<dyn Any>, InstError>>;
pub(super) type ResolveFuture<'a> = BoxFuture<'a, Result<RcAnyThreadSafety, ResolveErrorKind>>;

impl RegistrationInstantiator {
    #[allow(clippy::manual_async_fn)]
    pub(crate) fn call<'a>(&'a self, container: &'a Container) -> impl Future<Output = Result<Box<dyn Any>, InstError>> + SendSafety + 'a {
        async move {
            match self {
                Self::Runtime(inst) => {
                    let container = container.clone();
                    Service::call(&mut inst.clone(), container).await
                }
                Self::Linked(inst) => inst.call(container).await,
            }
        }
    }

    pub(super) fn call_boxed<'a>(&'a self, container: &'a Container) -> InstantiatorFuture<'a> {
        match self {
            Self::Linked(inst) => inst.call(container),
            Self::Runtime(_) => Box::pin(self.call(container)),
        }
    }

    pub(super) async fn call_shared<Dep: SendSafety + SyncSafety + 'static>(
        &self,
        container: &Container,
        type_info: &TypeInfo,
    ) -> Result<RcThreadSafety<Dep>, ResolveErrorKind> {
        match self {
            Self::Linked(inst) => match inst.call_shared(container).await {
                Ok(dependency) => dependency
                    .downcast::<Dep>()
                    .map_err(|incorrect_type| ResolveErrorKind::IncorrectType {
                        expected: type_info.clone(),
                        actual: TypeInfo::of_val::<dyn Any>(&*incorrect_type),
                    }),
                Err(InstantiatorErrorKind::Deps(err)) => Err(ResolveErrorKind::Instantiator(InstantiatorErrorKind::Deps(Box::new(err)))),
                Err(InstantiatorErrorKind::Factory(err)) => Err(ResolveErrorKind::Instantiator(InstantiatorErrorKind::Factory(err))),
            },
            Self::Runtime(_) => match self.call(container).await {
                Ok(dependency) => match dependency.downcast::<Dep>() {
                    Ok(dependency) => Ok(RcThreadSafety::new(*dependency)),
                    Err(incorrect_type) => Err(ResolveErrorKind::IncorrectType {
                        expected: type_info.clone(),
                        actual: TypeInfo::of_val(&*incorrect_type),
                    }),
                },
                Err(InstantiatorErrorKind::Deps(err)) => Err(ResolveErrorKind::Instantiator(InstantiatorErrorKind::Deps(Box::new(err)))),
                Err(InstantiatorErrorKind::Factory(err)) => Err(ResolveErrorKind::Instantiator(InstantiatorErrorKind::Factory(err))),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::{boxed_instantiator, DependencyResolver, InstantiateErrorKind, Instantiator};
    use crate::{
        async_impl::{service::Service as _, Container},
        registry,
        scope::DefaultScope::*,
        utils::thread_safety::RcThreadSafety,
        Inject, InjectTransient,
    };

    use alloc::{
        format,
        string::{String, ToString as _},
    };
    use core::sync::atomic::{AtomicU8, Ordering};
    use tracing::debug;
    use tracing_test::traced_test;

    struct Request(bool);
    struct Response(bool);

    #[test]
    fn test_factory_helper() {
        fn resolver<Deps: DependencyResolver, F: Instantiator<Deps>>(_f: F) {}

        resolver(async || Ok::<_, InstantiateErrorKind>(()));
    }

    #[tokio::test]
    #[traced_test]
    async fn test_boxed_instantiator_factory() {
        let instantiator_request_call_count = RcThreadSafety::new(AtomicU8::new(0));
        let instantiator_response_call_count = RcThreadSafety::new(AtomicU8::new(0));

        let mut instantiator_response = boxed_instantiator({
            let instantiator_response_call_count = instantiator_response_call_count.clone();
            move |InjectTransient(Request(val_1)), InjectTransient(Request(val_2))| {
                let instantiator_response_call_count = instantiator_response_call_count.clone();

                async move {
                    assert_eq!(val_1, val_2);

                    instantiator_response_call_count.fetch_add(1, Ordering::SeqCst);

                    debug!("Call instantiator response");
                    Ok::<_, InstantiateErrorKind>(Response(val_1))
                }
            }
        });

        let container = Container::new(registry! {
            scope(App) [
                provide({
                    let instantiator_request_call_count = instantiator_request_call_count.clone();
                    move || {
                        let instantiator_request_call_count = instantiator_request_call_count.clone();

                        async move {
                            instantiator_request_call_count.fetch_add(1, Ordering::SeqCst);

                            debug!("Call instantiator request");
                            Ok::<_, InstantiateErrorKind>(Request(true))
                        }
                    }
                }),
            ]
        });

        let response_1 = instantiator_response.call(container.clone()).await.unwrap();
        let response_2 = instantiator_response.call(container).await.unwrap();

        assert!(response_1.downcast::<Response>().unwrap().0);
        assert!(response_2.downcast::<Response>().unwrap().0);
        assert_eq!(instantiator_request_call_count.load(Ordering::SeqCst), 4);
        assert_eq!(instantiator_response_call_count.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    #[traced_test]
    async fn test_boxed_instantiator_cached_factory() {
        let instantiator_request_call_count = RcThreadSafety::new(AtomicU8::new(0));
        let instantiator_response_call_count = RcThreadSafety::new(AtomicU8::new(0));

        let mut instantiator_response = boxed_instantiator({
            let instantiator_response_call_count = instantiator_response_call_count.clone();
            move |val_1: Inject<Request>, val_2: Inject<Request>| {
                let instantiator_response_call_count = instantiator_response_call_count.clone();

                async move {
                    assert_eq!(val_1.0 .0, val_2.0 .0);

                    instantiator_response_call_count.fetch_add(1, Ordering::SeqCst);

                    debug!("Call instantiator response");
                    Ok::<_, InstantiateErrorKind>(Response(val_1.0 .0))
                }
            }
        });

        let container = Container::new(registry! {
            scope(App) [
                provide({
                    let instantiator_request_call_count = instantiator_request_call_count.clone();
                    move || {
                        let instantiator_request_call_count = instantiator_request_call_count.clone();

                        async move {
                            instantiator_request_call_count.fetch_add(1, Ordering::SeqCst);

                            debug!("Call instantiator request");
                            Ok::<_, InstantiateErrorKind>(Request(true))
                        }
                    }
                }),
            ]
        });

        let response_1 = instantiator_response.call(container.clone()).await.unwrap();
        let response_2 = instantiator_response.call(container.clone()).await.unwrap();
        let response_3 = instantiator_response.call(container).await.unwrap();

        assert!(response_1.downcast::<Response>().unwrap().0);
        assert!(response_2.downcast::<Response>().unwrap().0);
        assert!(response_3.downcast::<Response>().unwrap().0);
        assert_eq!(instantiator_request_call_count.load(Ordering::SeqCst), 1);
        // We don't cache instantiator provides of main factory here, we do it in container
        assert_eq!(instantiator_response_call_count.load(Ordering::SeqCst), 3);
    }
}
