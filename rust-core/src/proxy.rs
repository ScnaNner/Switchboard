use super::*;
use http_body_util::{combinators::UnsyncBoxBody, BodyExt, Full};
use hyper::{
    body::{Bytes, Incoming},
    header,
    service::service_fn,
    Request, Response,
};
use hyper_util::rt::{TokioExecutor, TokioIo};
use std::{collections::VecDeque, convert::Infallible, time::Instant};
use tokio::net::{TcpListener, TcpStream};
#[derive(Clone)]
pub struct Loopback;
impl tower_service::Service<hyper::Uri> for Loopback {
    type Response = TokioIo<TcpStream>;
    type Error = std::io::Error;
    type Future = std::pin::Pin<
        Box<dyn std::future::Future<Output = std::io::Result<Self::Response>> + Send>,
    >;
    fn poll_ready(
        &mut self,
        _: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::task::Poll::Ready(Ok(()))
    }
    fn call(&mut self, uri: hyper::Uri) -> Self::Future {
        Box::pin(async move {
            connect_loopback(uri.port_u16().unwrap_or(80))
                .await
                .map(TokioIo::new)
        })
    }
}
pub type Pool = hyper_util::client::legacy::Client<Loopback, Incoming>;
pub fn pool() -> Pool {
    hyper_util::client::legacy::Client::builder(TokioExecutor::new())
        .pool_timer(hyper_util::rt::TokioTimer::new())
        .pool_idle_timeout(Duration::from_secs(30))
        .pool_max_idle_per_host(4)
        .build(Loopback)
}
pub async fn connect_loopback(port: u16) -> std::io::Result<TcpStream> {
    match TcpStream::connect(("127.0.0.1", port)).await {
        Ok(s) => Ok(s),
        Err(_) => TcpStream::connect(("::1", port)).await,
    }
}
#[derive(Default)]
struct Bucket {
    count: u64,
    errors: u64,
    bins: [u64; 32],
}
#[derive(Default)]
pub struct Traffic {
    history: VecDeque<Bucket>,
    current: Bucket,
    pub ws: u32,
    active: u8,
}
impl Traffic {
    fn record(&mut self, ms: u64, bad: bool) {
        self.active = 61;
        self.current.count += 1;
        self.current.errors += bad as u64;
        self.current.bins[index(ms)] += 1
    }
    pub fn tick(&mut self) -> bool {
        if self.active == 0 && self.ws == 0 {
            return false;
        }
        self.active = self.active.saturating_sub(1);
        if self.history.len() == 60 {
            self.history.pop_front();
        }
        self.history.push_back(std::mem::take(&mut self.current));
        true
    }
    pub fn snapshot(&self) -> TrafficSnapshot {
        let mut bins = [0u64; 32];
        let mut errors = 0;
        let samples: Vec<_> = self
            .history
            .iter()
            .map(|b| {
                errors += b.errors;
                for (a, v) in bins.iter_mut().zip(b.bins) {
                    *a += v
                }
                b.count
            })
            .collect();
        let mut target = (samples.iter().sum::<u64>() * 95).div_ceil(100);
        let mut p95 = 0;
        if target > 0 {
            for (i, count) in bins.iter().enumerate() {
                if *count >= target {
                    p95 = bound(i);
                    break;
                }
                target -= count
            }
        }
        TrafficSnapshot {
            samples,
            p95,
            ws: self.ws,
            errors,
        }
    }
}
fn bound(i: usize) -> u64 {
    if i < 10 {
        i as u64
    } else {
        10 << (i - 10)
    }
}
fn index(ms: u64) -> usize {
    (0..32).find(|&i| bound(i) >= ms).unwrap_or(31)
}
type Body = UnsyncBoxBody<Bytes, hyper::Error>;
fn error(code: u16, msg: &str) -> Response<Body> {
    Response::builder()
        .status(code)
        .header("content-type", "application/json")
        .body(
            Full::new(Bytes::from(serde_json::json!({"error":msg}).to_string()))
                .map_err(|e| match e {})
                .boxed_unsync(),
        )
        .unwrap()
}
// Keep streaming bodies and upgraded connections active until the consumer drops them.
struct Activity(Arc<Node>);
impl Activity {
    fn new(n: Arc<Node>) -> Self {
        n.in_flight.fetch_add(1, Relaxed);
        n.last_activity.store(now(), Relaxed);
        Self(n)
    }
}
impl Drop for Activity {
    fn drop(&mut self) {
        self.0.last_activity.store(now(), Relaxed);
        self.0.in_flight.fetch_sub(1, Relaxed);
    }
}
impl Core {
    pub fn listen(self: &Arc<Self>) {
        let cfg = self.state().config.proxy;
        let mut slot = self.proxy.lock().unwrap();
        if cfg.enabled
            && slot
                .as_ref()
                .is_some_and(|(p, t)| *p == cfg.listen_port && !t.is_finished())
        {
            return;
        }
        if let Some((_, task)) = slot.take() {
            task.abort()
        }
        self.proxy_error.lock().unwrap().clear();
        if !cfg.enabled {
            return;
        }
        let port = cfg.listen_port;
        let c = self.clone();
        *slot = Some((
            port,
            tokio::spawn(async move {
                let listener = match TcpListener::bind(("127.0.0.1", port)).await {
                    Ok(l) => l,
                    Err(e) => {
                        *c.proxy_error.lock().unwrap() = format!("Proxy :{port} · {e}");
                        c.changed.store(true, Relaxed);
                        return;
                    }
                };
                let ipv6 = TcpListener::bind(("::1", port)).await.ok();
                let permits = Arc::new(tokio::sync::Semaphore::new(256));
                loop {
                    let permit = permits.clone().acquire_owned().await.unwrap();
                    let accepted = match &ipv6 {
                        Some(v6) => tokio::select! {s=listener.accept()=>s,s=v6.accept()=>s},
                        None => listener.accept().await,
                    };
                    let Ok((sock, _)) = accepted else {
                        sleep(Duration::from_millis(200)).await;
                        continue;
                    };
                    let c = c.clone();
                    tokio::spawn(async move {
                        let _permit = permit;
                        let server =
                            hyper_util::server::conn::auto::Builder::new(TokioExecutor::new());
                        let _ = server
                            .serve_connection_with_upgrades(
                                TokioIo::new(sock),
                                service_fn(move |req| {
                                    let c = c.clone();
                                    async move { Ok::<_, Infallible>(c.route(req).await) }
                                }),
                            )
                            .await;
                    });
                }
            }),
        ))
    }
    async fn route(self: Arc<Self>, req: Request<Incoming>) -> Response<Body> {
        let host = req
            .uri()
            .authority()
            .map(|v| v.as_str())
            .or_else(|| req.headers().get(header::HOST)?.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();
        let Some(label) = host.split(':').next().unwrap().strip_suffix(".localhost") else {
            return error(404, "Unknown host");
        };
        let route = {
            let st = self.state.read().unwrap();
            st.config
                .services
                .iter()
                .find(|s| {
                    st.config.proxy.enabled
                        && s.proxy.as_ref().is_some_and(|r| r.subdomain == label)
                })
                .map(|s| (s.clone(), st.nodes[&s.id].clone()))
        };
        let Some((s, n)) = route else {
            return error(404, "Unknown route");
        };
        let active = Activity::new(n.clone());
        let start = Instant::now();
        let resp = self
            .forward(req, &s, n.clone(), host)
            .await
            .unwrap_or_else(|e| error(502, &e.to_string()));
        let bad = resp.status().is_server_error();
        n.traffic
            .lock()
            .unwrap()
            .record(start.elapsed().as_millis() as u64, bad);
        if bad {
            n.log("proxy", format!("HTTP {} · {}", resp.status(), s.name))
        }
        resp.map(|body| {
            body.map_frame(move |frame| {
                let _ = &active;
                frame
            })
            .boxed_unsync()
        })
    }
    async fn forward(
        self: Arc<Self>,
        mut req: Request<Incoming>,
        s: &Service,
        n: Arc<Node>,
        host: String,
    ) -> Result<Response<Body>> {
        if !matches!(n.status(), "Ready" | "Adopted") {
            ensure!(s.proxy.as_ref().unwrap().wake_on_request, "Service stopped");
            let id = s.id.clone();
            let c = self.clone();
            tokio::spawn(async move { c.execute("wake", &id, "").await }).await??;
            ensure!(
                matches!(n.status(), "Ready" | "Adopted"),
                "Service unavailable"
            )
        }
        let h2 = req.version() == hyper::Version::HTTP_2;
        let upgrade = req.headers().contains_key(header::UPGRADE);
        *req.version_mut() = hyper::Version::HTTP_11;
        *req.uri_mut() = req
            .uri()
            .path_and_query()
            .map(|p| p.as_str())
            .unwrap_or("/")
            .parse()?;
        let headers = req.headers_mut();
        headers.insert(header::HOST, host.parse()?);
        headers.insert("x-forwarded-host", host.parse()?);
        headers.insert("x-forwarded-for", "127.0.0.1".parse()?);
        if !upgrade {
            headers.remove(header::CONNECTION);
        }
        let client = upgrade.then(|| hyper::upgrade::on(&mut req));
        let mut response = if upgrade {
            let sock = connect_loopback(s.port.unwrap()).await?;
            let (mut sender, conn) =
                hyper::client::conn::http1::handshake(TokioIo::new(sock)).await?;
            tokio::spawn(async move {
                let _ = conn.with_upgrades().await;
            });
            sender.send_request(req).await?
        } else {
            *req.uri_mut() =
                format!("http://localhost:{}{}", s.port.unwrap(), req.uri()).parse()?;
            self.client.request(req).await?
        };
        if h2 {
            for h in ["connection", "keep-alive", "transfer-encoding", "upgrade"] {
                response.headers_mut().remove(h);
            }
        }
        if response.status() == 101 {
            let upstream = hyper::upgrade::on(&mut response);
            let client = client.context("Unexpected upgrade")?;
            let active = Activity::new(n.clone());
            tokio::spawn(async move {
                let _active = active;
                if let (Ok(a), Ok(b)) = tokio::join!(client, upstream) {
                    n.traffic.lock().unwrap().ws += 1;
                    let _ =
                        tokio::io::copy_bidirectional(&mut TokioIo::new(a), &mut TokioIo::new(b))
                            .await;
                    let mut t = n.traffic.lock().unwrap();
                    t.ws -= 1;
                    t.active = 61;
                }
            });
        }
        Ok(response.map(|body| body.boxed_unsync()))
    }
}
