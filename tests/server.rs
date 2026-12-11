//! End-to-end: HTTP served over executor-kit's io_uring driver, consumed
//! by a raw client on the same executor. Skips where io_uring is unavailable.

use std::sync::{Arc, Mutex};

use exec_core::Executor;
use exec_driver::{Connected, DriverHandle, UringDriver};
use http_kit::request::Limits;
use http_kit::{parse, Request, Response, Router, Status};

fn router() -> Arc<Router> {
    Arc::new(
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
            ),
    )
}

async fn serve(conn: Connected, router: Arc<Router>) {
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

fn response_complete(buf: &[u8]) -> bool {
    let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") else {
        return false;
    };
    let head = std::str::from_utf8(buf.get(..end).unwrap_or_default()).unwrap_or_default();
    let mut content_length = 0usize;
    for line in head.split("\r\n") {
        if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            content_length = v.trim().parse().unwrap_or(0);
        }
    }
    buf.len() >= end + 4 + content_length
}

#[test]
fn serves_http_over_uring() {
    if !UringDriver::available() {
        eprintln!("io_uring unavailable; skipping HTTP server test");
        return;
    }
    let driver = Arc::new(Mutex::new(UringDriver::new(64).expect("ring")));
    let handle = DriverHandle::new(driver.clone());
    let mut ex = Executor::with_driver(handle.driver());
    let spawner = ex.handle();
    let router = router();

    ex.block_on(async move {
        let listener = handle
            .bind("127.0.0.1:0".parse().expect("addr"))
            .expect("bind");
        let addr = listener.local_addr();
        let r = Arc::clone(&router);
        spawner.spawn(async move {
            let conn = listener.accept().await.expect("accept");
            serve(conn, r).await;
        });

        // GET with a path param.
        let client = handle
            .connect(addr)
            .expect("submit")
            .await
            .expect("connect");
        client
            .write_all(b"GET /hello/wyatt HTTP/1.1\r\nHost: t\r\n\r\n")
            .await
            .expect("write");
        let mut resp = Vec::new();
        loop {
            let (res, data) = client.read_owned(vec![0u8; 4096]).await;
            let n = res.expect("read");
            if n == 0 {
                break;
            }
            resp.extend_from_slice(data.get(..n).unwrap_or_default());
            if response_complete(&resp) {
                break;
            }
        }
        let text = String::from_utf8_lossy(&resp).to_string();
        assert!(text.starts_with("HTTP/1.1 200 OK"), "{text}");
        assert!(text.contains("hello wyatt"), "{text}");
        client.close().await.expect("close");
    });
}

#[test]
fn post_body_roundtrips() {
    if !UringDriver::available() {
        return;
    }
    let driver = Arc::new(Mutex::new(UringDriver::new(64).expect("ring")));
    let handle = DriverHandle::new(driver.clone());
    let mut ex = Executor::with_driver(handle.driver());
    let spawner = ex.handle();

    ex.block_on(async move {
        let listener = handle
            .bind("127.0.0.1:0".parse().expect("addr"))
            .expect("bind");
        let addr = listener.local_addr();
        spawner.spawn(async move {
            let conn = listener.accept().await.expect("accept");
            serve(conn, router()).await;
        });

        let client = handle
            .connect(addr)
            .expect("submit")
            .await
            .expect("connect");
        client
            .write_all(b"POST /echo HTTP/1.1\r\nHost: t\r\ncontent-length: 5\r\n\r\nhello")
            .await
            .expect("write");
        let mut resp = Vec::new();
        loop {
            let (res, data) = client.read_owned(vec![0u8; 4096]).await;
            let n = res.expect("read");
            if n == 0 {
                break;
            }
            resp.extend_from_slice(data.get(..n).unwrap_or_default());
            if response_complete(&resp) {
                break;
            }
        }
        let text = String::from_utf8_lossy(&resp).to_string();
        assert!(text.starts_with("HTTP/1.1 200 OK"), "{text}");
        assert!(text.ends_with("hello"), "{text}");
        client.close().await.expect("close");
    });
}
