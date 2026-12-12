use super::*;
use crate::remote::account_proof::{ProofFrame, ProofOpened};

/// Answers 200 with the `x-request-id` it got as the body.
struct Echo;

#[async_trait::async_trait]
impl NetPort for Echo {
    async fn http_send(&self, request: HttpRequest) -> Result<HttpResponse, TransportError> {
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

    fn ws_open(&self, _id: u64, _url: String) {}
    fn ws_send(&self, _id: u64, _text: String) -> bool {
        false
    }
    fn ws_disconnect(&self, _id: u64) {}
    async fn proof_ws_open(
        &self,
        _url: String,
        _headers: Vec<Header>,
        _timeout_ms: u32,
    ) -> Result<ProofOpened, TransportError> {
        Err(TransportError::Other {
            reason: "unused".into(),
        })
    }
    async fn proof_ws_send(&self, _id: u64, _frame: ProofFrame) -> Result<(), TransportError> {
        Err(TransportError::Other {
            reason: "unused".into(),
        })
    }
    async fn proof_ws_receive(&self, _id: u64) -> Result<Option<ProofFrame>, TransportError> {
        Ok(None)
    }
    fn proof_ws_shutdown(&self, _id: u64) {}
}

#[tokio::test]
async fn each_flow_sends_its_own_request_id() {
    let transport = NetTransport(Arc::new(Echo));
    let hop = || Hop {
        method: "GET".into(),
        url: "https://example.invalid/".into(),
        headers: Vec::new(),
        body: Vec::new(),
        timeout: std::time::Duration::from_secs(1),
        connect_timeout: std::time::Duration::from_secs(1),
        download_to: None,
        retry: true,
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
