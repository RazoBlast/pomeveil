use super::*;
use axum::{
    Json, Router,
    body::Body,
    extract::{DefaultBodyLimit, Path, Request, State},
    http::{HeaderMap, StatusCode as Status, header},
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    routing::{get, post, put},
};
use http_body_util::BodyExt;
use hyper_util::{
    rt::{TokioIo, TokioTimer},
    service::TowerToHyperService,
};
use serde_json::{Value, json};
use std::net::{Ipv4Addr, TcpListener};
use tokio::{io::AsyncWriteExt, sync::Semaphore, time::timeout};
use tokio_rustls::{
    TlsAcceptor,
    rustls::{ServerConfig, pki_types::PrivatePkcs8KeyDer},
};

#[derive(Clone)]
struct Api {
    expires: Instant,
    board: Shared,
    invite: String,
    key: String,
    code: String,
    upload: Arc<Semaphore>,
    mic: Option<mic::Feed>,
}

pub(super) fn start(ip: Ipv4Addr) -> Result<Session, Box<dyn std::error::Error>> {
    start_mode(ip, None)
}

pub(super) fn start_mode(
    ip: Ipv4Addr,
    mic: Option<mic::Feed>,
) -> Result<Session, Box<dyn std::error::Error>> {
    let ttl = if mic.is_some() {
        Duration::from_secs(55 * 60)
    } else {
        TTL
    };
    let listener = TcpListener::bind((ip, 0))?;
    listener.set_nonblocking(true)?;
    let address = listener.local_addr()?;
    use tokio_rustls::rustls::pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject};
    let mut files = (
        std::env::var_os("POMEVEIL_MIC_CERT"),
        std::env::var_os("POMEVEIL_MIC_KEY"),
    );
    if mic.is_some() && files == (None, None) && ip.is_private() {
        let base = crate::path("mic-tls");
        if base.try_exists()? {
            let dir = base.join(ip.to_string());
            if !dir.is_dir() {
                return Err(
                    "Wi-Fi address changed. Prepare a new microphone certificate for this address."
                        .into(),
                );
            }
            files = (
                Some(dir.join("server.pem").into_os_string()),
                Some(dir.join("key.pem").into_os_string()),
            );
        }
    }
    let (certs, key) = match files {
        (Some(cert), Some(key)) if mic.is_some() => {
            let chain = CertificateDer::pem_file_iter(cert)?.collect::<Result<Vec<_>, _>>()?;
            if chain.is_empty() {
                return Err("Empty microphone certificate chain".into());
            }
            (chain, PrivateKeyDer::from_pem_file(key)?)
        }
        (Some(_), None) | (None, Some(_)) if mic.is_some() => {
            return Err("Set both POMEVEIL_MIC_CERT and POMEVEIL_MIC_KEY".into());
        }
        _ => {
            let key_pair = rcgen::KeyPair::generate()?;
            let mut params = rcgen::CertificateParams::new(vec![ip.to_string()])?;
            params
                .distinguished_name
                .push(rcgen::DnType::CommonName, "Pomeveil");
            let now = time::OffsetDateTime::now_utc();
            params.not_before = now - time::Duration::minutes(10);
            params.not_after = now + time::Duration::hours(1);
            params.extended_key_usages = vec![rcgen::ExtendedKeyUsagePurpose::ServerAuth];
            let cert = params.self_signed(&key_pair)?.der().clone();
            (
                vec![cert],
                PrivatePkcs8KeyDer::from(key_pair.serialize_der()).into(),
            )
        }
    };
    let digest = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, certs[0].as_ref());
    let fingerprint = hex(digest.as_ref());
    #[cfg(test)]
    let certificate = certs[0].to_vec();
    let tls = ServerConfig::builder_with_provider(Arc::new(
        tokio_rustls::rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_safe_default_protocol_versions()?
    .with_no_client_auth()
    .with_single_cert(certs, key)?;
    let acceptor = TlsAcceptor::from(Arc::new(tls));
    let api = Api {
        mic,
        expires: Instant::now() + ttl,
        board: Shared::default(),
        invite: random_key()?,
        key: random_key()?,
        code: format!(
            "{:06}",
            u32::from_str_radix(&random_key()?[..8], 16)? % 1_000_000
        ),
        upload: Arc::new(Semaphore::new(1)),
    };
    let (tx, mut rx) = oneshot::channel();
    let mut session = Session {
        url: format!("https://{address}/#{}", api.invite),
        fingerprint,
        #[cfg(test)]
        certificate,
        code: api.code.clone(),
        board: api.board.clone(),
        expires: api.expires,
        shutdown: Some(tx),
        worker: None,
    };
    let router = routes(api);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    session.worker = Some(
        std::thread::Builder::new()
            .name("pomeveil-share".into())
            .spawn(move || {
                runtime.block_on(async move {
                    let Ok(listener) = tokio::net::TcpListener::from_std(listener) else {
                        return;
                    };
                    let permits = Arc::new(Semaphore::new(16));
                    let expiry = tokio::time::sleep(ttl);
                    tokio::pin!(expiry);
                    loop {
                        let conn = tokio::select! {
                            _ = &mut rx => break,
                            _ = &mut expiry => break,
                            conn = listener.accept() => conn,
                        };
                        let Ok((socket, _)) = conn else { break };
                        let Ok(slot) = permits.clone().try_acquire_owned() else {
                            continue;
                        };
                        let _ = socket.set_nodelay(true);
                        let tls = acceptor.clone();
                        let service = TowerToHyperService::new(router.clone());
                        tokio::spawn(async move {
                            let _slot = slot;
                            let Ok(Ok(stream)) =
                                timeout(Duration::from_secs(6), tls.accept(socket)).await
                            else {
                                return;
                            };
                            let _ = idle::serve(stream, Duration::from_secs(60), |stream| {
                                hyper::server::conn::http1::Builder::new()
                                    .timer(TokioTimer::new())
                                    .header_read_timeout(Duration::from_secs(15))
                                    .serve_connection(TokioIo::new(stream), service)
                            })
                            .await;
                        });
                    }
                });
                runtime.shutdown_timeout(Duration::from_millis(200));
            })?,
    );
    Ok(session)
}

fn routes(api: Api) -> Router {
    let router = if api.mic.is_some() {
        Router::new()
            .route(
                "/",
                get(|| async { Html(include_str!("../../assets/mic.html")) }),
            )
            .route(
                "/capture.js",
                get(|| async {
                    (
                        [(header::CONTENT_TYPE, "application/javascript")],
                        include_str!("../../assets/capture.js"),
                    )
                }),
            )
            .route("/audio/{seq}", post(audio))
            .layer(DefaultBodyLimit::max(mic::FRAME))
    } else {
        Router::new()
            .route(
                "/",
                get(|| async { Html(include_str!("../../assets/phone.html")) }),
            )
            .route("/tabs", post(tabs))
            .route("/clip", post(clip))
            .route("/upload/{name}", put(upload))
            .route("/download/{id}", get(download))
            .layer(DefaultBodyLimit::max(MAX_TEXT))
    };
    router
        .route("/pair", post(pair))
        .route("/state", get(state))
        .layer(middleware::from_fn_with_state(api.mic.is_some(), protect))
        .with_state(api)
}

async fn protect(State(mic_page): State<bool>, req: Request, next: Next) -> Response {
    let mut resp = next.run(req).await;
    let headers = resp.headers_mut();
    headers.insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    headers.insert("referrer-policy", "no-referrer".parse().unwrap());
    headers.insert("x-content-type-options", "nosniff".parse().unwrap());
    let scripts = if mic_page {
        "'self' 'unsafe-inline'"
    } else {
        "'unsafe-inline'"
    };
    headers.insert("content-security-policy", format!("default-src 'none'; connect-src 'self'; script-src {scripts}; style-src 'unsafe-inline'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'").parse().unwrap());
    resp
}
fn auth(headers: &HeaderMap, key: &str) -> Result<(), Status> {
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "));
    if token == Some(key) {
        Ok(())
    } else {
        Err(Status::UNAUTHORIZED)
    }
}
impl Api {
    fn authorize(&self, headers: &HeaderMap) -> Result<(), Status> {
        auth(headers, &self.key)?;
        if !self.board.lock().unwrap().approved {
            return Err(Status::FORBIDDEN);
        }
        Ok(())
    }
}
// A zero-length frame is an ordered stop. Delayed requests cannot revive a stopped stream.
async fn audio(
    State(api): State<Api>,
    Path(seq): Path<u64>,
    headers: HeaderMap,
    frame: axum::body::Bytes,
) -> Result<Status, Status> {
    api.authorize(&headers)?;
    if Instant::now() >= api.expires {
        return Err(Status::GONE);
    }
    if !frame.is_empty() && frame.len() != mic::FRAME {
        return Err(Status::BAD_REQUEST);
    }
    let feed = api.mic.ok_or(Status::NOT_FOUND)?;
    if !feed.push(seq, &frame) {
        return Err(Status::CONFLICT);
    }
    Ok(Status::NO_CONTENT)
}
async fn pair(State(api): State<Api>, headers: HeaderMap) -> Result<Json<Value>, Status> {
    auth(&headers, &api.invite)?;
    let mut b = api.board.lock().unwrap();
    if b.claimed {
        return Err(Status::CONFLICT);
    }
    b.claimed = true;
    Ok(Json(
        json!({"key":api.key,"code":api.code,"remaining":api.expires.saturating_duration_since(Instant::now()).as_secs()}),
    ))
}
async fn state(State(api): State<Api>, headers: HeaderMap) -> Result<Json<Value>, Status> {
    auth(&headers, &api.key)?;
    let b = api.board.lock().unwrap();
    if !b.approved {
        return Ok(Json(json!({"pending":true,"code":api.code})));
    }
    if api.mic.is_some() {
        return Ok(Json(json!({"ready":true})));
    }
    let out = &b.outgoing;
    let files: Vec<_> = out
        .files
        .iter()
        .map(|f| json!({"id":f.id,"name":f.name,"size":f.size}))
        .collect();
    Ok(Json(json!({"tabs":out.tabs,"text":out.text,"files":files})))
}
async fn clip(State(api): State<Api>, headers: HeaderMap, text: String) -> Result<Status, Status> {
    api.authorize(&headers)?;
    if text.is_empty() || text.contains('\0') {
        return Err(Status::BAD_REQUEST);
    }
    let mut b = api.board.lock().unwrap();
    b.incoming.text = text;
    b.revision += 1;
    Ok(Status::NO_CONTENT)
}
async fn tabs(
    State(api): State<Api>,
    headers: HeaderMap,
    Json(values): Json<Vec<String>>,
) -> Result<Status, Status> {
    api.authorize(&headers)?;
    if values.is_empty() || values.len() > MAX_LINKS || !values.iter().all(|s| web_address(s)) {
        return Err(Status::BAD_REQUEST);
    }
    let mut b = api.board.lock().unwrap();
    b.incoming.add_tabs(values);
    b.revision += 1;
    Ok(Status::NO_CONTENT)
}

async fn upload(
    State(api): State<Api>,
    Path(name): Path<String>,
    headers: HeaderMap,
    mut body: Body,
) -> Result<Status, Status> {
    api.authorize(&headers)?;
    if !valid_filename(&name) {
        return Err(Status::BAD_REQUEST);
    }
    let _permit = api
        .upload
        .try_acquire()
        .map_err(|_| Status::TOO_MANY_REQUESTS)?;
    let remaining = {
        let b = api.board.lock().unwrap();
        if b.incoming.files.len() >= MAX_FILES {
            return Err(Status::PAYLOAD_TOO_LARGE);
        }
        FILE_LIMIT - b.incoming.files.iter().map(|f| f.size).sum::<u64>()
    };
    let failure = Status::INSUFFICIENT_STORAGE;
    let file = NamedTempFile::new().map_err(|_| failure)?;
    let mut temp = tokio::fs::File::from_std(file.reopen().map_err(|_| failure)?);
    let total = headers
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok()?.parse().ok());
    let mut progress = crate::island::Progress::start("Receiving from Safari", total);
    let mut size = 0;
    while let Some(frame) = body.frame().await {
        if let Ok(chunk) = frame.map_err(|_| Status::BAD_REQUEST)?.into_data() {
            size += chunk.len() as u64;
            if size > remaining {
                return Err(Status::PAYLOAD_TOO_LARGE);
            }
            temp.write_all(&chunk).await.map_err(|_| failure)?;
            progress.add(chunk.len() as u64);
        }
    }
    temp.flush().await.map_err(|_| failure)?;
    let mut b = api.board.lock().unwrap();
    b.incoming.files.push(Transfer {
        id: random_key().map_err(|_| failure)?,
        name,
        size,
        data: Arc::new(file),
    });
    b.revision += 1;
    progress.finish();
    Ok(Status::CREATED)
}

