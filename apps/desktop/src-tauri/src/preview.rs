use ff_broker::Broker;
use tauri::http::{Request, Response};

pub fn serve(broker: &Broker, request: Request<Vec<u8>>) -> Response<Vec<u8>> {
    let response = Response::builder()
        .header("Cache-Control", "no-store")
        .header("X-Content-Type-Options", "nosniff")
        .header("Content-Security-Policy", "default-src 'none'; sandbox");
    let head = request.method() == "HEAD";
    if !head && request.method() != "GET" {
        return response.status(405).body(vec![]).unwrap();
    }
    let handle = request.uri().path().trim_start_matches('/');
    let requested = request.headers().get("range").and_then(|v| v.to_str().ok());
    let Some(part) = broker.preview(handle, requested, head) else {
        return response.status(404).body(vec![]).unwrap();
    };
    let response = response
        .header("Content-Type", part.mime)
        .header("Accept-Ranges", "bytes");
    let Some((a, b)) = part.range else {
        return response
            .status(416)
            .header("Content-Range", format!("bytes */{}", part.size))
            .body(vec![])
            .unwrap();
    };
    if requested.is_none() && (head || b + 1 == part.size) {
        return response.header("Content-Length", part.size).body(part.data).unwrap();
    }
    response
        .status(206)
        .header("Content-Range", format!("bytes {a}-{b}/{}", part.size))
        .header("Content-Length", b - a + 1)
        .body(part.data)
        .unwrap()
}
