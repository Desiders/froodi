# `froodi`

[![Crates.io][crates-badge]][crates-url]
[![Docs.rs][docs-badge]][docs-url]
[![License][license-badge]][license_apache]
[![Telegram][telegram-badge]][telegram]

Froodi is a lightweight, ergonomic Inversion of Control (IoC) container for Rust that helps manage dependencies with clear scoping and lifecycle management in a simple manner.

📚 [Documentation][docs-url]

### Purpose

`froodi` is for applications where object wiring has become repetitive enough that you want a container,
but you still want lifetimes to stay explicit.

It focuses on a small set of DI problems:

- how to register factories
- how to express object lifetime using scopes
- how to reuse scoped dependencies safely
- how to create transient values when you need a fresh one
- how to clean up resolved dependencies with finalizers
- how to plug the container into framework request handling

### Key features

- **Scopes**. Built-in scopes set where a dependency can be resolved and how long a cached value lives.
- **Thread safety**. Thread safety is enabled by default. You can disable it to use `Rc`-based internals instead of `Arc` and remove `Send` / `Sync` requirements.
- **Finalizers**. Registrations can run cleanup when a scope closes after `get` resolves a value.
- **Sync and async support**. The crate supports both sync and async factories and containers.
- **Reusable registrations**. Syntax fragments and typed registry values compose registrations; erased `Registry` values mark a runtime boundary.
- **Registration checks**. Typed registration links known dependencies at compile time. Closed graphs can also reject cycles and incompatible static scopes when built.
- **Factory diagrams**. Draw the dependencies between factories and see which scope owns each provider.
- **Struct construction**. `#[derive(froodi::Construct)]` wires struct fields as dependencies; `provide::<T>(scope)` registers the type.
- **Auto-registration**. `froodi-auto` can collect providers declared with macros.
- **Framework integrations**. Optional features support `axum`, `dptree`, `telers`, and `ruststream`.

## Quickstart

Add Froodi to your application:

```toml
[dependencies]
froodi = "1.0.0-beta.20"
```

This example registers an API client, a connection, a data access implementation,
and a service:

```rust
use froodi::{
    Construct, Container,
    DefaultScope::{App, Request},
    registry,
};
use std::sync::Arc;

#[derive(Construct)]
struct APIClient;

#[derive(Construct)]
struct Conn;

trait UserDao: Send + Sync {}

#[derive(Construct)]
struct MemoryUserDao {
    conn: Arc<Conn>,
}

impl UserDao for MemoryUserDao {}

#[derive(Construct)]
struct Service {
    #[di(inject)]
    client: Arc<APIClient>,
    #[di(inject_transient)]
    dao: Box<dyn UserDao>,
}

fn main() {
    let registry = registry! {
        provide::<APIClient>(App),
        scope(Request) [
            provide::<Conn>(),
            provide::<MemoryUserDao>(boxed = dyn UserDao),
            provide::<Service>(),
        ]
    };
    let container = Container::new_with_start_scope(registry, Request);

    let _service = container.get_transient::<Service>().unwrap();

    container.close();
}
```

`provide::<T>(scope)` registers a type implementing `Construct`; the derive
supplies that implementation in this example. Inside a scope block, use `provide::<T>()`.
`#[di(inject)]` uses a scoped, shared dependency; `#[di(inject_transient)]`
creates a fresh value. The example starts directly in `Request` to stay small.
In an application, you can start in `App` with `Container::new(registry)` and
enter a request scope when handling a request.

See the runnable [registration example][examples/registration]. The
[fragments example][examples/fragments] splits the same registrations across
modules; the [async example][examples/async_registration] mixes sync and async
factories in one `registry!`.

With the `async` feature, add `#[di(async)]` below `#[derive(Construct)]` to
resolve a struct's fields asynchronously. The registration forms stay the same;
its dependencies can use sync or async factories.

## Concepts

### Dependency

A dependency is simply a value constructed by the container.
Factories can depend on other values, and `froodi` resolves those dependencies recursively.

### Scope