async fn download(State(api): State<Api>, Path(id): Path<String>) -> Result<Response, Status> {
    let f = {
        let b = api.board.lock().unwrap();
        if !b.approved {
            return Err(Status::FORBIDDEN);
        }
        b.outgoing
            .files
            .iter()
            .find(|f| f.id == id)
            .cloned()
            .ok_or(Status::NOT_FOUND)?
    };
    let file = f.data.reopen().map_err(|_| Status::NOT_FOUND)?;
    let stream = tokio_util::io::ReaderStream::new(tokio::fs::File::from_std(file));
    let name: String = url::form_urlencoded::byte_serialize(f.name.as_bytes()).collect();
    let mut progress = crate::island::Progress::start("Sending to Safari", Some(f.size));
    let mut sent = 0;
    if f.size == 0 {
        progress.finish();
    }
    let body = Body::new(Body::from_stream(stream).map_frame(move |frame| {
        if let Some(bytes) = frame.data_ref() {
            let len = bytes.len() as u64;
            sent += len;
            progress.add(len);
            if sent == f.size {
                progress.finish();
            }
        }
        frame
    }));
    let disposition = format!("attachment; filename*=UTF-8''{}", name.replace('+', "%20"));
    Ok((
        [
            (header::CONTENT_TYPE, "application/octet-stream".into()),
            (header::CONTENT_DISPOSITION, disposition),
            (header::CONTENT_LENGTH, f.size.to_string()),
        ],
        body,
    )
        .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tower::ServiceExt;
    fn example() -> Api {
        Api {
            mic: None,
            board: Shared::default(),
            invite: "invitation".into(),
            key: "phone".into(),
            code: "123456".into(),
            upload: Arc::new(Semaphore::new(1)),
            expires: Instant::now() + TTL,
        }
    }
    async fn request(
        api: &Api,
        method: &str,
        path: &str,
        key: &str,
        value: impl Into<Body>,
    ) -> (Status, Vec<u8>) {
        let req = Request::builder()
            .uri(path)
            .method(method)
            .header(header::AUTHORIZATION, format!("Bearer {key}"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(value.into())
            .unwrap();
        let response = routes(api.clone()).oneshot(req).await.unwrap();
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        (
            response.status(),
            response
                .into_body()
                .collect()
                .await
                .unwrap()
                .to_bytes()
                .to_vec(),
        )
    }
    #[test]
    #[ignore = "requires Node.js and a loopback socket, uses simulated audio"]
    fn phone_page_loopback() {
        use std::process::{Command, Stdio};
        let feed = mic::Feed::default();
        let session = start_mode(Ipv4Addr::LOCALHOST, Some(feed.clone())).unwrap();
        let reader = feed
            .command()
            .unwrap()
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        session.board.lock().unwrap().approved = true;
        let result = Command::new("timeout")
            .args(["15", "node", "tests/aria_mic.mjs"])
            .env("TEST_URL", &session.url)
            .env("TEST_CERT", hex(&session.certificate))
            .env("TEST_CODE", &session.code)
            .status()
            .unwrap();
        assert!(result.success());
        assert!(session.board.lock().unwrap().claimed);
        assert!(feed.signal().is_none());
        drop(session);
        drop(feed);
        assert_eq!(
            reader.wait_with_output().unwrap().stdout,
            [0, 64].repeat(640)
        );
    }

    #[tokio::test]
    async fn microphone_is_isolated_and_approval_gated() {
        let mut api = example();
        let frame = || vec![0x40; mic::FRAME];
        assert_eq!(
            request(&api, "POST", "/audio/1", "phone", frame()).await.0,
            Status::NOT_FOUND
        );
        let feed = mic::Feed::default();
        api.mic = Some(feed.clone());
        for (method, path) in [
            ("POST", "/tabs"),
            ("POST", "/clip"),
            ("GET", "/download/1"),
            ("PUT", "/upload/test"),
        ] {
            assert_eq!(
                request(&api, method, path, "phone", "").await.0,
                Status::NOT_FOUND
            );
        }
        assert_eq!(
            request(&api, "POST", "/pair", "invitation", "").await.0,
            Status::OK
        );
        assert_eq!(
            request(&api, "POST", "/audio/1", "invitation", frame())
                .await
                .0,
            Status::UNAUTHORIZED
        );
        assert_eq!(
            request(&api, "POST", "/audio/1", "phone", frame()).await.0,
            Status::FORBIDDEN
        );
        assert!(feed.signal().is_none());
        api.board.lock().unwrap().approved = true;
        let (_, response) = request(&api, "GET", "/state", "phone", "").await;
        assert_eq!(
            serde_json::from_slice::<Value>(&response).unwrap(),
            json!({"ready":true})
        );
        assert_eq!(
            request(&api, "POST", "/audio/1", "phone", "bad").await.0,
            Status::BAD_REQUEST
        );
        assert_eq!(
            request(&api, "POST", "/audio/1", "phone", vec![0; mic::FRAME + 1])
                .await
                .0,
            Status::PAYLOAD_TOO_LARGE
        );
        assert_eq!(
            request(&api, "POST", "/audio/1", "phone", frame()).await.0,
            Status::NO_CONTENT
        );
        assert!(feed.signal().unwrap().1 > 0.5);
        assert_eq!(
            request(&api, "POST", "/audio/2", "phone", "").await.0,
            Status::NO_CONTENT
        );
        assert_eq!(
            request(&api, "POST", "/audio/1", "phone", frame()).await.0,
            Status::CONFLICT
        );
        assert!(feed.signal().is_none());
        api.expires = Instant::now();
        assert_eq!(
            request(&api, "POST", "/audio/3", "phone", frame()).await.0,
            Status::GONE
        );
    }

    #[tokio::test]
    async fn invitation_is_single_use_and_requires_approval() {
        let api = example();
        assert_eq!(
            request(&api, "POST", "/pair", "wrong", "").await.0,
            Status::UNAUTHORIZED
        );
        let (s, body) = request(&api, "POST", "/pair", "invitation", "").await;
        assert_eq!(s, Status::OK);
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap()["key"],
            "phone"
        );
        assert_eq!(
            request(&api, "POST", "/pair", "invitation", "").await.0,
            Status::CONFLICT
        );
        assert_eq!(
            request(&api, "GET", "/state", "invitation", "").await.0,
            Status::UNAUTHORIZED
        );
        api.board.lock().unwrap().outgoing.text = "private".into();
        let (_, body) = request(&api, "GET", "/state", "phone", "").await;
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap(),
            json!({"pending":true,"code":"123456"})
        );
        assert_eq!(
            request(&api, "POST", "/clip", "phone", "unapproved")
                .await
                .0,
            Status::FORBIDDEN
        );
        assert_eq!(
            request(&api, "PUT", "/upload/a.txt", "phone", "test")
                .await
                .0,
            Status::FORBIDDEN
        );
        api.board.lock().unwrap().approved = true;
        let (_, body) = request(&api, "GET", "/state", "phone", "").await;
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap()["text"],
            "private"
        );
    }

    #[tokio::test]
    async fn clipboard_and_tabs_are_explicit_and_bounded() {
        let api = example();
        api.board.lock().unwrap().approved = true;
        assert_eq!(
            request(&api, "POST", "/clip", "phone", "x".repeat(MAX_TEXT + 1))
                .await
                .0,
            Status::PAYLOAD_TOO_LARGE
        );
        assert_eq!(
            request(&api, "POST", "/clip", "phone", "alpha\0beta")
                .await
                .0,
            Status::BAD_REQUEST
        );
        assert_eq!(
            request(&api, "POST", "/clip", "phone", "a\n🍏").await.0,
            Status::NO_CONTENT
        );
        for bad in [
            "file:///tmp/a",
            "javascript:alert(0)",
            "https://name@example.org/",
            "data:text/html,test",
        ] {
            assert_eq!(
                request(&api, "POST", "/tabs", "phone", json!([bad]).to_string())
                    .await
                    .0,
                Status::BAD_REQUEST
            );
        }
        let tabs = json!([
            "https://example.org",
            "https://example.com",
            "https://example.org"
        ])
        .to_string();
        assert_eq!(
            request(&api, "POST", "/tabs", "phone", tabs).await.0,
            Status::NO_CONTENT
        );
        let b = api.board.lock().unwrap();
        assert_eq!(b.incoming.text, "a\n🍏");
        assert_eq!(
            b.incoming.tabs,
            ["https://example.com", "https://example.org"]
        );
    }

    #[tokio::test]
    async fn transfer_both_directions_with_explicit_snapshot() {
        let api = example();
        api.board.lock().unwrap().approved = true;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test data.bin");
        let data = vec![42; 500_000];
        std::fs::write(&path, &data).unwrap();
        let transfer = prepare(vec![path.clone()]).unwrap();
        std::fs::write(&path, b"changed later").unwrap();
        let link = format!("/download/{}", transfer[0].id);
        api.board.lock().unwrap().outgoing.files = transfer;
        let (status, contents) = request(&api, "GET", &link, "", "").await;
        assert_eq!(status, Status::OK);
        assert_eq!(contents, data);
        api.board.lock().unwrap().outgoing.files.clear();
        assert_eq!(
            request(&api, "GET", &link, "", "").await.0,
            Status::NOT_FOUND
        );
        assert_eq!(
            request(
                &api,
                "PUT",
                "/upload/test%20data.bin",
                "phone",
                data.clone()
            )
            .await
            .0,
            Status::CREATED
        );
        let b = api.board.lock().unwrap();
        let f = &b.incoming.files[0];
        assert_eq!(f.name, "test data.bin");
        assert_eq!(std::fs::read(f.data.path()).unwrap(), data);
    }

    #[tokio::test]
    async fn invalid_or_excess_uploads_stay_out_of_inbox() {
        let api = example();
        api.board.lock().unwrap().approved = true;
        for name in ["..%2Fnote", ".profile", "x%5Cy", "x%0Dfile"] {
            assert_eq!(
                request(&api, "PUT", &format!("/upload/{name}"), "phone", "data")
                    .await
                    .0,
                Status::BAD_REQUEST
            );
        }
        assert_eq!(
            request(&api, "PUT", "/upload/f", "none", "").await.0,
            Status::UNAUTHORIZED
        );
        assert!(api.board.lock().unwrap().incoming.files.is_empty());
        assert_eq!(
            request(&api, "PUT", "/upload/f", "phone", "").await.0,
            Status::CREATED
        );
        api.board.lock().unwrap().incoming.files[0].size = FILE_LIMIT;
        assert_eq!(
            request(&api, "PUT", "/upload/f", "phone", "one").await.0,
            Status::PAYLOAD_TOO_LARGE
        );
        assert_eq!(api.board.lock().unwrap().incoming.files.len(), 1);
    }
}
