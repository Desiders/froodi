#[cfg(feature = "graph-html")]
mod html;
mod render;

use super::{Entry, Registry};
use crate::{Container, Dependency, ScopeData, TypeInfo};
use alloc::{
    collections::{BTreeMap, BTreeSet},
    string::{String, ToString as _},
    vec::Vec,
};
use core::any::TypeId;

/// Factory dependencies from a registry or container.
///
/// Each arrow points from a factory's output type to one of its inputs.
/// Scopes and factories are ordered by scope priority and type name. Values
/// supplied at runtime appear in an external group. Lookups performed inside
/// custom resolvers are opaque to the registry.
///
/// Render as [Mermaid](Self::render_mermaid), [D2](Self::render_d2) or
/// [Graphviz DOT](Self::render_dot). Enable `graph-html` for `render_html()`.
///
/// ```
/// use froodi::{registry, Container, DefaultScope::App, Inject};
///
/// let container = Container::new(registry! {
///     provide(App, || Ok(42u32)),
///     provide(App, |number: Inject<u32>| Ok(number.0.to_string())),
/// });
/// println!("{}", container.graph().render_mermaid());
/// ```
pub struct DependencyGraph {
    scopes: Vec<Group>,
}

struct Group {
    name: &'static str,
    nodes: Vec<Node>,
}

struct Node {
    name: String,
    kind: Kind,
    dependencies: Vec<Id>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Sync,
    Async,
    External,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Id {
    scope: usize,
    node: usize,
}

struct Provider<'a> {
    key: &'a TypeInfo,
    kind: Kind,
    dependencies: &'a [Dependency],
}

fn is_container(id: TypeId) -> bool {
    #[cfg(feature = "async")]
    if id == TypeId::of::<crate::async_impl::Container>() {
        return true;
    }
    id == TypeId::of::<Container>()
}

impl Registry {
    /// Captures the same registrations and direct dependencies used by [`Self::validate`].
    ///
    /// Does not run factories or require a valid graph, so cycles can be inspected
    /// before building a container. Unused built-in containers are omitted.
    #[must_use]
    pub fn graph(&self) -> DependencyGraph {
        let inputs: BTreeSet<_> = self
            .entries
            .values()
            .flat_map(Entry::providers)
            .flat_map(|(_, dependencies, _)| dependencies.iter().map(|dep| &dep.type_info))
            .collect();

        let mut groups = BTreeMap::<Option<ScopeData>, Vec<Provider>>::new();
        // A type can have both execution kinds. Only distinct types need qualified labels.
        let mut name_counts = BTreeMap::<String, usize>::new();
        for (key, entry) in &self.entries {
            if is_container(key.id) && !inputs.contains(key) {
                continue;
            }
            *name_counts.entry(key.short_name()).or_default() += 1;
            for (is_async, dependencies, scope) in entry.providers() {
                groups.entry(Some(scope)).or_default().push(Provider {
                    key,
                    kind: if is_async { Kind::Async } else { Kind::Sync },
                    dependencies,
                });
            }
        }
        for key in inputs {
            if !self.entries.contains_key(key) {
                *name_counts.entry(key.short_name()).or_default() += 1;
                groups.entry(None).or_default().push(Provider {
                    key,
                    kind: Kind::External,
                    dependencies: &[],
                });
            }
        }

        // TypeId determines identity, but its order is not stable across builds.
        let mut ids = BTreeMap::new();
        for (scope, providers) in groups.values_mut().enumerate() {
            providers.sort_by_key(|provider| (provider.key.name, provider.kind));
            for (node, provider) in providers.iter().enumerate() {
                ids.insert((provider.key.id, provider.kind == Kind::Async), Id { scope, node });
            }
        }

        let mut scopes = Vec::with_capacity(groups.len());
        for (scope, providers) in groups {
            let mut nodes = Vec::with_capacity(providers.len());
            for provider in providers {
                let kind = provider.kind;
                let is_async = kind == Kind::Async;
                let mut dependencies = Vec::with_capacity(provider.dependencies.len());
                for dep in provider.dependencies {
                    let key = dep.type_info.id;
                    // Async consumers prefer async providers. A sole provider is
                    // still shown for an invalid sync -> async edge before validation.
                    let id = ids.get(&(key, is_async)).unwrap_or_else(|| &ids[&(key, !is_async)]);
                    dependencies.push(*id);
                }
                dependencies.sort_unstable();
                let short = provider.key.short_name();
                let name = if name_counts[&short] > 1 {
                    provider.key.name.to_string()
                } else {
                    short
                };
                nodes.push(Node { name, kind, dependencies });
            }
            scopes.push(Group {
                name: scope.map_or("external", |scope| scope.name),
                nodes,
            });
        }
        DependencyGraph { scopes }
    }
}

impl Container {
    /// Captures the full registry without resolving any dependencies. See [`Registry::graph`].
    #[must_use]
    pub fn graph(&self) -> DependencyGraph {
        self.inner.registry.graph()
    }
}

#[cfg(feature = "async")]
impl crate::async_impl::Container {
    /// Captures the full registry without resolving any dependencies. See [`Registry::graph`].
    #[must_use]
    pub fn graph(&self) -> DependencyGraph {
        self.inner.registry.graph()
    }
}

impl DependencyGraph {
    /// Returns true if there are no factories or external inputs to display.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.scopes.is_empty()
    }
}
