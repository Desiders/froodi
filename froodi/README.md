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
- **Reusable registrations**. Combine registries with `extend` or reuse a group of registrations with a fragment.
- **Registration checks**. Typed registration links known dependencies at compile time. Closed graphs can also reject cycles and incompatible static scopes when built.
- **[Factory diagrams](#factory-diagrams)**. See each factory's dependencies and scope.
- **Factories**. Register functions and closures directly, or derive `Construct` to build a struct from its fields.
- **Auto-registration**. `froodi-auto` can collect providers declared with macros.
- **Framework integrations**. Optional features support `axum`, `dptree`, `telers`, and `ruststream`.

## Quickstart

Add Froodi to your application.

```toml
[dependencies]
froodi = "1.0.0-beta.21"
```

### Register functions and closures

Use `registry!` to tell Froodi which factory builds each dependency. Pass a
function like `make_dao` or write a closure inline. Neither needs an attribute.
`InstantiatorResult<T>` is shorthand for `Result<T, InstantiateErrorKind>`.

```rust
use froodi::{
    Container,
    DefaultScope::{App, Request},
    Inject, InjectTransient, InstantiatorResult,
    registry,
};
use std::sync::Arc;

struct APIClient;
struct Conn;

trait UserDao: Send + Sync {}

struct MemoryUserDao {
    conn: Arc<Conn>,
}

impl UserDao for MemoryUserDao {}

struct Service {
    client: Arc<APIClient>,
    dao: Box<dyn UserDao>,
}

fn make_dao(Inject(conn): Inject<Conn>) -> InstantiatorResult<Box<dyn UserDao>> {
    Ok(Box::new(MemoryUserDao { conn }))
}

fn main() {
    let registry = registry! {
        provide(App, || Ok(APIClient)),
        scope(Request) [
            provide(|| Ok(Conn)),
            provide(make_dao),
            provide(|Inject(client), InjectTransient(dao)| Ok(Service { client, dao })),
        ]
    };
    let container = Container::new_with_start_scope(registry, Request);

    let _service = container.get_transient::<Service>().unwrap();

    container.close();
}
```

Each call to `get_transient::<Service>()` builds a new service. `Inject(client)`
shares the application's API client. `InjectTransient(dao)` calls `make_dao`
each time, and `Inject(conn)` shares the connection within the request.

This example starts in `Request`. To handle multiple requests, start in `App`
with `Container::new(registry)` and call `app.clone().enter_build()` for each request.

### Optional field injection with `Construct`

If a factory just fills in fields, you can derive `Construct` on the struct.
For example, replace the `Service` definition above with this one.

```rust
#[derive(froodi::Construct)]
struct Service {
    client: Arc<APIClient>,
    #[di(inject_transient)]
    dao: Box<dyn UserDao>,
}
```

Inside `scope(Request)`, replace the service closure with `provide::<Service>()`.
Keep `make_dao` and the other factories as they are. Fields use `Inject` by
default, so `#[di(inject)]` is optional on `client`.

The [registration example][examples/registration] shows how to derive
`Construct` for all four types.

### Async factories

With the `async` feature, `provide` also accepts an `async fn` or a closure
returning a future. If `make_dao` is async, the service factory must be async too.

```rust
provide(async |Inject(client), InjectTransient(dao)| Ok(Service { client, dao }))
```

For the derived version, add `#[di(async)]` below the derive on `Service`.
Resolve either version with `async_impl::Container` and await `get` or
`get_transient`. The [async example][examples/async_registration] mixes
sync and async providers in the same registry.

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

Use the container to resolve services at the application boundary.
Froodi does not register the container itself. Inject the dependencies each service needs.

- `get::<T>()` resolves a dependency according to its scope and cache settings
- `get_transient::<T>()` constructs a fresh value instead of using its cache or
  a `Context` value, and does not schedule its finalizer
- `enter_build()` creates the next child scope
- `close()` runs finalizers for resolved dependencies in that scope

If a child container was created by skipping optional parent scopes, closing the child also closes those skipped parents.
For example, a request container created from an app container also closes the skipped `Session` scope.

### Registry

| What you have | At the top level | Inside `scope(Request) [ ... ]` |
|---|---|---|
| A function or closure | `provide(Request, make_dao)` | `provide(make_dao)` |
| An existing value | `provide(Request, instance(value))` | `provide(instance(value))` |
| A type deriving `Construct` | `provide::<Service>(Request)` | `provide::<Service>()` |

Use `extend` to combine registries. A factory in one group can use dependencies
from another.

```rust
use froodi::{Container, DefaultScope::App, Inject, registry};
use std::sync::Arc;

struct APIClient;

struct Service {
    client: Arc<APIClient>,
}

fn main() {
    let clients = registry! { provide(App, || Ok(APIClient)) };
    let container = Container::new(registry! {
        extend(clients),
        provide(App, |Inject(client)| Ok(Service { client })),
    });
    let _service = container.get::<Service>().unwrap();
    container.close();
}
```

For a reusable template, move the client registration to module scope.

```rust
#[froodi::fragment(clients)]
registry! {
    provide(App, || Ok(APIClient)),
}
```

Use `extend_fragment(clients!())` in place of `extend(clients)`. See the
[fragments example][examples/fragments] for composition across modules.

### Finalizer

A finalizer is cleanup logic attached to a registration. It runs when the
owning scope closes after a value was resolved through `get`. Transient
resolution does not schedule a finalizer.

```rust
use froodi::{Container, DefaultScope::Request, registry};

struct Conn;

fn main() {
    let container = Container::new_with_start_scope(registry! {
        provide(Request, || Ok(Conn), finalizer = |_| println!("Conn finalized")),
    }, Request);

    let _conn = container.get::<Conn>().unwrap();
    container.close();
}
```

### Trait objects

The return type of `make_dao` tells Rust to convert `Box::new(MemoryUserDao { conn })`
to `Box<dyn UserDao>`. In a closure, `boxed!(MemoryUserDao { conn }; UserDao)`
performs the same conversion. If `MemoryUserDao` derives `Construct`, use
`provide::<MemoryUserDao>(boxed = dyn UserDao)` inside the request scope.
All three forms register `Box<dyn UserDao>`.

## Features

Common feature combinations:

```toml
[dependencies]
froodi = { version = "1.0.0-beta.21", features = ["async", "axum"] } # choose the flags you need
froodi-auto = { version = "1", features = ["async"] }
```

Important feature flags:

- `thread_safe` (enabled by default)
- `async`
- `graph`
- `graph-html`
- `axum`
- `http2-axum`
- `dptree`
- `telers`
- `ruststream`

Disable default features if you want to turn off `thread_safe`.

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

Enable `graph` to draw dependencies without running factories. Arrows point from
each factory to its inputs.

```rust
std::fs::write("factories.d2", container.graph().render_d2())?;
```

Run `d2 factories.d2 factories.png` with [D2](https://d2lang.com/).
Use `render_mermaid()` or `render_dot()` for Mermaid or Graphviz.
`graph-html` includes `graph` and adds `render_html()` for a self-contained page.

## Examples

- [Registration][examples/registration]. Build the quickstart service with `Construct`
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