A scope determines where a dependency is accessible. Cached values live until
their owning scope closes; transient values are constructed afresh.

The built-in default scope chain is:

`Runtime -> App -> Session -> Request -> Action -> Step`

`Runtime` and `Session` are optional by default.
That means:

- `Container::new(...)` usually starts from `App`
- `container.enter_build()` usually goes from `App` to `Request`

If you want one of the optional scopes explicitly:

```rust
use froodi::{Container, DefaultScope::{Request, Runtime, Session}, registry};

fn main() {
    let runtime_container = Container::new_with_start_scope(registry! {
        scope(Runtime) [
            provide(|| Ok(())),
        ],
        scope(Session) [
            provide(|| Ok(((), ()))),
        ],
        scope(Request) [
            provide(|| Ok(((), (), ()))),
        ],
    }, Runtime);

    let session_container = runtime_container.clone().enter().with_scope(Session).build().unwrap();
    session_container.close();
    runtime_container.close();
}
```

### Container

The container holds resolved scoped dependencies and is used to access them.

- `get::<T>()` resolves a dependency according to its scope and cache settings
- `get_transient::<T>()` constructs a fresh value instead of using its cache or
  a `Context` value, and does not schedule its finalizer
- `enter_build()` creates the next child scope
- `close()` runs finalizers for resolved dependencies in that scope

If a child container was created by skipping optional parent scopes, closing the child also closes those skipped parents.
For example, a request container created from an app container also closes the skipped `Session` scope.

### Registry

The registry defines how dependencies are constructed.

The main registration forms are:

- `provide(scope, factory)`
- `provide::<T>(scope)` for a type implementing `Construct` (usually with the derive)
- `scope(ScopeName) [ provide(factory), provide::<T>(), ... ]`
- `extend(other_registry)`
- `extend_fragment(client::registrations!(), service::registrations!())` for reusable syntax
- `instance(value)` for values created outside the container

Use `#[froodi::fragment(name)]` at module scope to save a registry template.
Fragments contribute registrations to the final typed graph, so dependencies
can cross fragment boundaries. They can also accept expression arguments.

```rust
use froodi::{Construct, Container, registry};

#[derive(Construct)]
struct APIClient;

#[froodi::fragment(client)]
registry! {
    use froodi::DefaultScope::App;
    use crate::APIClient;

    provide::<APIClient>(App),
}

fn main() {
    let container = Container::new(registry! {
        extend_fragment(client!()),
    });
    let _client = container.get::<APIClient>().unwrap();
    container.close();
}
```

`extend_fragment` includes reusable syntax; `extend` accepts registry values.
Use `.into_registry()` on a final composition when you need an erased `Registry`.
See the [fragments example][examples/fragments] for composition across modules.

### Finalizer

A finalizer is cleanup logic attached to a registration. It runs when the
owning scope closes after a value was resolved through `get`. Transient
resolution does not schedule a finalizer.

```rust
use froodi::{
    Construct, Container,
    DefaultScope::Request,
    registry,
};

#[derive(Construct)]
struct Conn;

fn main() {
    let container = Container::new_with_start_scope(registry! {
        scope(Request) [
            provide::<Conn>(finalizer = |_dep| println!("Conn finalized")),
        ]
    }, Request);

    let _conn = container.get::<Conn>().unwrap();
    container.close();
}
```

### Trait objects

Use `provide::<MemoryUserDao>(boxed = dyn UserDao)` to register a constructed
value as `Box<dyn UserDao>`. Include additional bounds in the type, as in
`boxed = dyn UserDao + Send + Sync`. Use the same boxed type in an injection
field or a `get` request. A custom factory can use
`boxed!(MemoryUserDao { conn }; UserDao)` to return the same trait object.

## Features

Common feature combinations:

```toml
[dependencies]
froodi = { version = "1.0.0-beta.20", features = ["async", "axum"] } # choose the flags you need
froodi-auto = { version = "1", features = ["async"] }
```

Important feature flags:

