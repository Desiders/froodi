use super::{Instantiator, RegistrationInstantiator};
use crate::{
    errors::InstantiatorErrorKind,
    registry::RegistrationId,
    utils::{
        shared_slice::SharedSlice,
        thread_safety::{RcThreadSafety, SendSafety, SyncSafety},
    },
    Container, DependencyResolver, ResolveErrorKind, TypeInfo,
};
use alloc::{boxed::Box, collections::BTreeMap, vec::Vec};
use core::{any::Any, marker::PhantomData};

trait LinkedCall: SendSafety + SyncSafety {
    fn call(
        &self,
        container: &Container,
        edges: &[RegistrationId],
        expected: &TypeInfo,
        output: &mut dyn Any,
    ) -> Result<(), ResolveErrorKind>;
}

struct InstAdapter<Inst, Deps> {
    inst: Inst,
    marker: PhantomData<fn() -> Deps>,
}

impl<Inst, Deps> LinkedCall for InstAdapter<Inst, Deps>
where
    Inst: Instantiator<Deps> + SendSafety + SyncSafety,
    Deps: DependencyResolver + 'static,
{
    fn call(
        &self,
        container: &Container,
        edges: &[RegistrationId],
        expected: &TypeInfo,
        output: &mut dyn Any,
    ) -> Result<(), ResolveErrorKind> {
        let value = self.inst.instantiate_linked(container, edges).map_err(|err| {
            ResolveErrorKind::Instantiator(match err {
                InstantiatorErrorKind::Deps(err) => InstantiatorErrorKind::Deps(Box::new(err)),
                InstantiatorErrorKind::Factory(err) => InstantiatorErrorKind::Factory(err),
            })
        })?;
        let output = output
            .downcast_mut::<Option<Inst::Provides>>()
            .ok_or_else(|| ResolveErrorKind::IncorrectType {
                expected: expected.clone(),
                actual: TypeInfo::of::<Inst::Provides>(),
            })?;
        *output = Some(value);
        Ok(())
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
        Deps: DependencyResolver + 'static,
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
    pub(super) fn call<Dep: 'static>(&self, container: &Container, expected: &TypeInfo) -> Result<Dep, ResolveErrorKind> {
        let mut output = None::<Dep>;
        self.inst.call(container, &self.edges, expected, &mut output)?;
        Ok(output.expect("linked instantiator should write its result"))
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
