use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;

use super::*;

/// `answer` receives the request number, starting at 0, and the number of inputs.
fn client_answering_with(answer: impl Fn(usize, usize) -> String + Send + 'static) -> AiClient {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base_url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for (index, stream) in listener.incoming().enumerate() {
            let mut stream = stream.unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"}") {
                let mut buffer = [0; 1024];
                let read = stream.read(&mut buffer).unwrap();
                request.extend_from_slice(&buffer[..read]);
            }
            let inputs = String::from_utf8(request).unwrap().matches("note").count();
            stream.write_all(answer(index, inputs).as_bytes()).unwrap();
        }
    });
    AiClient {
        kind: ApiKind::OpenAi,
        agent: ureq::Agent::new_with_defaults(),
        base_url,
        model: "example".into(),
        api_key: None,
    }
}

fn response(status: u16, body: &str) -> String {
    format!(
        "HTTP/1.1 {status} Test\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn embeddings(count: usize) -> String {
    let data: Vec<_> = (0..count)
        .map(|index| serde_json::json!({"index": index, "embedding": [0.1, 0.2]}))
        .collect();
    response(200, &serde_json::json!({ "data": data }).to_string())
}

/// Embed `count` notes with a provider that gives `first` to the first request and then works.
fn embed_after(first: String, count: usize) -> Result<Vec<Vec<f32>>> {
    client_answering_with(move |index, inputs| match index {
        0 => first.clone(),
        _ => embeddings(inputs),
    })
    .embed_batch_with_retries(&vec!["note"; count], None, &AtomicBool::new(false))
}

#[test]
fn background_jobs_retry_a_temporary_failure() {
    let cut = "HTTP/1.1 200 Test\r\nTransfer-Encoding: chunked\r\n\r\n40\r\n{\"data\":[";
    for first in [response(429, ""), cut.into()] {
        assert_eq!(embed_after(first, 1).unwrap(), [[0.1, 0.2]]);
    }
}

#[test]
fn background_jobs_do_not_retry_a_permanent_failure() {
    for (first, rejected) in [
        (response(400, ""), true),
        (response(401, ""), false),
        (response(200, "{"), false),
    ] {
        let error = embed_after(first, 1).unwrap_err();
        assert_eq!(error.is::<RejectedInput>(), rejected);
    }
}

#[test]
fn cancelling_stops_a_long_note_between_two_requests() {
    let cancel = Arc::new(AtomicBool::new(false));
    let from_server = Arc::clone(&cancel);
    let client = client_answering_with(move |_, inputs| {
        from_server.store(true, Ordering::Relaxed);
        embeddings(inputs)
    });
    let notes = vec!["note"; MAX_EMBED_BATCH_SIZE + 1];
    assert!(
        client
            .embed_batch_with_retries(&notes, None, &cancel)
            .is_err()
    );
}
