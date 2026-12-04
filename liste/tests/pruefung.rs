//! Adressprüfung gegen einen kleinen WebSocket-Server, der wie ein Nivo-City-Server antwortet.
use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::tungstenite::Message;

async fn server(antwort: &'static str) -> String {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    tokio::spawn(async move {
        let (s, _) = l.accept().await.unwrap();
        let mut ws = tokio_tungstenite::accept_async(s).await.unwrap();
        if let Some(Ok(Message::Text(_))) = ws.next().await {
            let _ = ws.send(Message::text(antwort)).await;
        }
        let _ = ws.next().await;
    });
    format!("ws://127.0.0.1:{port}")
}

#[tokio::test]
async fn echter_server_besteht() {
    let a = server(r#"{"typ":"auskunft_antwort","anfrage_id":1,"name":"x"}"#).await;
    npv_liste::pruefung::pruefen(&a, true).await.unwrap();
}

#[tokio::test]
async fn falsche_antwort_faellt_durch() {
    let a = server(r#"{"typ":"fehler"}"#).await;
    assert!(npv_liste::pruefung::pruefen(&a, true).await.is_err());
}

#[tokio::test]
async fn nichts_unter_der_adresse() {
    assert!(npv_liste::pruefung::pruefen("ws://127.0.0.1:1", true).await.is_err());
}
