#![cfg(feature = "graph")]

use froodi::{
    declare, instance, registry, Container,
    DefaultScope::{App, Request},
    DependencyGraph, Inject, InjectCustom, InjectTransient, InstantiateErrorKind, Registry, TypedContainer,
};

struct Settings;
struct Metrics;
struct Repository;
struct Handler;
struct RequestId;

fn repository(_: Inject<Settings>, _: InjectCustom<()>, _: InjectTransient<Settings>) -> Result<Repository, InstantiateErrorKind> {
    panic!("drawing the graph must not run this factory")
}

fn handler(_: Inject<RequestId>, _: Inject<Repository>) -> Result<Handler, InstantiateErrorKind> {
    panic!("drawing the graph must not run this factory")
}

fn registrations() -> Registry {
    registry! {
        scope(App) [
            provide(|| Ok(Settings)),
            provide(repository),
            provide(|| Ok(Metrics)),
        ],
        scope(Request) [
            provide(declare::<RequestId>()),
            provide(handler),
        ],
    }
    .into_registry()
}

#[test]
fn renders_direct_edges_once_in_scope_and_name_order() {
    let registry = registrations();
    let graph = registry.graph();
    let expected = r#"flowchart LR
  subgraph s0["external"]
    n0_0["RequestId"]
  end
  subgraph s1["app"]
    n1_0["Metrics"]
    n1_1["Repository"]
    n1_2["Settings"]
  end
  subgraph s2["request"]
    n2_0["Handler"]
  end
  n1_1 --> n1_2
  n2_0 --> n0_0
  n2_0 --> n1_1
"#;
    assert_eq!(graph.render_mermaid(), expected);
    assert_eq!(Container::new(registry).graph().render_mermaid(), expected);
    let restored = DependencyGraph::from_json(&graph.to_json().unwrap()).unwrap();
    assert_eq!(restored.render_mermaid(), expected);
    let d2 = restored.render_d2();
    assert!(d2.contains("s1: \"app\" {\n  n0: \"Metrics\""));
    assert!(d2.ends_with("s1.n1 -> s1.n2\ns2.n0 -> s0.n0\ns2.n0 -> s1.n1\n"));
    let dot = restored.render_dot();
    assert!(dot.contains("subgraph cluster_2 {\n    label=\"request\";"));
    assert!(dot.ends_with("  n1_1 -> n1_2;\n  n2_0 -> n0_0;\n  n2_0 -> n1_1;\n}\n"));
    #[cfg(feature = "graph-html")]
    {
        let html = restored.render_html();
        assert!(html.contains("RequestId</code><small>external"));
        assert!(html.contains("Handler</code><small>request · sync"));
    }
}

#[test]
fn erased_composition_uses_replacements_and_resolves_declared_inputs() {
    let replacements = registry! {
        provide(Request, || Ok(RequestId)),
        provide(App, || Ok(Repository)),
    }
    .into_registry();
    let merged = registry! { extend(registrations(), replacements) }.into_registry();
    let reordered = registry! {
        provide(Request, handler),
        provide(App, || Ok(Repository)),
        provide(Request, || Ok(RequestId)),
        provide(App, || Ok(Metrics)),
        provide(App, || Ok(Settings)),
    }
    .into_registry();
    let graph = merged.graph();
    assert_eq!(graph.to_json().unwrap(), reordered.graph().to_json().unwrap());
    assert!(!graph.render_mermaid().contains("external"));
    assert_eq!(graph.render_mermaid().matches("-->").count(), 2);
}

#[test]
fn diagrams_can_explain_an_invalid_registry_without_changing_validation() {
    let registry = registry! { provide(App, |_: Inject<Handler>| Ok(Handler)) }.into_registry();
    assert!(registry.validate().is_err());
    assert!(registry.graph().render_mermaid().contains("n0_0 --> n0_0"));
    #[cfg(feature = "graph-html")]
    {
        let html = registry.graph().render_html();
        assert!(html.contains("1 factory · 1 dependency"));
        assert_eq!(html.matches("id=\"n0_0\"").count(), 1);
        assert_eq!(html.matches("href=\"#n0_0\"").count(), 1);
    }
    assert!(registry.validate().is_err());
}

