//! Minimal HTTP server: executor-kit (io_uring) + http-kit protocol core.
//!
//! Run: cargo run --example server
//! Then: curl http://127.0.0.1:8080/hello/wyatt

use std::sync::{Arc, Mutex};

use exec_core::Executor;
use exec_driver::{DriverHandle, UringDriver};
use http_kit::request::Limits;
use http_kit::{parse, Request, Response, Router, Status};

fn router() -> Router {
    Router::new()
        .route(
            "GET",
            "/hello/{name}",
            |_req: &Request, p: &http_kit::router::PathParams| {
                let name = p.get("name").map(String::as_str).unwrap_or("?");
                Response::text(Status::Ok, format!("hello {name}"))
            },
        )
        .route(
            "POST",
            "/echo",
            |req: &Request, _p: &http_kit::router::PathParams| {
                Response::new(Status::Ok).body(req.body.clone())
            },
        )
}

fn main() {
    if !UringDriver::available() {
        eprintln!("io_uring unavailable on this kernel");
        return;
    }
    let driver = Arc::new(Mutex::new(UringDriver::new(256).expect("ring")));
    let handle = DriverHandle::new(driver.clone());
    let mut ex = Executor::with_driver(handle.driver());
    let spawner = ex.handle();
    let router = Arc::new(router());

    ex.block_on(async move {
        let listener = handle
            .bind("127.0.0.1:8080".parse().expect("addr"))
            .expect("bind");
        println!("listening on http://{}", listener.local_addr());
        loop {
            let conn = listener.accept().await.expect("accept");
            let router = Arc::clone(&router);
            spawner.spawn(serve(conn, router));
        }
    });
}

async fn serve(conn: exec_driver::Connected, router: Arc<Router>) {
    let mut buf: Vec<u8> = Vec::new();
    loop {
        let (res, data) = conn.read_owned(vec![0u8; 4096]).await;
        let n = match res {
            Ok(n) => n,
            Err(_) => return,
        };
        if n == 0 {
            return;
        }
        buf.extend_from_slice(data.get(..n).unwrap_or_default());
        while let Ok(Some((req, consumed))) = parse(&buf, Limits::default()) {
            buf.drain(..consumed);
            let resp = router.dispatch(&req);
            let keep = resp.keep_alive;
            if conn.write_all(&resp.to_bytes()).await.is_err() {
                return;
            }
            if !keep {
                let _ = conn.close().await;
                return;
            }
        }
    }
}
