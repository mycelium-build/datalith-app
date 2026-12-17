//! The HTTP client GPUI uses to load remote images, such as `https://` images in notes.
//!
//! GPUI's default client fails every request on native platforms, and GPUI ships no reqwest
//! client of its own, so this adapts reqwest to its `HttpClient` trait.

use std::time::Duration;

use futures::{AsyncReadExt as _, FutureExt as _, TryStreamExt as _, future::BoxFuture};
use gpui_kit::http_client::{
    AsyncBody, HttpClient, RedirectPolicy, Request, Response, Url, http::HeaderValue,
};
use reqwest::redirect;

pub struct ReqwestClient {
    /// reqwest needs a tokio runtime; GPUI's executors are not one.
    runtime: tokio::runtime::Runtime,
    follow: reqwest::Client,
    no_follow: reqwest::Client,
}

impl ReqwestClient {
    pub fn new() -> anyhow::Result<Self> {
        let client = |policy| {
            reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(10))
                .redirect(policy)
                .build()
        };
        Ok(Self {
            runtime: tokio::runtime::Builder::new_multi_thread()
                .worker_threads(1)
                .thread_name("http")
                .enable_all()
                .build()?,
            follow: client(redirect::Policy::default())?,
            no_follow: client(redirect::Policy::none())?,
        })
    }
}

impl HttpClient for ReqwestClient {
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
        let (head, mut body) = req.into_parts();
        // A caller that disables redirects must receive the 3xx itself.
        let client = match head.extensions.get::<RedirectPolicy>() {
            Some(RedirectPolicy::NoFollow) => self.no_follow.clone(),
            _ => self.follow.clone(),
        };
        let runtime = self.runtime.handle().clone();
        async move {
            let mut bytes = Vec::new();
            body.read_to_end(&mut bytes).await?;
            let request = client
                .request(head.method, head.uri.to_string())
                .headers(head.headers)
                .body(bytes);
            let response = runtime.spawn(request.send()).await??;

            let mut builder = Response::builder()
                .status(response.status())
                .version(response.version());
            if let Some(headers) = builder.headers_mut() {
                *headers = response.headers().clone();
            }
            let body = response
                .bytes_stream()
                .map_err(std::io::Error::other)
                .into_async_read();
            Ok(builder.body(AsyncBody::from_reader(body))?)
        }
        .boxed()
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead as _, BufReader, Write as _};
    use std::net::TcpListener;

    use futures::AsyncReadExt as _;
    use gpui_kit::http_client::{AsyncBody, HttpClient as _};

    use super::ReqwestClient;

    /// Serves one canned HTTP response per connection and returns the server's base URL.
    fn serve(responses: Vec<&'static str>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        std::thread::spawn(move || {
            for response in responses {
                let (mut stream, _) = listener.accept().expect("accept");
                let mut reader = BufReader::new(stream.try_clone().expect("clone"));
                let mut line = String::new();
                while reader.read_line(&mut line).is_ok_and(|n| n > 0) && line != "\r\n" {
                    line.clear();
                }
                stream.write_all(response.as_bytes()).expect("write");
            }
        });
        format!("http://{addr}")
    }

    #[test]
    fn get_returns_status_and_body() {
        let base = serve(vec![
            "HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nimage",
        ]);
        let client = ReqwestClient::new().expect("client");
        let mut response = futures::executor::block_on(client.get(
            &format!("{base}/a.png"),
            AsyncBody::empty(),
            true,
        ))
        .expect("response");
        assert_eq!(response.status(), 200);
        let mut body = String::new();
        futures::executor::block_on(response.body_mut().read_to_string(&mut body)).expect("body");
        assert_eq!(body, "image");
    }

    #[test]
    fn redirects_follow_only_when_asked() {
        let redirect = "HTTP/1.1 302 Found\r\nLocation: /b.png\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        let target = "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        let client = ReqwestClient::new().expect("client");

        let base = serve(vec![redirect]);
        let response = futures::executor::block_on(client.get(
            &format!("{base}/a.png"),
            AsyncBody::empty(),
            false,
        ))
        .expect("response");
        assert_eq!(response.status(), 302);

        let base = serve(vec![redirect, target]);
        let response = futures::executor::block_on(client.get(
            &format!("{base}/a.png"),
            AsyncBody::empty(),
            true,
        ))
        .expect("response");
        assert_eq!(response.status(), 200);
    }
}
