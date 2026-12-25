//! HTTP client for GPUI, implemented with `ureq` on a fixed background thread pool.
//!
//! Used by GPUI for remote fetches (such as remote images) with a default timeout
//! and environment proxy support (`HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY`).

use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use futures::{AsyncReadExt as _, channel::oneshot, future::BoxFuture};
use gpui_kit::http_client::{
    AsyncBody, HttpClient, RedirectPolicy, Request, RequestTimeout, Response, Url,
    http::{HeaderValue, request::Parts},
};
use ureq::RequestExt as _;

const MAX_RESPONSE_BYTES: u64 = 50 * 1024 * 1024;
const DEFAULT_MAX_REDIRECTS: u32 = 10;
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);
const WORKER_COUNT: usize = 4;

struct HttpJob {
    agent: ureq::Agent,
    parts: Parts,
    body_bytes: Vec<u8>,
    max_redirects: u32,
    timeout: Duration,
    reply: oneshot::Sender<anyhow::Result<Response<AsyncBody>>>,
}

/// An [`HttpClient`] implementation backed by a shared [`ureq::Agent`] and a
/// bounded pool of worker threads.
pub struct UreqHttpClient {
    agent: ureq::Agent,
    proxy: Option<Url>,
    jobs: Mutex<mpsc::Sender<HttpJob>>,
}

impl Default for UreqHttpClient {
    fn default() -> Self {
        Self::new()
    }
}

impl UreqHttpClient {
    /// Creates an HTTP client with environment proxy configuration,
    /// a default request timeout, and a bounded background worker pool.
    #[must_use]
    pub fn new() -> Self {
        let mut config = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(DEFAULT_TIMEOUT));
        if let Some(proxy) = ureq::Proxy::try_from_env() {
            config = config.proxy(Some(proxy));
        }
        let agent = config.build().new_agent();
        let proxy = env_proxy_url();

        let (tx, rx) = mpsc::channel::<HttpJob>();
        let rx = Arc::new(Mutex::new(rx));
        for index in 0..WORKER_COUNT {
            let rx = Arc::clone(&rx);
            let _ = std::thread::Builder::new()
                .name(format!("http-worker-{index}"))
                .spawn(move || run_worker(&rx));
        }

        Self {
            agent,
            proxy,
            jobs: Mutex::new(tx),
        }
    }
}

fn run_worker(rx: &Mutex<mpsc::Receiver<HttpJob>>) {
    loop {
        let Ok(guard) = rx.lock() else {
            break;
        };
        let job = guard.recv();
        drop(guard);
        let Ok(job) = job else {
            break;
        };
        if job.reply.is_canceled() {
            continue;
        }
        let result = run_request(
            &job.agent,
            job.parts,
            job.body_bytes,
            job.max_redirects,
            job.timeout,
        );
        let _ = job.reply.send(result);
    }
}

impl HttpClient for UreqHttpClient {
    fn user_agent(&self) -> Option<&HeaderValue> {
        None
    }

    fn proxy(&self) -> Option<&Url> {
        self.proxy.as_ref()
    }

    fn send(
        &self,
        req: Request<AsyncBody>,
    ) -> BoxFuture<'static, anyhow::Result<Response<AsyncBody>>> {
        let agent = self.agent.clone();
        let sender = self
            .jobs
            .lock()
            .map(|guard| guard.clone())
            .map_err(|_| anyhow::anyhow!("HTTP worker queue lock poisoned"));
        Box::pin(async move {
            let sender = sender?;
            let (parts, mut body) = req.into_parts();
            let mut body_bytes = Vec::new();
            body.read_to_end(&mut body_bytes).await?;

            let redirect_policy = parts
                .extensions
                .get::<RedirectPolicy>()
                .cloned()
                .unwrap_or_default();
            let timeout = parts
                .extensions
                .get::<RequestTimeout>()
                .map_or(DEFAULT_TIMEOUT, |t| t.0);
            let max_redirects = match redirect_policy {
                RedirectPolicy::NoFollow => 0,
                RedirectPolicy::FollowLimit(limit) => limit,
                RedirectPolicy::FollowAll => DEFAULT_MAX_REDIRECTS,
            };

            let (tx, rx) = oneshot::channel();
            sender
                .send(HttpJob {
                    agent,
                    parts,
                    body_bytes,
                    max_redirects,
                    timeout,
                    reply: tx,
                })
                .map_err(|_| anyhow::anyhow!("HTTP worker pool is shut down"))?;

            rx.await
                .map_err(|_| anyhow::anyhow!("HTTP worker thread exited unexpectedly"))?
        })
    }
}

