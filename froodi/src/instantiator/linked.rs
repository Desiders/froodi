use super::{wrap_instantiator_error, Instantiator, RegistrationInstantiator};
use crate::{
    registry::RegistrationId,
    utils::{
        shared_slice::SharedSlice,
        thread_safety::{RcThreadSafety, SendSafety, SyncSafety},
    },
    Container, DependencyResolver, ResolveErrorKind, TypeInfo,
};
use alloc::{collections::BTreeMap, vec::Vec};
use core::{any::Any, convert::identity, marker::PhantomData};

trait LinkedCall: SendSafety + SyncSafety {
    fn call_shared(
        &self,
        container: &Container,
        edges: &[RegistrationId],
        expected: &TypeInfo,
        output: &mut dyn Any,
    ) -> Result<(), ResolveErrorKind>;

    fn call_transient(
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

impl<Inst, Deps> InstAdapter<Inst, Deps>
where
    Inst: Instantiator<Deps>,
    Deps: DependencyResolver,
{
    // Check the caller's slot before construction. Store the result directly
    // so the resolver never needs to pass a large value through multiple frames.
    fn call<Output: 'static>(
        &self,
        container: &Container,
        edges: &[RegistrationId],
        expected: &TypeInfo,
        output: &mut dyn Any,
        store: impl FnOnce(Inst::Provides) -> Output,
    ) -> Result<(), ResolveErrorKind> {
        let output = output
            .downcast_mut::<Option<Output>>()
            .ok_or_else(|| ResolveErrorKind::IncorrectType {
                expected: expected.clone(),
                actual: TypeInfo::of::<Inst::Provides>(),
            })?;
        self.inst
            .instantiate_linked(container, edges)
            .map(|value| *output = Some(store(value)))
            .map_err(wrap_instantiator_error)
    }
}

impl<Inst, Deps> LinkedCall for InstAdapter<Inst, Deps>
where
    Inst: Instantiator<Deps> + SendSafety + SyncSafety,
    Deps: DependencyResolver + 'static,
{
    fn call_shared(
        &self,
        container: &Container,
        edges: &[RegistrationId],
        expected: &TypeInfo,
        output: &mut dyn Any,
    ) -> Result<(), ResolveErrorKind> {
        self.call(container, edges, expected, output, RcThreadSafety::new)
    }

    fn call_transient(
        &self,
        container: &Container,
        edges: &[RegistrationId],
        expected: &TypeInfo,
        output: &mut dyn Any,
    ) -> Result<(), ResolveErrorKind> {
        self.call(container, edges, expected, output, identity)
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
    pub(super) fn call_shared<Dep: 'static>(
        &self,
        container: &Container,
        expected: &TypeInfo,
    ) -> Result<RcThreadSafety<Dep>, ResolveErrorKind> {
        let mut output = None::<RcThreadSafety<Dep>>;
        self.inst.call_shared(container, &self.edges, expected, &mut output)?;
        Ok(output.expect("linked instantiator should write its result"))
    }

    #[inline]
    pub(super) fn call_transient<Dep: 'static>(
        &self,
        container: &Container,
        expected: &TypeInfo,
        output: &mut Option<Dep>,
    ) -> Result<(), ResolveErrorKind> {
        self.inst.call_transient(container, &self.edges, expected, output)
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
