use super::{Instantiator, InstantiatorFuture, RegistrationInstantiator, ResolveFuture};
use crate::{
    async_impl::Container,
    errors::InstantiatorErrorKind,
    registry::{AsyncInstantiatorData, RegistrationId},
    utils::{
        shared_slice::SharedSlice,
        thread_safety::{RcAnyThreadSafety, RcThreadSafety, SendSafety, SyncSafety},
    },
    DependencyResolver, ResolveErrorKind, TypeInfo,
};
use alloc::{boxed::Box, collections::BTreeMap, vec::Vec};
use core::{any::Any, marker::PhantomData};

trait LinkedCall: SendSafety + SyncSafety {
    fn call<'a>(&'a self, container: &'a Container, edges: &'a [RegistrationId]) -> InstantiatorFuture<'a>;

    fn call_shared<'a>(
        &'a self,
        container: &'a Container,
        data: &'a AsyncInstantiatorData,
        edges: &'a [RegistrationId],
        type_info: TypeInfo,
    ) -> Result<ResolveFuture<'a>, ResolveErrorKind>;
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

    fn call_shared<'a>(
        &'a self,
        container: &'a Container,
        data: &'a AsyncInstantiatorData,
        edges: &'a [RegistrationId],
        type_info: TypeInfo,
    ) -> Result<ResolveFuture<'a>, ResolveErrorKind> {
        let actual = TypeInfo::of::<Inst::Provides>();
        if actual.id != type_info.id {
            return Err(ResolveErrorKind::IncorrectType {
                expected: type_info,
                actual,
            });
        }
        Ok(Box::pin(container.get_in_scope(data, type_info, move || async move {
            match self.inst.instantiate_linked(container, edges).await {
                Ok(dependency) => Ok(RcThreadSafety::new(dependency) as RcAnyThreadSafety),
                Err(InstantiatorErrorKind::Deps(err)) => Err(ResolveErrorKind::Instantiator(InstantiatorErrorKind::Deps(Box::new(err)))),
                Err(InstantiatorErrorKind::Factory(err)) => Err(ResolveErrorKind::Instantiator(InstantiatorErrorKind::Factory(err))),
            }
        })))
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
    #[inline]
    pub(super) fn call<'a>(&'a self, container: &'a Container) -> InstantiatorFuture<'a> {
        self.inst.call(container, &self.edges)
    }

    #[inline]
    pub(super) fn call_shared<'a>(
        &'a self,
        container: &'a Container,
        data: &'a AsyncInstantiatorData,
        type_info: TypeInfo,
    ) -> Result<ResolveFuture<'a>, ResolveErrorKind> {
        self.inst.call_shared(container, data, &self.edges, type_info)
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