fn env_proxy_url() -> Option<Url> {
    for key in [
        "ALL_PROXY",
        "all_proxy",
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
    ] {
        if let Ok(raw) = std::env::var(key) {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(url) = Url::parse(trimmed) {
                return Some(url);
            }
        }
    }
    None
}

fn run_request(
    agent: &ureq::Agent,
    parts: Parts,
    body_bytes: Vec<u8>,
    max_redirects: u32,
    timeout: Duration,
) -> anyhow::Result<Response<AsyncBody>> {
    let mut response = if body_bytes.is_empty() {
        run_configured(
            ureq::http::Request::from_parts(parts, ()),
            agent,
            max_redirects,
            timeout,
        )?
    } else {
        run_configured(
            ureq::http::Request::from_parts(parts, body_bytes),
            agent,
            max_redirects,
            timeout,
        )?
    };
    let bytes = response
        .body_mut()
        .with_config()
        .limit(MAX_RESPONSE_BYTES)
        .read_to_vec()?;
    let (res_parts, _) = response.into_parts();
    Ok(Response::from_parts(
        res_parts,
        AsyncBody::from_bytes(bytes.into()),
    ))
}

fn run_configured<B: ureq::AsSendBody>(
    request: ureq::http::Request<B>,
    agent: &ureq::Agent,
    max_redirects: u32,
    timeout: Duration,
) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
    request
        .with_agent(agent)
        .configure()
        .http_status_as_error(false)
        .max_redirects(max_redirects)
        .timeout_global(Some(timeout))
        .run()
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead as _, BufReader, Write as _};
    use std::net::TcpListener;
    use std::thread;

    use futures::{AsyncReadExt as _, executor::block_on};
    use gpui_kit::http_client::{AsyncBody, HttpClient as _, StatusCode};

    use super::UreqHttpClient;

    #[test]
    fn get_follows_redirects_and_returns_status_without_error() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            for response in [
                "HTTP/1.1 302 Found\r\nLocation: /asset\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                "HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello",
                "HTTP/1.1 404 Not Found\r\nContent-Length: 7\r\nConnection: close\r\n\r\nmissing",
            ] {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(&stream);
                let mut line = String::new();
                loop {
                    line.clear();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" || line.is_empty() {
                        break;
                    }
                }
                stream.write_all(response.as_bytes()).unwrap();
            }
        });

        let client = UreqHttpClient::new();
        let mut ok =
            block_on(client.get(&format!("http://{addr}/start"), AsyncBody::empty(), true))
                .unwrap();
        assert_eq!(ok.status(), StatusCode::OK);
        let mut ok_body = Vec::new();
        block_on(ok.body_mut().read_to_end(&mut ok_body)).unwrap();
        assert_eq!(ok_body, b"hello");

        let mut not_found =
            block_on(client.get(&format!("http://{addr}/missing"), AsyncBody::empty(), false))
                .unwrap();
        assert_eq!(not_found.status(), StatusCode::NOT_FOUND);
        let mut nf_body = Vec::new();
        block_on(not_found.body_mut().read_to_end(&mut nf_body)).unwrap();
        assert_eq!(nf_body, b"missing");

        server.join().unwrap();
    }
}
