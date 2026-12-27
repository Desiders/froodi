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
use serde::{de::Error as _, Deserialize, Serialize};

/// A snapshot of the factory dependencies known to the registry.
///
/// Each arrow points from a factory's output type to one of its inputs.
/// Scopes and factories are ordered by scope priority and type name. Values
/// supplied at runtime appear in an external group. Lookups performed inside
/// custom resolvers are opaque to the registry.
///
/// Pipe [`Self::to_json`] output into `froodi graph`. Enable `graph-html`
/// for `render_html()` and the CLI's `html` format.
///
/// ```
/// use froodi::{registry, DefaultScope::App, Inject};
///
/// let graph = registry! {
///     provide(App, || Ok(42u32)),
///     provide(App, |number: Inject<u32>| Ok(number.0.to_string())),
/// }.into_registry().graph();
/// assert!(graph.render_mermaid().contains("-->"));
/// ```
pub struct DependencyGraph {
    scopes: Vec<Group>,
}

#[derive(Serialize, Deserialize)]
struct Group {
    name: String,
    nodes: Vec<Node>,
}

#[derive(Serialize, Deserialize)]
struct Node {
    name: String,
    kind: Kind,
    dependencies: Vec<Id>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Sync,
    Async,
    External,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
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
                name: scope.map_or("external", |scope| scope.name).to_string(),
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
        self.scopes.iter().all(|scope| scope.nodes.is_empty())
    }

    /// Exports the graph for the `froodi graph` command. No instance values are included.
    ///
    /// # Errors
    /// Returns any JSON serialization error.
    pub fn to_json(&self) -> serde_json::Result<String> {
        serde_json::to_string(&self.scopes)
    }

    /// Reads a snapshot produced by [`Self::to_json`].
    ///
    /// # Errors
    /// Returns an error on malformed JSON or a reference to a nonexistent node.
    pub fn from_json(json: &str) -> serde_json::Result<Self> {
        let scopes: Vec<Group> = serde_json::from_str(json)?;
        for id in scopes.iter().flat_map(|group| &group.nodes).flat_map(|node| &node.dependencies) {
            if scopes.get(id.scope).and_then(|scope| scope.nodes.get(id.node)).is_none() {
                return Err(serde_json::Error::custom("dependency refers to an unknown factory"));
            }
        }
        Ok(Self { scopes })
    }
}
