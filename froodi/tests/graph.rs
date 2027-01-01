#![cfg(feature = "graph")]

use froodi::{
    declare, instance, registry, Container,
    DefaultScope::{App, Request},
    Inject, InjectCustom, InjectTransient, InstantiateErrorKind, Registry, TypedContainer,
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
    let d2 = graph.render_d2();
    assert!(d2.contains("s1: \"app\" {\n  n0: \"Metrics\""));
    assert!(d2.ends_with("s1.n1 -> s1.n2\ns2.n0 -> s0.n0\ns2.n0 -> s1.n1\n"));
    let dot = graph.render_dot();
    assert!(dot.contains("subgraph cluster_2 {\n    label=\"request\";"));
    assert!(dot.ends_with("  n1_1 -> n1_2;\n  n2_0 -> n0_0;\n  n2_0 -> n1_1;\n}\n"));
    #[cfg(feature = "graph-html")]
    {
        let html = graph.render_html();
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
    let diagram = merged.graph().render_mermaid();
    assert_eq!(diagram, reordered.graph().render_mermaid());
    assert!(!diagram.contains("external"));
    assert_eq!(diagram.matches("-->").count(), 2);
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
    struct Consumer<const N: usize>;

    fn consumer<const N: usize>(
        _: Inject<Metrics>,
        _: Inject<Repository>,
        _: Inject<Settings>,
    ) -> Result<Consumer<N>, InstantiateErrorKind> {
        Ok(Consumer)
    }

    let registry = registry! {
        scope(App) [
            provide(|| Ok(Metrics)),
            provide(|| Ok(Repository)),
            provide(|| Ok(Settings)),
        ],
        scope(Request) [
            provide(consumer::<1>),
            provide(consumer::<2>),
            provide(consumer::<3>),
        ],
    };
    let html = registry.into_registry().graph().render_html();
    assert!(html.contains("6 factories · 9 dependencies"));
    assert!(!html.contains("<script src="));
    assert_eq!(html.matches("app · sync · 3 uses").count(), 3);
    for input in 0..3 {
        assert_eq!(html.matches(&format!("id=\"n0_{input}\"")).count(), 1);
        assert_eq!(html.matches(&format!("href=\"#n0_{input}\"")).count(), 2);
    }
}

#[cfg(feature = "graph-html")]
#[test]
fn html_continues_long_chains_in_order_and_keeps_disconnected_nodes() {
    struct Node<const N: usize>;
    struct Other;

    fn next<const FROM: usize, const TO: usize>(_: Inject<Node<FROM>>) -> Result<Node<TO>, InstantiateErrorKind> {
        Ok(Node)
    }

    let registry = registry! {
        scope(App) [
            provide(|| Ok(Node::<0>)),
            provide(next::<0, 1>),
            provide(next::<1, 2>),
            provide(next::<2, 3>),
            provide(next::<3, 4>),
            provide(next::<4, 5>),
            provide(next::<5, 6>),
            provide(next::<6, 7>),
            provide(|| Ok(Other)),
        ],
    };
    let html = registry.into_registry().graph().render_html();
    assert_eq!(html.matches("href=\"#n").count(), 2);
    assert!(html.contains("href=\"#n0_4\""));
    assert!(html.contains("href=\"#n0_1\""));
    assert!(html.find("id=\"n0_4\"").unwrap() < html.find("id=\"n0_1\"").unwrap());
    assert_eq!(html.matches("<code>Node&lt;0&gt;</code>").count(), 1);
    assert_eq!(html.matches("<code>Other</code>").count(), 1);
}

#[test]
fn containers_only_appear_when_requested() {
    let empty = registry! {}.into_registry().graph();
    assert!(empty.is_empty());
    assert_eq!(empty.render_mermaid(), "flowchart LR\n");
    #[cfg(feature = "graph-html")]
    {
        let html = empty.render_html();
        assert!(html.contains("no factories to display"));
        assert!(!html.contains("<script"));
    }

    let container = TypedContainer::new(registry! { provide(App, |_: Inject<Container>| Ok(Handler)) });
    let text = container.graph().render_mermaid();
    assert!(text.contains("n0_0[\"Container\"]"));
    assert!(text.contains("n1_0 --> n0_0"));
}

#[test]
fn diagrams_show_type_names_without_instance_values() {
    let container = Container::new(registry! { provide(App, instance(vec!["private setting"])) });
    let graph = container.graph();
    let mermaid = graph.render_mermaid();
    assert!(mermaid.contains("Vec#60;#38;str#62;"));
    assert!(!mermaid.contains("private setting"));
    #[cfg(feature = "graph-html")]
    assert!(graph.render_html().contains("Vec&lt;&amp;str&gt;"));
}

#[test]
fn custom_scope_names_are_escaped_in_each_format() {
    use froodi::{ScopeData, Scopes, StaticScope};

    #[derive(PartialEq, Eq, PartialOrd, Ord)]
    struct Custom;

    impl StaticScope for Custom {
        const DATA: ScopeData = ScopeData {
            priority: 0,
            name: "\"scope\"\n\\${name}<img>",
            is_skipped_by_default: false,
        };
    }

    impl From<Custom> for ScopeData {
        fn from(_: Custom) -> Self {
            Custom::DATA
        }
    }

    impl Scopes<0> for Custom {
        type Scope = Self;

        fn all() -> (Self, [Self; 0]) {
            (Self, [])
        }
    }

    let graph = registry! { provide(Custom, || Ok(Settings)) }.into_registry().graph();
    assert!(graph.render_mermaid().contains("#34;scope#34; #92;${name}#60;img#62;"));
    assert!(graph.render_d2().contains(r#"\"scope\" \\\${name}<img>"#));
    assert!(graph.render_dot().contains(r#"\"scope\" \\${name}<img>"#));
    #[cfg(feature = "graph-html")]
    assert!(graph.render_html().contains("&quot;scope&quot;\n\\${name}&lt;img&gt;"));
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