#[cfg(feature = "graph-html")]
#[test]
fn html_uses_local_links_when_three_factories_share_three_inputs() {
    let deps = serde_json::json!([{"scope":0,"node":0},{"scope":0,"node":1},{"scope":0,"node":2}]);
    let json = serde_json::json!([{"name":"app","nodes":[
        {"name":"Db","kind":"sync","dependencies":[]},
        {"name":"Cache","kind":"sync","dependencies":[]},
        {"name":"Clock","kind":"sync","dependencies":[]},
        {"name":"A","kind":"async","dependencies":deps},
        {"name":"B","kind":"async","dependencies":deps},
        {"name":"C","kind":"async","dependencies":deps}
    ]}]);
    let graph = DependencyGraph::from_json(&json.to_string()).unwrap();
    let html = graph.render_html();
    assert!(html.contains("6 factories · 9 dependencies"));
    assert_eq!(html.matches("app · sync · 3 uses").count(), 3);
    assert!(!html.contains("<script src="));
    assert!(!html.contains("https://"));
    for node in 0..6 {
        assert_eq!(html.matches(&format!("id=\"n0_{node}\"")).count(), 1);
    }
    for input in 0..3 {
        assert_eq!(html.matches(&format!("href=\"#n0_{input}\"")).count(), 2);
    }
    for name in ["Db", "Cache", "Clock"] {
        assert_eq!(html.matches(&format!("<code>{name}</code>")).count(), 3);
    }
}

#[cfg(feature = "graph-html")]
#[test]
fn html_continues_long_chains_in_order_and_keeps_disconnected_nodes() {
    let mut nodes = vec![serde_json::json!({"name":"Leaf","kind":"sync","dependencies":[]})];
    for i in 1..8 {
        nodes.push(serde_json::json!({
            "name":format!("Node{i}"), "kind":"async", "dependencies":[{"scope":0,"node":i-1}]
        }));
    }
    nodes.push(serde_json::json!({"name":"Other","kind":"sync","dependencies":[]}));
    let graph = serde_json::json!([{"name":"app","nodes":nodes}]);
    let html = DependencyGraph::from_json(&graph.to_string()).unwrap().render_html();
    assert_eq!(html.matches("href=\"#n").count(), 2);
    assert!(html.contains("href=\"#n0_4\""));
    assert!(html.contains("href=\"#n0_1\""));
    assert!(html.find("id=\"n0_4\"").unwrap() < html.find("id=\"n0_1\"").unwrap());
    assert_eq!(html.matches("<code>Leaf</code>").count(), 1);
    assert_eq!(html.matches("<code>Other</code>").count(), 1);
}

#[test]
fn containers_only_appear_when_requested() {
    let empty = registry! {}.into_registry().graph();
    assert!(empty.is_empty());
    assert_eq!(empty.render_mermaid(), "flowchart LR\n");
    assert_eq!(empty.to_json().unwrap(), "[]");

    let container = TypedContainer::new(registry! { provide(App, |_: Inject<Container>| Ok(Handler)) });
    let text = container.graph().render_mermaid();
    assert!(text.contains("n0_0[\"Container\"]"));
    assert!(text.contains("n1_0 --> n0_0"));
}

#[test]
fn snapshots_contain_types_without_instance_values() {
    let container = Container::new(registry! { provide(App, instance(String::from("private setting"))) });
    let json = container.graph().to_json().unwrap();
    assert!(json.contains("String"));
    assert!(!json.contains("private setting"));
    assert_eq!(*container.get::<String>().unwrap(), "private setting");
}

