use super::{DependencyGraph, Kind};
use alloc::string::String;
use core::fmt::Write as _;

#[derive(Clone, Copy)]
enum Format {
    Mermaid,
    D2,
    Dot,
}

impl Format {
    // All identifiers are generated. Only quoted labels contain user input.
    fn label(self, text: &str) -> String {
        let mut label = String::new();
        for ch in text.chars() {
            match (self, ch) {
                (Self::Mermaid, '"' | '#' | '%' | '&' | '<' | '>' | '`' | '\\') => {
                    write!(label, "#{};", u32::from(ch)).unwrap();
                }
                (Self::Dot | Self::D2, '"' | '\\') | (Self::D2, '$') => {
                    label.push('\\');
                    label.push(ch);
                }
                _ if ch.is_control() => label.push(' '),
                _ => label.push(ch),
            }
        }
        label
    }
}

impl DependencyGraph {
    /// Renders a Mermaid flowchart suitable for a `mermaid` code block.
    #[must_use]
    pub fn render_mermaid(&self) -> String {
        self.render(Format::Mermaid)
    }

    /// Renders a D2 diagram with one group per scope.
    #[must_use]
    pub fn render_d2(&self) -> String {
        self.render(Format::D2)
    }

    /// Renders a Graphviz DOT digraph with one cluster per scope.
    #[must_use]
    pub fn render_dot(&self) -> String {
        self.render(Format::Dot)
    }

    fn render(&self, format: Format) -> String {
        let mut output = String::from(match format {
            Format::Mermaid => "flowchart LR\n",
            Format::D2 => "direction: right\n",
            Format::Dot => "digraph froodi {\n  rankdir=LR;\n  node [shape=box];\n",
        });
        for (s, scope) in self.scopes.iter().enumerate() {
            let name = format.label(&scope.name);
            match format {
                Format::Mermaid => writeln!(output, "  subgraph s{s}[\"{name}\"]"),
                Format::D2 => writeln!(output, "s{s}: \"{name}\" {{"),
                Format::Dot => writeln!(output, "  subgraph cluster_{s} {{\n    label=\"{name}\";"),
            }
            .unwrap();
            for (n, node) in scope.nodes.iter().enumerate() {
                let mut label = format.label(&node.name);
                if node.kind == Kind::Async {
                    label.push_str(" (async)");
                }
                match format {
                    Format::Mermaid => writeln!(output, "    n{s}_{n}[\"{label}\"]"),
                    Format::D2 => writeln!(output, "  n{n}: \"{label}\""),
                    Format::Dot => writeln!(output, "    n{s}_{n} [label=\"{label}\"];"),
                }
                .unwrap();
            }
            output.push_str(match format {
                Format::Mermaid => "  end\n",
                Format::D2 => "}\n",
                Format::Dot => "  }\n",
            });
        }
        // Declare every node inside its scope before drawing cross-scope edges.
        for (s, scope) in self.scopes.iter().enumerate() {
            for (n, node) in scope.nodes.iter().enumerate() {
                for target in &node.dependencies {
                    let (ts, tn) = (target.scope, target.node);
                    match format {
                        Format::Mermaid => writeln!(output, "  n{s}_{n} --> n{ts}_{tn}"),
                        Format::D2 => writeln!(output, "s{s}.n{n} -> s{ts}.n{tn}"),
                        Format::Dot => writeln!(output, "  n{s}_{n} -> n{ts}_{tn};"),
                    }
                    .unwrap();
                }
            }
        }
        if matches!(format, Format::Dot) {
            output.push_str("}\n");
        }
        output
    }
}
