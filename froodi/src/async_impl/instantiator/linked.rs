use super::{InstError, Instantiator, InstantiatorFuture, RegistrationInstantiator, ResolveFuture};
use crate::{
    async_impl::Container,
    errors::InstantiatorErrorKind,
    registry::{AsyncInstantiatorData, RegistrationId},
    utils::{
        future::BoxFuture,
        shared_slice::SharedSlice,
        thread_safety::{RcAnyThreadSafety, RcThreadSafety, SendSafety, SyncSafety},
    },
    DependencyResolver, ResolveErrorKind, TypeInfo,
};
use alloc::{boxed::Box, collections::BTreeMap, vec::Vec};
use core::{
    any::{Any, TypeId},
    marker::PhantomData,
};

trait LinkedCall: SendSafety + SyncSafety {
    fn call<'a>(&'a self, container: &'a Container, edges: &'a [RegistrationId]) -> InstantiatorFuture<'a>;

    fn resolve<'a>(
        &'a self,
        container: &'a Container,
        data: &'a AsyncInstantiatorData,
        edges: &'a [RegistrationId],
        expected: &TypeInfo,
    ) -> Option<ResolveFuture<'a>>;

    fn call_shared<'a>(
        &'a self,
        container: &'a Container,
        edges: &'a [RegistrationId],
    ) -> BoxFuture<'a, Result<RcAnyThreadSafety, InstError>>;
}

struct InstAdapter<Inst, Deps> {
    inst: Inst,
    marker: PhantomData<fn() -> Deps>,
}

impl<Inst, Deps> LinkedCall for InstAdapter<Inst, Deps>
where
    Inst: Instantiator<Deps> + SendSafety + SyncSafety,
    Deps: DependencyResolver + SendSafety + 'static,
    Inst::Provides: SendSafety + SyncSafety,
{
    fn call<'a>(&'a self, container: &'a Container, edges: &'a [RegistrationId]) -> InstantiatorFuture<'a> {
        let future = self.inst.instantiate_linked(container, edges);
        Box::pin(async move { future.await.map(|out| Box::new(out) as Box<dyn Any>) })
    }

    fn resolve<'a>(
        &'a self,
        container: &'a Container,
        data: &'a AsyncInstantiatorData,
        edges: &'a [RegistrationId],
        expected: &TypeInfo,
    ) -> Option<ResolveFuture<'a>> {
        if expected.id != TypeId::of::<Inst::Provides>() {
            return None;
        }

        Some(Box::pin(async move {
            container
                .get_in_scope(data, || async {
                    match self.inst.instantiate_linked(container, edges).await {
                        Ok(dependency) => Ok(RcThreadSafety::new(dependency)),
                        Err(InstantiatorErrorKind::Deps(err)) => {
                            Err(ResolveErrorKind::Instantiator(InstantiatorErrorKind::Deps(Box::new(err))))
                        }
                        Err(InstantiatorErrorKind::Factory(err)) => {
                            Err(ResolveErrorKind::Instantiator(InstantiatorErrorKind::Factory(err)))
                        }
                    }
                })
                .await
                .map(|dependency| dependency as RcAnyThreadSafety)
        }))
    }

    fn call_shared<'a>(
        &'a self,
        container: &'a Container,
        edges: &'a [RegistrationId],
    ) -> BoxFuture<'a, Result<RcAnyThreadSafety, InstError>> {
        let future = self.inst.instantiate_linked(container, edges);
        Box::pin(async move { future.await.map(|out| RcThreadSafety::new(out) as RcAnyThreadSafety) })
    }
}

#[derive(Clone)]
pub(crate) struct ErasedInstantiator {
    inst: RcThreadSafety<dyn LinkedCall>,
    pub(crate) keys: SharedSlice<TypeInfo>,
    pub(crate) edges: SharedSlice<RegistrationId>,
}

impl RegistrationInstantiator {
    pub(crate) fn linked<Inst, Deps>(inst: Inst, edges: Vec<RegistrationId>) -> Self
    where
        Inst: Instantiator<Deps> + SendSafety + SyncSafety,
        Deps: DependencyResolver + SendSafety + 'static,
        Inst::Provides: SendSafety + SyncSafety,
    {
        let inst = RcThreadSafety::new(InstAdapter::<Inst, Deps> { inst, marker: PhantomData });
        Self::Linked(ErasedInstantiator {
            inst,
            keys: SharedSlice::new(),
            edges: edges.into(),
        })
    }
}

impl ErasedInstantiator {
    pub(in crate::async_impl) fn resolve<'a>(
        &'a self,
        container: &'a Container,
        data: &'a AsyncInstantiatorData,
        expected: &TypeInfo,
    ) -> Option<ResolveFuture<'a>> {
        self.inst.resolve(container, data, &self.edges, expected)
    }

    #[inline]
    pub(super) fn call<'a>(&'a self, container: &'a Container) -> InstantiatorFuture<'a> {
        self.inst.call(container, &self.edges)
    }

    #[inline]
    pub(super) fn call_shared<'a>(&'a self, container: &'a Container) -> BoxFuture<'a, Result<RcAnyThreadSafety, InstError>> {
        self.inst.call_shared(container, &self.edges)
    }

    pub(crate) fn remap(&mut self, ids: &BTreeMap<TypeInfo, RegistrationId>) {
        self.edges = self
            .keys
            .iter()
            .map(|key| *ids.get(key).expect("linked dependency has no runtime provider"))
            .collect::<Vec<_>>()
            .into();
    }
}