#[test]
fn same_short_name_does_not_merge_distinct_providers() {
    mod local {
        pub struct Client;
    }
    mod remote {
        pub struct Client;
    }
    let container = Container::new(registry! {
        provide(App, || Ok(local::Client)),
        provide(App, || Ok(remote::Client)),
        provide(Request, |_: Inject<remote::Client>, _: Inject<local::Client>| Ok(Handler)),
    });
    let diagram = container.graph().render_mermaid();
    assert!(diagram.contains("local::Client"));
    assert!(diagram.contains("remote::Client"));
    assert!(diagram.ends_with("  n1_0 --> n0_0\n  n1_0 --> n0_1\n"));

    #[cfg(feature = "async")]
    {
        let mixed = registry! {
            provide(App, || Ok(local::Client)),
            provide(App, async || Ok(remote::Client)),
        }
        .into_registry()
        .graph()
        .render_mermaid();
        assert!(mixed.contains("local::Client"));
        assert!(mixed.contains("remote::Client (async)"));
    }
}

#[cfg(feature = "async")]
#[test]
fn mixed_consumers_select_their_own_provider_and_async_can_fall_back_to_sync() {
    use froodi::async_impl;

    let sync = registry! {
        provide(App, || Ok(Repository)),
        provide(App, || Ok(Settings)),
        provide(Request, |_: Inject<Repository>| Ok(Handler)),
    }
    .into_registry();
    let asynchronous = registry! {
        provide(App, async || Ok(Repository)),
        provide(App, declare::<Settings>()),
        provide(Request, async |_: Inject<Repository>, _: Inject<Settings>| Ok(Handler)),
    }
    .into_registry();
    let container = async_impl::Container::new(registry! { extend(sync, asynchronous) });
    let diagram = container.graph().render_mermaid();
    assert!(diagram.contains("n0_0[\"Repository\"]"));
    assert!(diagram.contains("n0_1[\"Repository (async)\"]"));
    assert!(diagram.contains("n0_2[\"Settings\"]"));
    assert!(diagram.contains("n1_0[\"Handler\"]"));
    assert!(diagram.contains("n1_1[\"Handler (async)\"]"));
    assert!(diagram.ends_with("  n1_0 --> n0_0\n  n1_1 --> n0_1\n  n1_1 --> n0_2\n"));

    let typed = async_impl::TypedContainer::new(registry! { provide(App, async || Ok(Settings)) });
    assert!(typed.graph().render_mermaid().contains("Settings (async)"));
}

