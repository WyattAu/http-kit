//! Runtime-agnostic router: method + exact path dispatch with 404/405
//! distinction. Handlers are plain `Fn(&Request) -> Response` — no
//! executor, no IO, so the router composes with any runtime (exec-core,
//! tokio, or a blocking test harness).

use crate::request::Request;
use crate::response::{method_not_allowed, not_found, Response, Status};

type Handler = Box<dyn Fn(&Request) -> Response + Send + Sync>;

struct Route {
    method: String,
    path: String,
    handler: Handler,
}

/// Method + exact-path router.
#[derive(Default)]
pub struct Router {
    routes: Vec<Route>,
}

impl std::fmt::Debug for Router {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Router")
            .field("routes", &self.routes.len())
            .finish()
    }
}

impl Router {
    /// An empty router.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers `handler` for `method` + exact `path` (later
    /// registrations of the same pair do not replace earlier ones; the
    /// first match wins).
    pub fn route(
        mut self,
        method: &str,
        path: &str,
        handler: impl Fn(&Request) -> Response + Send + Sync + 'static,
    ) -> Self {
        self.routes.push(Route {
            method: method.to_ascii_uppercase(),
            path: path.to_string(),
            handler: Box::new(handler),
        });
        self
    }

    /// Dispatches `request`: the handler on a match, 405 when the path
    /// exists under another method, 404 otherwise.
    #[must_use]
    pub fn dispatch(&self, request: &Request) -> Response {
        let path_exists = self.routes.iter().any(|r| r.path == request.path);
        for route in &self.routes {
            if route.path == request.path && route.method == request.method {
                return (route.handler)(request);
            }
        }
        if path_exists {
            method_not_allowed()
        } else {
            not_found()
        }
    }
}

/// Escape hatch for handlers registered before a router exists.
#[must_use]
pub fn status_response(status: Status) -> Response {
    Response::new(status)
}