- `thread_safe` (enabled by default)
- `async`
- `graph` (dependency diagrams and the `froodi` command with `std`)
- `axum`
- `http2-axum`
- `dptree`
- `telers` (requires Rust 1.88 or newer through telers)
- `ruststream` (0.7 or 0.8, requires Rust 1.95 or newer through ruststream)

Disable default features if you want to turn off `thread_safe`.

On a fresh lock file Cargo takes ruststream 0.8 for froodi even when your service names 0.7. Bring both to one version with
`cargo update ruststream@0.8.0 --precise 0.7.7`.

### Registration checks

When a typed registry is consumed, `Inject<T>` and `InjectTransient<T>` link to
providers by type. A missing or ambiguous provider is a compilation error.
Closed typed graphs can also reject cycles when the container constructor is
instantiated during `cargo build` or `cargo test`.

Declare values supplied later through `Context` or an erased registry with
`declare::<T>()`. Use `InjectCustom<T>` when a custom resolver performs its own
lookups. These are runtime boundaries; the typed linker cannot inspect the
values they will supply. Distinct `StaticScope` types allow compile-time checks
for eligible edges in a closed typed graph. `DefaultScope` variants and other
runtime-valued scopes keep runtime checks.

Use `TypedContainer` when you also want unknown `get::<T>()` requests to fail at
compile time. For more detail, see the API documentation for [`registry!`][docs-url].

With the `async` feature, the same `registry!` accepts sync and async factories
together. `async_impl::Container` resolves either kind; `Container` resolves only
sync providers, even when unrelated async providers are registered.
Sync factories can depend only on sync providers; async factories can use either.

Use `.into_registry()` when a first-class `Registry` value is needed. It erases
the typed provider graph, so further composition keeps runtime validation for
relationships that cannot be proven from the final typed syntax. `Registry`
can hold sync, async, or mixed registrations.

## Factory diagrams

Try the [graph example][examples/graph] from the workspace root. Export the
registrations once, then choose a format for the diagram.

```sh
cargo run --quiet -p graph > factories.json
```