#[test]
fn labels_are_quoted_as_data_in_all_formats() {
    let json = serde_json::json!([{
        "name": "quoted \"scope\"\n\\",
        "nodes": [{"name": "Vec<&str> # ${x} </pre>", "kind": "sync", "dependencies": []}]
    }]);
    let graph = DependencyGraph::from_json(&json.to_string()).unwrap();
    let mermaid = graph.render_mermaid();
    assert!(mermaid.contains("quoted #34;scope#34; #92;"));
    assert!(mermaid.contains("Vec#60;#38;str#62; #35;"));
    assert!(!mermaid.contains("</pre>"));
    assert!(graph.render_d2().contains(r#"Vec<&str> # \${x}"#));
    assert!(graph.render_dot().contains(r#"quoted \"scope\" \\"#));
    #[cfg(feature = "graph-html")]
    {
        let html = graph.render_html();
        assert!(html.contains("quoted &quot;scope&quot;"));
        assert!(html.contains("Vec&lt;&amp;str&gt; # ${x} &lt;/pre&gt;"));
        assert!(!html.contains("</pre>"));
    }
}

#[cfg(feature = "graph-html")]
#[test]
fn html_cannot_treat_type_or_scope_names_as_markup() {
    let json = serde_json::json!([{
        "name": "</small><img src=x>",
        "nodes": [{"name": "</code><script>alert(1)</script>", "kind": "sync", "dependencies": []}]
    }]);
    let html = DependencyGraph::from_json(&json.to_string()).unwrap().render_html();
    assert!(html.contains("&lt;/small&gt;&lt;img src=x&gt;"));
    assert!(html.contains("&lt;/code&gt;&lt;script&gt;alert(1)&lt;/script&gt;"));
    assert!(!html.contains("<img"));
    assert!(!html.contains("<script>alert"));
}

#[test]
fn rejects_dangling_edges() {
    let mut json: serde_json::Value = serde_json::from_str(&registrations().graph().to_json().unwrap()).unwrap();
    json[2]["nodes"][0]["dependencies"][0]["node"] = 100.into();
    assert!(DependencyGraph::from_json(&json.to_string()).is_err());
}

#[cfg(all(feature = "std", not(miri)))]
mod cli {
    use super::*;
    use std::{
        fs,
        io::Write as _,
        process::{Command, Output, Stdio},
    };

    fn run(args: &[&str], input: &str) -> Output {
        let mut child = Command::new(env!("CARGO_BIN_EXE_froodi"))
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
        child.wait_with_output().unwrap()
    }

    #[test]
    fn reads_from_stdin_and_writes_only_the_diagram_to_stdout() {
        let graph = registrations().graph();
        let json = graph.to_json().unwrap();
        for (args, expected) in [
            (&["graph"][..], graph.render_mermaid()),
            (&["graph", "--format", "d2", "-"], graph.render_d2()),
            (&["graph", "-f", "dot"], graph.render_dot()),
            #[cfg(feature = "graph-html")]
            (&["graph", "--format=html", "-o", "-"], graph.render_html()),
        ] {
            let output = run(args, &json);
            assert!(output.status.success(), "{output:?}");
            assert!(output.stderr.is_empty());
            assert_eq!(output.stdout, expected.as_bytes());
        }
    }

    #[test]
    fn reads_and_writes_files_and_keeps_existing_output_on_invalid_input() {
        let dir = std::env::temp_dir().join(format!("froodi-graph-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let input = dir.join("factories.json");
        let output = dir.join("factories.mmd");
        fs::write(&input, registrations().graph().to_json().unwrap()).unwrap();
        let args = ["graph", input.to_str().unwrap(), "--output", output.to_str().unwrap()];
        let result = run(&args, "");
        assert!(result.status.success(), "{result:?}");
        assert!(result.stdout.is_empty());
        let diagram = fs::read_to_string(&output).unwrap();
        assert_eq!(diagram, registrations().graph().render_mermaid());

        fs::write(&input, "broken").unwrap();
        let result = run(&args, "");
        assert!(!result.status.success());
        assert_eq!(fs::read_to_string(&output).unwrap(), diagram);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn prints_help_and_version_without_reading_a_snapshot() {
        for (args, expected) in [
            (&[][..], "graph"),
            (&["--help"], "graph"),
            (&["graph", "--help"], "froodi graph"),
            (&["help", "graph"], "--format"),
            (&["--version"], env!("CARGO_PKG_VERSION")),
            (&["graph", "-V"], env!("CARGO_PKG_VERSION")),
        ] {
            let result = run(args, "");
            assert!(result.status.success(), "{result:?}");
            assert!(result.stderr.is_empty());
            assert!(String::from_utf8_lossy(&result.stdout).contains(expected), "{result:?}");
        }
    }

    #[test]
    fn distinguishes_invalid_arguments_from_invalid_snapshots() {
        for (args, expected) in [
            (&["graph", "-f", "unknown"][..], "unknown"),
            #[cfg(not(feature = "graph-html"))]
            (&["graph", "-f", "html"], "html"),
            (&["graph", "--output"], "--output"),
            (&["graph", "--bogus"], "--bogus"),
            (&["graph", "one.json", "extra.json"], "extra.json"),
            (&["other"], "other"),
        ] {
            let result = run(args, "");
            assert_eq!(result.status.code(), Some(2), "{result:?}");
            assert!(result.stdout.is_empty());
            assert!(String::from_utf8_lossy(&result.stderr).contains(expected), "{result:?}");
        }

        let invalid = run(&["graph"], "");
        assert_eq!(invalid.status.code(), Some(1));
        assert!(invalid.stdout.is_empty());
        assert!(String::from_utf8_lossy(&invalid.stderr).contains("invalid graph JSON"));
    }

    #[cfg(feature = "graph-html")]
    #[test]
    fn renders_an_empty_html_snapshot() {
        let empty = run(&["graph", "--format", "html"], "[]");
        assert!(empty.status.success());
        let html = String::from_utf8(empty.stdout).unwrap();
        assert!(html.contains("0 factories · 0 dependencies"));
        assert!(html.contains("no factories to display"));
        assert!(!html.contains("id=\"tools\""));
        assert!(!html.contains("<script"));
    }
}
