use tracing::debug;

use super::{Container, ContainerInner};
use crate::{
    cache::{ClosingCache, Resolved},
    registry::InstantiatorData,
    service::Service as _,
};

impl Container {
    /// Closes the container, calling finalizers for resolved dependencies in LIFO order.
    ///
    /// Closing resets the scope's cache to its context before finalizers run.
    /// Values resolved during cleanup belong to the next close.
    #[inline]
    pub fn close(&self) {
        self.inner.close();
    }
}

impl ContainerInner {
    #[inline]
    fn close(&self) {
        self.close_scope();
        if self.close_parent {
            if let Some(parent) = &self.parent {
                parent.close();
                debug!("Parent container closed");
            }
        }
    }

    pub(crate) fn close_scope(&self) {
        let mut closing = ClosingCache::new(&self.cache, &self.context);
        while let Some(Resolved { type_info, dependency }) = closing.pop() {
            let InstantiatorData { finalizer, .. } = self
                .registry
                .get(&type_info)
                .expect("Instantiator should be present for resolved type");

            if let Some(finalizer) = finalizer {
                let _ = finalizer.clone().call(dependency);
                debug!(%type_info, "Finalizer called");
            }
        }
    }
}

impl Drop for ContainerInner {
    fn drop(&mut self) {
        self.close();
        debug!(scope = %self.scope_data, "Container closed on drop");
    }
}
