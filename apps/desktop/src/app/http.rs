use std::time::Duration;

use futures::{AsyncReadExt as _, channel::oneshot, future::BoxFuture};
use gpui_kit::http_client::{
    AsyncBody, HttpClient, RedirectPolicy, Request, RequestTimeout, Response, Url,
    http::{HeaderValue, request::Parts},
};
use ureq::RequestExt as _;

const MAX_RESPONSE_BYTES: u64 = 50 * 1024 * 1024;
const DEFAULT_MAX_REDIRECTS: u32 = 10;

pub struct UreqHttpClient {
    agent: ureq::Agent,
}

impl UreqHttpClient {
    pub fn new() -> Self {
        let agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .build()
            .new_agent();
        Self { agent }
    }
}

impl HttpClient for UreqHttpClient {
    fn user_agent(&self) -> Option<&HeaderValue> {
        None
    }

    fn proxy(&self) -> Option<&Url> {
        None
    }

    fn send(
        &self,
        req: Request<AsyncBody>,
    ) -> BoxFuture<'static, anyhow::Result<Response<AsyncBody>>> {
        let agent = self.agent.clone();
        Box::pin(async move {
            let (parts, mut body) = req.into_parts();
            let mut body_bytes = Vec::new();
            body.read_to_end(&mut body_bytes).await?;

            let redirect_policy = parts
                .extensions
                .get::<RedirectPolicy>()
                .cloned()
                .unwrap_or_default();
            let timeout = parts.extensions.get::<RequestTimeout>().map(|t| t.0);
            let max_redirects = match redirect_policy {
                RedirectPolicy::NoFollow => 0,
                RedirectPolicy::FollowLimit(limit) => limit,
                RedirectPolicy::FollowAll => DEFAULT_MAX_REDIRECTS,
            };

            let (tx, rx) = oneshot::channel();
            std::thread::spawn(move || {
                let result = run_request(&agent, parts, body_bytes, max_redirects, timeout);
                let _ = tx.send(result);
            });

            rx.await
                .map_err(|_| anyhow::anyhow!("HTTP worker thread exited unexpectedly"))?
        })
    }
}

fn run_request(
    agent: &ureq::Agent,
    parts: Parts,
    body_bytes: Vec<u8>,
    max_redirects: u32,
    timeout: Option<Duration>,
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
    timeout: Option<Duration>,
) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
    let mut configured = request
        .with_agent(agent)
        .configure()
        .http_status_as_error(false)
        .max_redirects(max_redirects);
    if let Some(duration) = timeout {
        configured = configured.timeout_global(Some(duration));
    }
    configured.run()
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
