use super::{DependencyGraph, Id, Kind};
use alloc::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    string::String,
    vec::Vec,
};
use maud::{html, Html, DOCTYPE};

const STYLE: Html = Html::from_already_escaped_const(include_str!("html/style.css"));
const SCRIPT: Html = Html::from_already_escaped_const(include_str!("html/search.js"));

// The last column can contain a leaf or a link to the next tree. This also
// bounds recursion for long chains in snapshots read from stdin.
const COLUMNS: usize = 4;

struct Diagram<'a> {
    graph: &'a DependencyGraph,
    consumers: BTreeMap<Id, usize>,
    placed: BTreeSet<Id>,
    pending: VecDeque<Id>,
}

impl DependencyGraph {
    /// Renders a self-contained HTML diagram, with arrows pointing to inputs.
    ///
    /// Shared inputs and long chains use links between trees so that no
    /// connectors have to cross. Each factory's inputs are drawn exactly once.
    #[must_use]
    pub fn render_html(&self) -> String {
        let mut diagram = Diagram {
            graph: self,
            consumers: BTreeMap::new(),
            placed: BTreeSet::new(),
            pending: VecDeque::new(),
        };
        let mut factories = 0;
        let mut edges = 0;
        for node in self.scopes.iter().flat_map(|group| &group.nodes) {
            factories += usize::from(node.kind != Kind::External);
            edges += node.dependencies.len();
            for id in &node.dependencies {
                *diagram.consumers.entry(*id).or_default() += 1;
            }
        }

        let empty = self.is_empty();
        html! {
            (DOCTYPE)
            html lang="en" {
                head {
                    meta charset="utf-8";
                    meta name="viewport" content="width=device-width, initial-scale=1";
                    title { "Froodi factory dependencies" }
                    style { (STYLE) }
                }
                body {
                    header {
                        div {
                            h1 { "Factory dependencies" }
                            p {
                                (factories) (if factories == 1 { " factory" } else { " factories" })
                                " · " (edges) (if edges == 1 { " dependency" } else { " dependencies" })
                            }
                        }
                        @if !empty {
                            div #tools hidden {
                                output aria-live="polite" {}
                                label hidden { input type="checkbox"; " Full type names" }
                                input type="search" aria-label="Filter by type" placeholder="Filter by type" spellcheck="false";
                            }
                        }
                    }
                    @if empty {
                        p { "This registry has no factories to display." }
                    } @else {
                        main { (diagram.trees()) }
                        script { (SCRIPT) }
                    }
                }
            }
        }
        .into_string()
    }
}

impl Diagram<'_> {
    fn trees(&mut self) -> Html {
        let mut isolated = Vec::new();
        let mut others = Vec::new();
        for (scope, group) in self.graph.scopes.iter().enumerate() {
            for (node, provider) in group.nodes.iter().enumerate() {
                let id = Id { scope, node };
                if self.consumers.contains_key(&id) {
                    others.push(id);
                } else if provider.dependencies.is_empty() {
                    isolated.push(id);
                } else {
                    self.pending.push_back(id);
                }
            }
        }

        // Start with entry points and follow continuations in order. Any
        // remaining component has no entry point (e.g. a cycle).
        let mut rest = others.into_iter();
        html! {
            ul.trees {
                @while let Some(id) = self.pending.pop_front().or_else(|| rest.find(|id| !self.placed.contains(id))) {
                    (self.branch(id, 0))
                }
            }
            @if !isolated.is_empty() {
                section {
                    h2 { "Unconnected" }
                    ul {
                        @for id in isolated {
                            (self.branch(id, 0))
                        }
                    }
                }
            }
        }
    }

    fn branch(&mut self, id: Id, depth: usize) -> Html {
        let Id { scope, node } = id;
        let group = &self.graph.scopes[scope];
        let provider = &group.nodes[node];
        let inputs = &provider.dependencies;
        let uses = self.consumers.get(&id).copied().unwrap_or_default();
        // Reserve a definition on first encounter, even when it will be
        // drawn later. Other consumers and back edges only emit a link.
        let first = self.placed.insert(id);
        let separate = !inputs.is_empty() && (depth == COLUMNS - 1 || uses > 1);
        let link = depth > 0 && (!first || separate);
        if link && first {
            self.pending.push_back(id);
        }

        let label = html! {
            code { (provider.name) }
            small {
                (group.name)
                @match provider.kind {
                    Kind::Sync => " · sync",
                    Kind::Async => " · async",
                    Kind::External if group.name == "external" => {},
                    Kind::External => " · external",
                }
                @if !link && uses > 1 {
                    " · " (uses) " uses"
                }
            }
        };
        html! {
            li {
                @if link {
                    a.node.{ "s" (scope % 4) } href={ "#n" (scope) "_" (node) } title="Go to definition" { (label) }
                } @else {
                    span.node.{ "s" (scope % 4) } id={ "n" (scope) "_" (node) } tabindex="-1" { (label) }
                    @if !inputs.is_empty() {
                        ul {
                            @for &input in inputs {
                                (self.branch(input, depth + 1))
                            }
                        }
                    }
                }
            }
        }
    }
}
