use super::{DependencyGraph, Id, Kind};
use alloc::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    string::String,
    vec::Vec,
};
use core::fmt::Write as _;

// The last column can contain a leaf or a link to the next tree. This also
// bounds recursion for long chains in snapshots read from stdin.
const COLUMNS: usize = 4;

struct Diagram<'a> {
    graph: &'a DependencyGraph,
    consumers: BTreeMap<Id, usize>,
    placed: BTreeSet<Id>,
    pending: VecDeque<Id>,
    html: String,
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
            html: String::new(),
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

        write!(
            diagram.html,
            r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Froodi factory dependencies</title>
<style>{}</style>
</head>
<body>
<header>
<div>
<h1>Factory dependencies</h1>
<p>{factories} {} · {edges} {}</p>
</div>
"#,
            include_str!("html/style.css"),
            if factories == 1 { "factory" } else { "factories" },
            if edges == 1 { "dependency" } else { "dependencies" },
        )
        .unwrap();

        if self.is_empty() {
            diagram
                .html
                .push_str("</header>\n<p>This registry has no factories to display.</p>\n");
        } else {
            diagram.trees();
        }
        diagram.html.push_str("</body>\n</html>\n");
        diagram.html
    }
}

impl Diagram<'_> {
    fn trees(&mut self) {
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

        self.html.push_str(
            r#"<div id="tools" hidden>
<output aria-live="polite"></output>
<label hidden><input type="checkbox"> Full type names</label>
<input type="search" aria-label="Filter by type" placeholder="Filter by type" spellcheck="false">
</div>
</header>
<main>
<ul class="trees">
"#,
        );
        // Start with entry points and follow continuations in order. Any
        // remaining component has no entry point (e.g. a cycle).
        let mut rest = others.into_iter();
        while let Some(id) = self.pending.pop_front().or_else(|| rest.find(|id| !self.placed.contains(id))) {
            self.branch(id, 0);
        }
        self.html.push_str("</ul>\n");
        if !isolated.is_empty() {
            self.html.push_str("<section><h2>Unconnected</h2><ul>\n");
            for id in isolated {
                self.html.push_str("<li>");
                self.label(id, false);
                self.html.push_str("</li>\n");
            }
            self.html.push_str("</ul></section>\n");
        }
        self.html.push_str("</main>\n<script>\n");
        self.html.push_str(include_str!("html/search.js"));
        self.html.push_str("</script>\n");
    }

    fn branch(&mut self, id: Id, depth: usize) {
        let inputs = &self.graph.scopes[id.scope].nodes[id.node].dependencies;
        let uses = self.consumers.get(&id).copied().unwrap_or_default();
        // Reserve a definition on first encounter, even when it will be
        // drawn later. Other consumers and back edges only emit a link.
        let first = self.placed.insert(id);
        let separate = !inputs.is_empty() && (depth == COLUMNS - 1 || uses > 1);
        let link = depth > 0 && (!first || separate);
        if link && first {
            self.pending.push_back(id);
        }

        self.html.push_str("<li>");
        self.label(id, link);
        if !link && !inputs.is_empty() {
            self.html.push_str("<ul>\n");
            for &input in inputs {
                self.branch(input, depth + 1);
            }
            self.html.push_str("</ul>");
        }
        self.html.push_str("</li>\n");
    }

    fn label(&mut self, id: Id, link: bool) {
        let Id { scope, node } = id;
        let group = &self.graph.scopes[scope];
        let provider = &group.nodes[node];
        let html = &mut self.html;
        if link {
            write!(html, r##"<a href="#n{scope}_{node}" title="Go to definition""##).unwrap();
        } else {
            write!(html, r#"<span id="n{scope}_{node}" tabindex="-1""#).unwrap();
        }
        write!(html, r#" class="node s{}"><code>"#, scope % 4).unwrap();
        escape(html, &provider.name);
        html.push_str("</code><small>");
        escape(html, &group.name);
        html.push_str(match provider.kind {
            Kind::Sync => " · sync",
            Kind::Async => " · async",
            Kind::External if group.name == "external" => "",
            Kind::External => " · external",
        });
        if !link {
            if let Some(uses @ 2..) = self.consumers.get(&id) {
                write!(html, " · {uses} uses").unwrap();
            }
        }
        html.push_str(if link { "</small></a>" } else { "</small></span>" });
    }
}

// All user-provided strings go into HTML text nodes, never attributes or script.
fn escape(html: &mut String, text: &str) {
    for ch in text.chars() {
        match ch {
            '&' => html.push_str("&amp;"),
            '<' => html.push_str("&lt;"),
            '>' => html.push_str("&gt;"),
            _ => html.push(ch),
        }
    }
}
