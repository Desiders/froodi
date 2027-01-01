use froodi::{
    declare, registry,
    utils::thread_safety::RcThreadSafety,
    Container, Context,
    DefaultScope::{App, Request, Session},
    Inject,
};
use std::sync::Mutex;

struct AppValue;
struct SessionValue;
struct Label(&'static str);
struct RequestValue(&'static str);

#[test]
fn sibling_requests_keep_context_and_skipped_parent_cleanup_independent() {
    let events = RcThreadSafety::new(Mutex::new(Vec::new()));
    let (app_events, session_events, request_events) = (events.clone(), events.clone(), events.clone());
    let app = Container::new(registry! {
        provide(App, || Ok(AppValue), finalizer = move |_| app_events.lock().unwrap().push("app")),
        provide(Session, |_: Inject<AppValue>| Ok(SessionValue), finalizer = move |_| session_events.lock().unwrap().push("session")),
        provide(Request, declare::<Label>()),
        provide(Request, |_: Inject<SessionValue>, Inject(label): Inject<Label>| Ok(RequestValue(label.0)),
            finalizer = move |value: RcThreadSafety<RequestValue>| request_events.lock().unwrap().push(value.0)),
    });
    let mut context = Context::new();
    context.insert(Label("left"));
    let left = app.clone().enter().with_context(context).build().unwrap();
    let mut context = Context::new();
    context.insert(Label("right"));
    let right = app.clone().enter().with_context(context).build().unwrap();
    assert_eq!(left.get::<RequestValue>().unwrap().0, "left");
    assert_eq!(right.get::<RequestValue>().unwrap().0, "right");
    left.close();
    assert_eq!(*events.lock().unwrap(), ["left", "session"]);
    assert_eq!(right.get::<RequestValue>().unwrap().0, "right");
    right.close();
    assert_eq!(*events.lock().unwrap(), ["left", "session", "right", "session"]);
    app.close();
    assert_eq!(*events.lock().unwrap(), ["left", "session", "right", "session", "app"]);
}

#[cfg(feature = "async")]
#[tokio::test(flavor = "current_thread")]
async fn async_parent_factories_do_not_retain_request_context_through_sync_dependencies() {
    use froodi::async_impl::Container as AsyncContainer;

    struct Client {
        label: RcThreadSafety<Label>,
    }
    let app = AsyncContainer::new(registry! {
        provide(App, || Ok(Label("app"))),
        provide(App, async |Inject(label): Inject<Label>| Ok(Client { label })),
    });
    let label = RcThreadSafety::new(Label("request"));
    let weak = RcThreadSafety::downgrade(&label);
    let mut context = Context::new();
    context.insert_rc(label);
    let request = app.clone().enter().with_context(context).build().unwrap();
    assert_eq!(request.get::<Label>().await.unwrap().0, "request");
    let transient = request.get_transient::<Client>().await.unwrap();
    assert_eq!(transient.label.0, "app");
    let shared = request.get::<Client>().await.unwrap();
    assert_eq!(shared.label.0, "app");
    request.close().await;
    drop(request);
    assert!(weak.upgrade().is_none());

    let sibling = app.clone().enter_build().unwrap();
    assert!(RcThreadSafety::ptr_eq(&shared, &sibling.get::<Client>().await.unwrap()));
    sibling.close().await;
    app.close().await;
}

#[cfg(feature = "async")]
#[tokio::test(flavor = "current_thread")]
async fn async_sibling_requests_preserve_context_and_skipped_parent_cleanup() {
    use core::{
        future::{poll_fn, Future},
        pin::Pin,
        task::Poll,
    };
    use froodi::async_impl::Container as AsyncContainer;
    use tokio::task::yield_now;

    struct SyncSessionValue;

    let events = RcThreadSafety::new(Mutex::new(Vec::new()));
    let (app_events, session_events, request_events) = (events.clone(), events.clone(), events.clone());
    let sync_session_events = events.clone();
    let app = AsyncContainer::new(registry! {
        provide(App, async || Ok(AppValue), finalizer = move |_| {
            let events = app_events.clone();
            async move { events.lock().unwrap().push("app"); }
        }),
        provide(Session, async |_: Inject<AppValue>| Ok(SessionValue), finalizer = move |_| {
            let events = session_events.clone();
            async move {
                yield_now().await;
                events.lock().unwrap().push("session");
            }
        }),
        provide(Session, || Ok(SyncSessionValue), finalizer = move |_| sync_session_events.lock().unwrap().push("sync session")),
        provide(Request, declare::<Label>()),
        provide(Request, async |_: Inject<SessionValue>, _: Inject<SyncSessionValue>, Inject(label): Inject<Label>| Ok(RequestValue(label.0)),
            finalizer = move |value: RcThreadSafety<RequestValue>| {
                let events = request_events.clone();
                async move {
                    yield_now().await;
                    events.lock().unwrap().push(value.0);
                }
            }),
    });
    let mut context = Context::new();
    context.insert(Label("left"));
    let left = app.clone().enter().with_context(context).build().unwrap();
    let mut context = Context::new();
    context.insert(Label("right"));
    let right = app.clone().enter().with_context(context).build().unwrap();
    assert_eq!(left.get::<RequestValue>().await.unwrap().0, "left");
    assert_eq!(right.get::<RequestValue>().await.unwrap().0, "right");
    let mut closing = left.close();
    poll_fn(|cx| {
        let mut pinned = Pin::new(&mut closing);
        assert!(pinned.as_mut().poll(cx).is_pending());
        assert!(events.lock().unwrap().is_empty());
        assert!(pinned.poll(cx).is_pending());
        assert_eq!(*events.lock().unwrap(), ["left", "sync session"]);
        Poll::Ready(())
    })
    .await;
    closing.await;
    assert_eq!(*events.lock().unwrap(), ["left", "sync session", "session"]);
    assert_eq!(right.get::<RequestValue>().await.unwrap().0, "right");
    right.close().await;
    assert_eq!(
        *events.lock().unwrap(),
        ["left", "sync session", "session", "right", "sync session", "session"]
    );
    app.close().await;
    assert_eq!(
        *events.lock().unwrap(),
        ["left", "sync session", "session", "right", "sync session", "session", "app"]
    );
}
