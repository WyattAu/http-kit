//! Runtime-agnostic router: method + path-pattern dispatch with 404/405
//! distinction. Handlers are plain `Fn(&Request, &PathParams) -> Response`:
//! no executor, no IO, so the router composes with any runtime (exec-core,
//! tokio, or a blocking test harness).

use std::collections::BTreeMap;

use crate::request::Request;
use crate::response::{method_not_allowed, not_found, Response};

/// Captured path parameters (`/items/{id}` -> `id`).
pub type PathParams = BTreeMap<String, String>;

type Handler = Box<dyn Fn(&Request, &PathParams) -> Response + Send + Sync>;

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

    /// Registers `handler` for `method` + `path`. Path segments written
    /// `{name}` capture into [`PathParams`]; everything else matches
    /// exactly. First match wins.
    pub fn route(
        mut self,
        method: &str,
        path: &str,
        handler: impl Fn(&Request, &PathParams) -> Response + Send + Sync + 'static,
    ) -> Self {
        self.routes.push(Route {
            method: method.to_ascii_uppercase(),
            path: path.to_string(),
            handler: Box::new(handler),
        });
        self
    }

    /// Dispatches `request`: the handler on a match, 405 when the path
    /// pattern exists under another method, 404 otherwise.
    #[must_use]
    pub fn dispatch(&self, request: &Request) -> Response {
        let mut path_exists = false;
        for route in &self.routes {
            let Some(params) = match_path(&route.path, &request.path) else {
                continue;
            };
            path_exists = true;
            if route.method == request.method {
                return (route.handler)(request, &params);
            }
        }
        if path_exists {
            method_not_allowed()
        } else {
            not_found()
        }
    }
}

/// Matches `pattern` (with `{name}` captures) against `path`.
fn match_path(pattern: &str, path: &str) -> Option<PathParams> {
    let mut params = PathParams::new();
    let mut pat = pattern.split('/');
    let mut got = path.split('/');
    loop {
        match (pat.next(), got.next()) {
            (None, None) => return Some(params),
            (Some(p), Some(g)) => {
                if let Some(name) = p.strip_prefix('{').and_then(|p| p.strip_suffix('}')) {
                    if g.is_empty() {
                        return None; // `{name}` requires a non-empty segment
                    }
                    params.insert(name.to_string(), g.to_string());
                } else if p != g {
                    return None;
                }
            }
            _ => return None,
        }
    }
}