For a **static image**, write the diagram as plain [D2](https://d2lang.com/)
source. The D2 CLI lays out the scopes and arrows and renders the image.
Use `factories.svg` instead of `factories.png` for vector output.

```sh
cargo run --quiet -p froodi --features graph -- graph factories.json -f d2 -o factories.d2
d2 factories.d2 factories.png
```

D2 draws each factory once. If arrows cross, try
`d2 --layout elk factories.d2 factories.png` to route them at right angles.
Dense graphs can still have crossings.

For a **searchable HTML diagram**, run the following command and open
`factories.html` in a browser. The page works offline.

```sh
cargo run --quiet -p froodi --features graph -- graph factories.json -f html -o factories.html
```

In HTML, each factory's inputs form a tree so that arrows never cross.
When several factories need the same input, its name appears on each branch.
Follow **↗** to its definition. Long chains and cycles use the same links.
Filter by type to find the branches that use it, then press Enter to jump
to the first matching definition. Select **Full type names** to see the
module paths and generic arguments in the snapshot.

Use `-f mermaid` (the default), `-f d2`, or `-f dot` for diagram source.
Omit the input path to read JSON from stdin and omit `-o` to write the
diagram to stdout.

Each arrow goes **from a factory's output to an input it needs**. Here,
`Service` uses both `Client` and `Database`, which share `Settings`. The
application supplies `RequestId` when it enters the request scope.

```mermaid
flowchart LR
  subgraph s0["external"]
    n0_0["RequestId"]
  end
  subgraph s1["app"]
    n1_0["Client"]
    n1_1["Database (async)"]
    n1_2["Settings"]
  end
  subgraph s2["request"]
    n2_0["Service (async)"]
  end
  n1_0 --> n1_2
  n1_1 --> n1_2
  n2_0 --> n0_0
  n2_0 --> n1_0
  n2_0 --> n1_1
```

To draw **your own factories**, enable the `graph` feature on your Froodi
dependency. Have a small binary or example build your application's
registry and print the snapshot to stdout.

```rust
use froodi::{DefaultScope::App, Inject, registry};

fn main() {
    let registry = registry! {
        provide(App, || Ok(42u32)),
        provide(App, |number: Inject<u32>| Ok(number.0.to_string())),
    };
    let graph = registry.into_registry().graph();
    println!("{}", graph.to_json().unwrap());
}
```

You can also call `container.graph()` on an existing sync, async, or typed
container. This borrows the container and preserves its typed checks.
The snapshot covers all scopes and contains no instance values. Capturing it
doesn't run factories or finalizers. To write the same HTML directly in Rust,
use `std::fs::write("factories.html", container.graph().render_html())?`.
The other formats are available as `graph.render_mermaid()`,
`graph.render_d2()`, and `graph.render_dot()`.

Install the binary from this checkout with `cargo install --path froodi --features graph`.
Then pipe a diagram directly to D2 or Graphviz, or save Mermaid source for a
Markdown code block.

```sh
froodi graph factories.json -f d2 | d2 - factories.png
froodi graph factories.json -f dot | dot -Tsvg -o factories.svg
froodi graph factories.json -o factories.mmd
```

If a factory requests the same provider twice, the diagram shows one arrow.
Inputs declared with `declare::<T>()` that have no registered factory are
marked `external`. HTML shows the scope and execution kind below each type.
Mermaid, D2, and DOT group types by scope and add `(async)` to async factories.
The graph shows the dependencies known to validation, so it cannot trace
lookups inside an `InjectCustom` resolver.

## Examples

- [Registration][examples/registration]. Basic synchronous container setup
- [Graph][examples/graph]. Export sync and async factory dependencies for `froodi graph`
- [Fragments][examples/fragments]. Compose API client, data access, and service registrations across modules
- [Async registration][examples/async_registration]. Sync and async factories in one registry
- [Finalization][examples/finalization]. Scoped cleanup with synchronous finalizers
- [Context][examples/context]. Supply request values through `Context`
- [Axum integration][examples/axum_integration]. Request injection in `axum`
- [Dptree integration][examples/dptree_integration]. Endpoint injection in `dptree`
- [Telers integration][examples/telers_integration]. Handler injection in `telers`
- [RustStream integration][examples/ruststream_integration]. Handler injection in `ruststream`

Browse the full [examples directory][examples].

## Community

- 🇺🇸 🇷🇺 [@froodi_di][telegram]

## Contributing

Contributions are welcome.

## License

[Apache License, Version 2.0][license_apache]

[examples]: https://github.com/Desiders/froodi/tree/master/examples
[examples/registration]: https://github.com/Desiders/froodi/tree/master/examples/registration
[examples/graph]: https://github.com/Desiders/froodi/tree/master/examples/graph
[examples/fragments]: https://github.com/Desiders/froodi/tree/master/examples/fragments
[examples/async_registration]: https://github.com/Desiders/froodi/tree/master/examples/async_registration
[examples/finalization]: https://github.com/Desiders/froodi/tree/master/examples/finalization
[examples/context]: https://github.com/Desiders/froodi/tree/master/examples/context
[examples/axum_integration]: https://github.com/Desiders/froodi/tree/master/examples/axum_integration
[examples/dptree_integration]: https://github.com/Desiders/froodi/tree/master/examples/dptree_integration
[examples/telers_integration]: https://github.com/Desiders/froodi/tree/master/examples/telers_integration
[examples/ruststream_integration]: https://github.com/Desiders/froodi/tree/master/examples/ruststream_integration

[docs-badge]: https://docs.rs/froodi/badge.svg
[docs-url]: https://docs.rs/froodi
[crates-badge]: https://img.shields.io/crates/v/froodi.svg
[crates-url]: https://crates.io/crates/froodi
[license-badge]: https://img.shields.io/github/license/Desiders/froodi
[license_apache]: https://github.com/Desiders/froodi/blob/master/froodi/LICENSE
[telegram-badge]: https://img.shields.io/badge/%F0%9F%92%AC-Telegram-blue
[telegram]: https://t.me/froodi_di
