use super::*;

/// Answers 200 with the `x-request-id` it got as the body.
struct Echo;

#[async_trait::async_trait]
impl HttpTransport for Echo {
    async fn send(&self, request: HttpRequest) -> Result<HttpResponse, TransportError> {
        vtop_client::sync::sleep(std::time::Duration::from_millis(5)).await;
        let id = request.headers.iter().find(|h| h.name == "x-request-id");
        Ok(HttpResponse {
            status: 200,
            headers: Vec::new(),
            url: request.url,
            body: id.map_or_default(|h| h.value.clone().into_bytes()),
            saved_size: None,
        })
    }
}

#[tokio::test]
async fn each_flow_sends_its_own_request_id() {
    let transport = Foreign(Arc::new(Echo));
    let hop = || Hop {
        method: "GET".into(),
        url: "https://example.invalid/".into(),
        headers: Vec::new(),
        body: Vec::new(),
        timeout: std::time::Duration::from_secs(1),
        connect_timeout: std::time::Duration::from_secs(1),
        download_to: None,
    };
    let sent = |flow: &'static str| {
        with_flow(flow.into(), async {
            let first = transport.send(hop()).await.unwrap().bytes().await.unwrap();
            let again = transport.send(hop()).await.unwrap().bytes().await.unwrap();
            (first, again)
        })
    };
    let (a, b) = tokio::join!(sent("a"), sent("b"));
    assert_eq!(a, (b"a".to_vec(), b"a".to_vec()));
    assert_eq!(b, (b"b".to_vec(), b"b".to_vec()));
    let outside = transport.send(hop()).await.unwrap().bytes().await.unwrap();
    assert!(outside.is_empty());
}
