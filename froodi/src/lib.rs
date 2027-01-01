#![cfg_attr(not(feature = "std"), no_std)]
#![forbid(unsafe_code)]

//! Register functions, closures, or existing values in a [`registry!`], then
//! resolve services from a [`Container`].
//!
//! A factory requests shared dependencies with [`Inject`] and fresh values
//! with [`InjectTransient`]. See [`Instantiator`] for a working example.
//! If a factory just fills in struct fields, you can derive [`Construct`]
//! and register the struct with `provide::<T>(scope)` instead.

extern crate alloc;

mod provide;

#[macro_use]
pub(crate) mod macros;

pub(crate) mod any;
pub(crate) mod cache;
pub(crate) mod config;
pub(crate) mod container;
pub(crate) mod context;
pub(crate) mod dependency;
pub(crate) mod dependency_resolver;
pub(crate) mod errors;
pub(crate) mod finalizer;
pub(crate) mod inject;
pub(crate) mod instantiator;
pub(crate) mod integrations;
pub(crate) mod lock;
pub(crate) mod registry;
pub(crate) mod scope;
pub(crate) mod service;
pub(crate) mod typed_container;

pub mod macros_utils;
pub mod utils;

#[cfg(feature = "async")]
pub mod async_impl;

pub use any::TypeInfo;
pub use config::Config;
pub use container::Container;
pub use context::Context;
pub use dependency::Dependency;
pub use dependency_resolver::DependencyResolver;
pub use errors::{InstantiateErrorKind, InstantiatorResult, ResolveErrorKind, ScopeErrorKind, ScopeWithErrorKind};
pub use finalizer::Finalizer;
pub use froodi_macros::{fragment, Construct};
pub use inject::{Inject, InjectCustom, InjectTransient};
pub use instantiator::{instance, Instantiator};
#[cfg(feature = "async")]
pub use registry::AsyncInstantiatorData;
#[cfg(feature = "graph")]
pub use registry::DependencyGraph;
pub use registry::{declare, InstantiatorData, Registry};
pub use scope::StaticScope;
pub use scope::{DefaultScope, Scope, ScopeData, Scopes};
pub use typed_container::{TypedContainer, TypedContainerExt};

#[cfg(feature = "axum")]
pub use integrations::axum;

#[cfg(feature = "dptree")]
pub use integrations::dptree;

#[cfg(feature = "telers")]
pub use integrations::telers;

#[cfg(feature = "ruststream")]
pub use integrations::ruststream;
