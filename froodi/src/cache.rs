use alloc::vec::Vec;
use core::{any::TypeId, mem};

use crate::{
    any::{Map, TypeInfo},
    lock::LocalLock,
    utils::thread_safety::{RcAnyThreadSafety, RcThreadSafety, SendSafety, SyncSafety},
    Context,
};

#[derive(Clone)]
pub(crate) struct Cache {
    pub(crate) map: Map,
    pub(crate) resolved: Vec<Resolved>,
}

impl Cache {
    #[inline]
    #[must_use]
    pub fn new() -> Self {
        Self {
            map: Map::new(),
            resolved: Vec::new(),
        }
    }

    #[inline]
    pub(crate) fn insert_rc<T: SendSafety + SyncSafety + 'static>(
        &mut self,
        type_id: TypeId,
        value: RcThreadSafety<T>,
    ) -> Option<RcThreadSafety<T>> {
        self.map.insert(type_id, value).and_then(|boxed| boxed.downcast().ok())
    }

    #[inline]
    pub(crate) fn extend_context(&mut self, context: &Context) {
        self.map.extend_from(&context.map);
    }

    #[inline]
    #[must_use]
    pub(crate) fn child(&self) -> Self {
        Self {
            map: self.map.clone(),
            resolved: Vec::new(),
        }
    }

    #[must_use]
    pub(crate) fn get<T: SendSafety + SyncSafety + 'static>(&self, type_id: &TypeId) -> Option<RcThreadSafety<T>> {
        self.map.get(type_id).and_then(|boxed| boxed.clone().downcast().ok())
    }
}

// Keep the old values alive through finalization. Their destructors can call
// back into the container, so they must run outside the cache lock.
pub(crate) struct ClosingCache<'a> {
    cache: &'a LocalLock<Cache>,
    previous: Cache,
}

impl<'a> ClosingCache<'a> {
    pub(crate) fn new(cache: &'a LocalLock<Cache>, context: &Context) -> Self {
        let next = Cache {
            map: context.map.clone(),
            resolved: Vec::new(),
        };
        let previous = mem::replace(&mut *cache.write(), next);
        Self { cache, previous }
    }

    pub(crate) fn pop(&mut self) -> Option<Resolved> {
        self.previous.resolved.pop()
    }
}

impl Drop for ClosingCache<'_> {
    fn drop(&mut self) {
        let pending = &mut self.previous.resolved;
        if pending.is_empty() {
            return;
        }

        // If close was interrupted, newer values must still be finalized first.
        let mut cache = self.cache.write();
        pending.append(&mut cache.resolved);
        mem::swap(pending, &mut cache.resolved);
    }
}

#[derive(Clone)]
pub(crate) struct Resolved {
    pub(crate) type_info: TypeInfo,
    pub(crate) dependency: RcAnyThreadSafety,
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::{Cache, ClosingCache, Resolved};
    use crate::{any::TypeInfo, lock::LocalLock, utils::thread_safety::RcThreadSafety, Context};
    use core::any::TypeId;

    #[derive(Debug, PartialEq, Eq)]
    struct Foo(u32);
    #[derive(Debug, PartialEq, Eq)]
    struct Bar(u32);

    fn resolved_of<T: Send + Sync + 'static>(value: T) -> Resolved {
        let rc = RcThreadSafety::new(value);
        Resolved {
            type_info: TypeInfo::of::<T>(),
            dependency: rc as _,
        }
    }

    #[test]
    fn new_get_insert_and_replace() {
        let mut cache = Cache::new();
        let id = TypeId::of::<Foo>();

        assert!(cache.get::<Foo>(&id).is_none());

        let first = RcThreadSafety::new(Foo(1));
        let prev = cache.insert_rc::<Foo>(id, first.clone());
        assert!(prev.is_none());

        // get returns the same Arc (pointer identity).
        let got = cache.get::<Foo>(&id).expect("value must be present after insert");
        assert!(RcThreadSafety::ptr_eq(&first, &got));
        assert_eq!(*got, Foo(1));

        let second = RcThreadSafety::new(Foo(2));
        let returned = cache.insert_rc::<Foo>(id, second.clone()).expect("previous value expected");
        assert!(RcThreadSafety::ptr_eq(&first, &returned));
        assert_eq!(*returned, Foo(1));

        let got2 = cache.get::<Foo>(&id).expect("replacement must be present");
        assert!(RcThreadSafety::ptr_eq(&second, &got2));
        assert_eq!(*got2, Foo(2));
    }

    #[test]
    fn child_keeps_cache_and_resets_resolved() {
        let mut parent = Cache::new();
        let id = TypeId::of::<Foo>();
        let value = RcThreadSafety::new(Foo(7));
        parent.insert_rc::<Foo>(id, value.clone());

        parent.resolved.push(resolved_of(Bar(1)));
        assert_eq!(parent.resolved.len(), 1);

        let mut child = parent.child();
        parent.insert_rc(id, RcThreadSafety::new(Foo(8)));

        let got = child.get::<Foo>(&id).expect("child should see parent's cached value");
        assert!(RcThreadSafety::ptr_eq(&value, &got));

        child.insert_rc(id, RcThreadSafety::new(Foo(9)));
        assert_eq!(*parent.get::<Foo>(&id).unwrap(), Foo(8));
        assert_eq!(*child.get::<Foo>(&id).unwrap(), Foo(9));

        assert_eq!(child.resolved.len(), 0);
        assert_eq!(parent.resolved.len(), 1);
    }

    #[test]
    fn extend_context_keeps_entries() {
        let mut ctx = Context::new();
        assert!(ctx.insert(Bar(5)).is_none());

        let mut cache = Cache::new();
        let id = TypeId::of::<Bar>();
        assert!(cache.get::<Bar>(&id).is_none());

        cache.extend_context(&ctx);
        ctx.insert(Bar(6));

        let got = cache.get::<Bar>(&id).expect("context entry must be present after extend_context");
        assert_eq!(*got, Bar(5));
    }

    #[test]
    fn interrupted_close_preserves_lifo_order_across_new_resolutions() {
        let mut cache = Cache::new();
        cache.resolved.push(resolved_of(Foo(1)));
        cache.resolved.push(resolved_of(Bar(2)));
        let cache = LocalLock::new(cache);
        let mut closing = ClosingCache::new(&cache, &Context::new());
        assert_eq!(closing.pop().unwrap().type_info, TypeInfo::of::<Bar>());
        cache.write().resolved.push(resolved_of(Bar(3)));
        drop(closing);

        let mut retry = ClosingCache::new(&cache, &Context::new());
        assert_eq!(retry.pop().unwrap().dependency.downcast_ref::<Bar>(), Some(&Bar(3)));
        assert_eq!(retry.pop().unwrap().dependency.downcast_ref::<Foo>(), Some(&Foo(1)));
        assert!(retry.pop().is_none());
    }
}
