use super::*;
use std::fs;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
fn port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}
fn setup(raw: &str) -> (tempfile::TempDir, Arc<Core>) {
    let dir = tempfile::tempdir().unwrap();
    let c = Arc::new(Core {
        path: dir.path().join("config.toml"),
        state: RwLock::new(State {
            config: Config::parse(config::START).unwrap(),
            raw: String::new(),
            nodes: HashMap::new(),
        }),
        base: tokio::sync::OnceCell::new_with(Some(Arc::new(std::env::vars().collect()))),
        config_lock: Default::default(),
        error: Default::default(),
        proxy_error: Default::default(),
        closing: false.into(),
        changed: true.into(),
        client: proxy::pool(),
        proxy: Default::default(),
        seq: Default::default(),
    });
    c.apply(raw.replace("DIR", dir.path().to_str().unwrap()), true)
        .unwrap();
    (dir, c)
}
const HEAD: &str = r#"version=1
[proxy]
enabled=false
[[groups]]
id="g"
name="test"
[[services]]
id="db"
name="db"
group_id="g"
working_dir="DIR"
"#;
const API: &str = r#"
[[services]]
id="api"
group_id="g"
name="api"
working_dir="DIR"
depends_on=["db"]
"#;
#[test]
fn validation() {
    let raw = format!("{}{}", config::START, config::DEMO);
    let c = Config::parse(&raw).unwrap();
    Config::parse(&toml::to_string(&c).unwrap()).unwrap();
    assert!(
        Config::parse(&raw.replace("depends_on = [\"worker\"]", "depends_on = [\"preview\"]"))
            .is_err()
    );
    assert!(
        Config::parse(&raw.replace("depends_on = [\"worker\"]", "depends_on = [\"absent\"]"))
            .is_err()
    );
}
#[test]
fn burst() {
    let mut l = logs::Logs::default();
    for i in 0..100000 {
        l.push("stdout", format!("line {i}"))
    }
    assert_eq!(l.len(), 5000);
    let page = l.page(0);
    assert!(page.iter().any(|l| l.text == "line 99999"));
    assert!(!page.iter().any(|l| l.text == "line 1000"));
    for _ in 0..5000 {
        l.push("stderr", "x".repeat(20000))
    }
    assert_eq!(l.len(), 128)
}
#[tokio::test]
async fn order_and_shutdown() {
    let (d, c) = setup(&format!(
        r#"{HEAD}
command="echo db >> order; (sleep 60 & echo $! > nested; wait) & echo online; wait"
stop_command="echo db-stop >> order"
[services.readiness]
type="log_match"
pattern="on.ine"
{API}
command="echo api >> order; sleep 60"
stop_command="echo api-stop >> order"
"#
    ));
    c.execute("start", "api", "").await.unwrap();
    let nested = fs::read_to_string(d.path().join("nested"))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert!(doctor::alive(nested));
    c.execute("quit", "", "").await.unwrap();
    assert!(!doctor::alive(nested));
    assert_eq!(
        fs::read_to_string(d.path().join("order")).unwrap(),
        "db\napi\napi-stop\ndb-stop\n"
    )
}
#[tokio::test]
async fn parallel_siblings() {
    let (_d, c) = setup(&format!(
        r#"{HEAD}
command="touch one; while ! test -f two; do sleep 0.05; done; echo done; sleep 30"
[services.readiness]
type="log_match"
pattern="done"
timeout_secs=2
{}
command="touch two; sleep 30"
"#,
        API.replace("depends_on=[\"db\"]", "")
    ));
    c.execute("startGroup", "g", "").await.unwrap();
    c.execute("quit", "", "").await.unwrap()
}
#[tokio::test]
async fn failure_halts() {
    for cmd in ["exit 1", "sleep 30"] {
        let (d, c) = setup(&format!(
            r#"{HEAD}
command="{cmd}"
[services.readiness]
type="log_match"
pattern="missing"
timeout_secs=1
{API}
command="touch bad"
"#
        ));
        assert!(c.execute("start", "api", "").await.is_err());
        assert!(!d.path().join("bad").exists());
        assert_eq!(c.state().nodes["db"].status(), "Failed");
    }
}
#[tokio::test]
async fn external_listener() {
    for action in ["adopt", "kill"] {
        let p = port();
        let mut child = tokio::process::Command::new("/usr/bin/ruby")
            .args([
                "-rsocket",
                "-e",
                &format!("s=TCPServer.new('127.0.0.1',{p});sleep 30"),
            ])
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let pid = child.id().unwrap() as i32;
        for _ in 0..50 {
            if TcpStream::connect(("127.0.0.1", p)).await.is_ok() {
                break;
            }
            sleep(Duration::from_millis(40)).await
        }
        assert_eq!(doctor::scan(p).unwrap().pid, pid);
        let (_dir, auto) = setup(&format!("{HEAD}port={p}\ncommand='ruby'\nauto_adopt=true"));
        auto.radar().await;
        let db = auto.state().nodes["db"].clone();
        assert_eq!(db.status(), "Adopted");
        auto.execute("stop", "db", "").await.unwrap();
        for _ in 0..2 {
            if action == "adopt" {
                sleep(Duration::from_millis(5100)).await;
            }
            auto.radar().await;
            let v = db.view.lock().unwrap();
            assert_eq!(v.status, "Stopped");
            assert_eq!(v.action, "occupied");
            assert!(!v.message.contains('/'));
        }
        auto.execute("start", "db", "").await.unwrap();
        assert_eq!(db.status(), "Adopted");
        auto.execute("stop", "db", "").await.unwrap();
        auto.radar().await;
        let token = db.view.lock().unwrap().token();
        auto.execute("adopt", "db", &token).await.unwrap();
        assert_eq!(db.detached_born.load(Relaxed), 0);
        auto.execute("stop", "db", "").await.unwrap();
        let (_d, c) = setup(&format!(
            "{HEAD}port={p}\ncommand='sleep 30'\n{API}command='sleep 30'"
        ));
        c.radar().await;
        let n = c.state().nodes["db"].clone();
        assert_eq!(n.status(), "Stopped");
        assert_eq!(n.view.lock().unwrap().action, "occupied");
        assert_eq!(n.logs.lock().unwrap().len(), 0);
        let token = n.view.lock().unwrap().token();
        assert!(c.execute(action, "db", "old").await.is_err());
        let reaper = tokio::spawn(async move { child.wait().await.unwrap() });
        c.execute(action, "db", &token).await.unwrap();
        assert_eq!(
            n.status(),
            if action == "adopt" {
                "Adopted"
            } else {
                "Ready"
            }
        );
        c.execute("start", "api", "").await.unwrap();
        c.execute("quit", "", "").await.unwrap();
        assert_eq!(doctor::alive(pid), action == "adopt");
        if action == "adopt" {
            auto.radar().await;
            let token = db.view.lock().unwrap().token();
            auto.execute("adopt", "db", &token).await.unwrap();
            let token = db.view.lock().unwrap().token();
            auto.execute("stopAdopted", "db", &token).await.unwrap();
            assert_eq!(db.status(), "Stopped");
            assert!(!doctor::alive(pid));
        }
        reaper.await.unwrap();
        let mut replacement = tokio::process::Command::new("/usr/bin/ruby")
            .args([
                "-rsocket",
                "-e",
                &format!("s=TCPServer.new('127.0.0.1',{p});sleep 10"),
            ])
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        timeout(Duration::from_secs(3), async {
            while proxy::connect_loopback(p).await.is_err() {
                sleep(Duration::from_millis(25)).await;
            }
        })
        .await
        .unwrap();
        auto.radar().await;
        assert_eq!(db.status(), "Adopted");
        assert_eq!(
            db.view.lock().unwrap().pid,
            replacement.id().unwrap() as i32
        );
        replacement.kill().await.unwrap();
        auto.radar().await;
        assert_eq!(db.status(), "Stopped");
        assert_eq!(db.detached_born.load(Relaxed), 0);
    }
}
async fn request(port: u16) -> String {
    let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    s.write_all(b"GET / HTTP/1.1\r\nHost: api.test.localhost\r\nConnection: close\r\n\r\n")
        .await
        .unwrap();
    let mut buf = String::new();
    s.read_to_string(&mut buf).await.unwrap();
    buf
}
#[tokio::test]
async fn wake() {
    let p = port();
    let target = port();
    let (d, c) = setup(
        &format!("{}{}", config::START, config::DEMO)
            .replace("7070", &p.to_string())
            .replace("8787", &target.to_string())
            .replace("subdomain = \"studio\"", "subdomain = \"api.test\"")
            .replace(
                "echo 'Worker online'",
                "echo start >> DIR/count; sleep 0.15; echo 'Worker online'",
            ),
    );
    sleep(Duration::from_millis(50)).await;
    let replies = timeout(
        Duration::from_secs(6),
        futures_util::future::join_all((0..6).map(|_| request(p))),
    )
    .await
    .unwrap();
    c.execute("quit", "", "").await.unwrap();
    for r in replies {
        assert!(
            r.starts_with("HTTP/1.1 200") && r.contains("Hello from Switchboard"),
            "{r}"
        )
    }
    assert_eq!(
        fs::read_to_string(d.path().join("count")).unwrap(),
        "start\n"
    );
    let st = c.state();
    let mut t = st.nodes["preview"].traffic.lock().unwrap();
    t.tick();
    assert_eq!(t.snapshot().samples[0], 6);
    assert!(t.snapshot().p95 >= 150);
}

#[tokio::test]
async fn websocket_echo() {
    let proxy = port();
    let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let target = server.local_addr().unwrap().port();
    let (_, core) = setup(
        &format!(
            r#"{HEAD}
port={target}
command="sleep 20"
[services.proxy]
subdomain="ws"
"#
        )
        .replace(
            "enabled=false",
            &format!("enabled=true\nlisten_port={proxy}"),
        ),
    );
    let n = core.state().nodes["db"].clone();
    n.set("Ready", 0);
    tokio::spawn(async move {
        let (mut socket, _) = server.accept().await.unwrap();
        let mut request = vec![];
        while !request.ends_with(b"\r\n\r\n") {
            request.push(socket.read_u8().await.unwrap())
        }
        assert!(String::from_utf8_lossy(&request).contains("x-forwarded-host: ws.localhost"));
        socket.write_all(b"HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\n\r\n").await.unwrap();
        let mut frame = [0; 8];
        socket.read_exact(&mut frame).await.unwrap();
        socket
            .write_all(&[129, 2, frame[6] ^ frame[2], frame[7] ^ frame[3]])
            .await
            .unwrap();
        sleep(Duration::from_millis(500)).await;
    });
    sleep(Duration::from_millis(50)).await;
    timeout(Duration::from_secs(3),async{
let mut client=TcpStream::connect(("127.0.0.1",proxy)).await.unwrap();
client.write_all(b"GET /socket HTTP/1.1\r\nHost: ws.localhost\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n").await.unwrap();
let mut reply=vec![];while !reply.ends_with(b"\r\n\r\n"){reply.push(client.read_u8().await.unwrap())}
assert!(reply.starts_with(b"HTTP/1.1 101"));
client.write_all(&[129,130,1,2,3,4,b'H'^1,b'i'^2]).await.unwrap();
let mut frame=[0;4];client.read_exact(&mut frame).await.unwrap();
assert_eq!(frame,[129,2,b'H',b'i']);
assert_eq!(n.traffic.lock().unwrap().snapshot().ws,1);
}).await.unwrap();
    core.execute("quit", "", "").await.unwrap();
}
#[tokio::test]
async fn env_repair() {
    let (d, c) = setup(&format!(
        r#"{HEAD}
env_file=".env"
command="echo $ONE-$TWO; sleep 30"
[services.env]
TWO="override"
[services.readiness]
type="log_match"
pattern="fromfile-override"
timeout_secs=2
"#
    ));
    fs::write(d.path().join(".env.example"), "ONE=fromfile\nTWO=default\n").unwrap();
    assert!(c.execute("start", "db", "").await.is_err());
    let token = c.state().nodes["db"].view.lock().unwrap().token();
    c.execute("copy", "db", &token).await.unwrap();
    c.execute("quit", "", "").await.unwrap();
}
#[tokio::test]
async fn http2_and_error_metrics() {
    use hyper_util::rt::{TokioExecutor, TokioIo};
    let p = port();
    let target = port();
    let (_d, c) = setup(
        &format!("{HEAD}port={target}\ncommand='false'\n[services.proxy]\nsubdomain='api'")
            .replace("enabled=false", &format!("enabled=true\nlisten_port={p}")),
    );
    sleep(Duration::from_millis(50)).await;
    let socket = TcpStream::connect(("127.0.0.1", p)).await.unwrap();
    let (mut sender, conn) =
        hyper::client::conn::http2::handshake(TokioExecutor::new(), TokioIo::new(socket))
            .await
            .unwrap();
    tokio::spawn(conn);
    let response = sender
        .send_request(
            hyper::Request::get("http://api.localhost/test")
                .body(http_body_util::Empty::<hyper::body::Bytes>::new())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), 502);
    let st = c.state();
    let node = &st.nodes["db"];
    assert!(node
        .logs
        .lock()
        .unwrap()
        .page(0)
        .iter()
        .any(|l| l.text.contains("502")));
    let mut t = node.traffic.lock().unwrap();
    t.tick();
    assert_eq!(t.snapshot().errors, 1);
    for _ in 0..60 {
        t.tick();
    }
    assert_eq!(t.snapshot().errors, 0);
}

#[tokio::test]
async fn stale_lock_rechecked_before_removal() {
    let (d, c) = setup(&format!(
        r#"{HEAD}
command="if test -e postmaster.pid; then echo 'postmaster.pid already exists' >&2; exit 1; fi; sleep 30"
"#
    ));
    let file = d.path().join("postmaster.pid");
    fs::write(&file, "99999999").unwrap();
    assert!(c.execute("start", "db", "").await.is_err());
    let node = c.state().nodes["db"].clone();
    let token = node.view.lock().unwrap().token();
    assert_eq!(node.view.lock().unwrap().action, "unlock");
    fs::write(&file, std::process::id().to_string()).unwrap();
    assert!(c.execute("unlock", "db", &token).await.is_err());
    assert!(file.exists());
    fs::write(&file, "99999999").unwrap();
    c.execute("unlock", "db", &token).await.unwrap();
    assert!(!file.exists());
    c.execute("quit", "", "").await.unwrap();
}

#[tokio::test]
async fn forced_stop_after_timeout() {
    let (_d, c) = setup(&format!(
        r#"{HEAD}
command="trap '' TERM; echo protected; while true; do sleep 2; done"
stop_timeout_secs=1
[services.readiness]
type="log_match"
pattern="protected"
timeout_secs=3
"#
    ));
    c.execute("start", "db", "").await.unwrap();
    let pid = c.state().nodes["db"].view.lock().unwrap().pid;
    let start = std::time::Instant::now();
    c.execute("quit", "", "").await.unwrap();
    assert!(start.elapsed() >= Duration::from_secs(1));
    sleep(Duration::from_millis(150)).await;
    assert!(!doctor::alive(-pid));
}

#[tokio::test]
async fn cancel_and_concurrent_start() {
    let (_d, c) = setup(&format!(
        r#"{HEAD}command="sleep 30"
[services.readiness]
type="delay"
delay_ms=29000
timeout_secs=30
{}
command="sleep 30"
"#,
        API.replace("depends_on=[\"db\"]", "")
    ));
    let task = {
        let c = c.clone();
        tokio::spawn(async move { c.execute("start", "db", "").await })
    };
    let n = c.state().nodes["db"].clone();
    timeout(Duration::from_secs(1), async {
        while n.view.lock().unwrap().pid == 0 {
            sleep(Duration::from_millis(10)).await
        }
        let pid = n.view.lock().unwrap().pid;
        c.execute("start", "api", "").await.unwrap();
        c.execute("clear", "db", "").await.unwrap();
        c.execute("scan", "", "").await.unwrap();
        c.execute("stop", "db", "").await.unwrap();
        assert!(!doctor::alive(pid));
        assert_eq!(n.status(), "Stopped");
        assert!(task.await.unwrap().is_err());
    })
    .await
    .unwrap();
    c.execute("quit", "", "").await.unwrap();
}
#[tokio::test]
async fn ipv6_wake() {
    let p = port();
    let target = port();
    let (_d, c) = setup(
        &format!("{}{}", config::START, config::DEMO)
            .replace("7070", &p.to_string())
            .replace("8787", &target.to_string())
            .replace("127.0.0.1", "::1"),
    );
    sleep(Duration::from_millis(60)).await;
    let mut client = TcpStream::connect(("::1", p)).await.unwrap();
    client
        .write_all(b"GET / HTTP/1.1\r\nHost: studio.localhost\r\nConnection: close\r\n\r\n")
        .await
        .unwrap();
    let mut body = String::new();
    timeout(Duration::from_secs(5), client.read_to_string(&mut body))
        .await
        .unwrap()
        .unwrap();
    c.execute("quit", "", "").await.unwrap();
    assert!(body.contains("Hello from Switchboard"), "{body}");
}

#[test]
fn login_banner_and_builtins() {
    let mut env = HashMap::new();
    env_loader::merge_login(
        &mut env,
        b"Banner=wrong\n\0__SWITCHBOARD_ENV__\0PATH=custom\0VALUE=a=b\0",
    );
    assert_eq!(env["PATH"], "custom");
    assert_eq!(env["VALUE"], "a=b");
    assert_eq!(env.len(), 2);
    for word in [
        "export", "exec", "source", ".", "cd", "ulimit", "eval", "builtin", "umask", "while", "if",
        "(",
    ] {
        let c = Config::parse(&format!("{HEAD}command='{word} foo'")).unwrap();
        let mut s = c.services[0].clone();
        s.working_dir = None;
        assert!(
            !doctor::diagnose(&s, &Node::default(), &env, true),
            "{word}"
        );
    }
}
#[tokio::test]
async fn prefork_master_and_escalation() {
    for stubborn in [false, true] {
        let p = port();
        let script = if stubborn {
            "trap('TERM','IGNORE');sleep 20"
        } else {
            "fork {sleep 10};sleep 20"
        };
        let mut child = tokio::process::Command::new("/usr/bin/ruby")
            .args([
                "-rsocket",
                "-e",
                &format!("s=TCPServer.new('127.0.0.1',{p});{script}"),
            ])
            .process_group(0)
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let pid = child.id().unwrap() as i32;
        for _ in 0..60 {
            if proxy::connect_loopback(p).await.is_ok() {
                break;
            }
            sleep(Duration::from_millis(30)).await
        }
        sleep(Duration::from_millis(120)).await;
        let owner = doctor::scan(p).unwrap();
        assert_eq!(owner.pid, pid);
        let discovered: Vec<_> = doctor::scan_all_listeners()
            .into_iter()
            .filter(|(port, _)| *port == p)
            .collect();
        assert_eq!(discovered, vec![(p, owner.clone())]);
        if stubborn {
            let reap = tokio::spawn(async move { child.wait().await.unwrap() });
            doctor::terminate(p, &owner).await.unwrap();
            use std::os::unix::process::ExitStatusExt;
            assert_eq!(reap.await.unwrap().signal(), Some(libc::SIGKILL));
        } else {
            unsafe {
                libc::killpg(pid, libc::SIGTERM);
            }
            child.wait().await.unwrap();
        }
    }
}
#[tokio::test]
async fn pooled_upstream() {
    let p = port();
    let server = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let target = server.local_addr().unwrap().port();
    let (_d, c) = setup(
        &format!("{HEAD}port={target}\ncommand='false'\n[services.proxy]\nsubdomain='api.test'")
            .replace("enabled=false", &format!("enabled=true\nlisten_port={p}")),
    );
    c.state().nodes["db"].set("Ready", 0);
    let upstream = tokio::spawn(async move {
        let (mut sock, _) = server.accept().await.unwrap();
        for _ in 0..2 {
            let mut req = vec![];
            while !req.ends_with(b"\r\n\r\n") {
                req.push(sock.read_u8().await.unwrap())
            }
            sock.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nOK")
                .await
                .unwrap()
        }
    });
    sleep(Duration::from_millis(60)).await;
    timeout(Duration::from_secs(3), async {
        for _ in 0..2 {
            assert!(request(p).await.ends_with("OK"))
        }
        upstream.await.unwrap()
    })
    .await
    .unwrap();
    c.execute("quit", "", "").await.unwrap();
}

#[tokio::test]
async fn restart_and_idle_sleep() {
    let p = port();
    let (_dir, c) = setup(
        &format!("{HEAD}command='sleep 30'\n{API}command='sleep 30'").replace(
            "enabled=false",
            &format!("enabled=true\nlisten_port={p}\nidle_timeout_mins=1"),
        ),
    );
    c.execute("wake", "api", "").await.unwrap();
    let st = c.state();
    let db = &st.nodes["db"];
    let api = &st.nodes["api"];
    let db_pid = db.view.lock().unwrap().pid;
    let api_pid = api.view.lock().unwrap().pid;
    api.in_flight.store(1, Relaxed);
    c.sleep_idle(now() + 61000).await;
    assert_eq!(db.status(), "Ready");
    assert_eq!(api.status(), "Ready");
    api.in_flight.store(0, Relaxed);
    api.traffic.lock().unwrap().ws = 1;
    c.sleep_idle(now() + 61000).await;
    assert_eq!(api.status(), "Ready");
    api.traffic.lock().unwrap().ws = 0;
    c.execute("restart", "api", "").await.unwrap();
    assert_eq!(db.view.lock().unwrap().pid, db_pid);
    assert_ne!(api.view.lock().unwrap().pid, api_pid);
    c.sleep_idle(now() + 61000).await;
    assert_eq!(db.status(), "Ready");
    assert_eq!(api.status(), "Ready");
    c.execute("stop", "api", "").await.unwrap();
    c.execute("wake", "api", "").await.unwrap();
    c.sleep_idle(now() + 61000).await;
    assert_eq!(api.status(), "Stopped");
    assert_eq!(db.status(), "Stopped");
    c.execute("quit", "", "").await.unwrap();
}

#[test]
fn visible_listener_identity() {
    let sock = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let p = sock.local_addr().unwrap().port();
    let o = doctor::scan(p).unwrap();
    assert!(doctor::scan_all_listeners().contains(&(p, o.clone())));
    assert_eq!(o.pid, std::process::id() as i32);
}

#[tokio::test]
async fn cancelling_dependency_stops_waking_target() {
    let (dir, c) = setup(&format!(
        r#"{HEAD}
command="sleep 30"
[services.readiness]
type="delay"
delay_ms=29000
timeout_secs=30
{API}
command="touch unexpected; sleep 30"
"#
    ));
    let st = c.state();
    let task = {
        let c = c.clone();
        tokio::spawn(async move { c.execute("start", "api", "").await })
    };
    timeout(Duration::from_secs(2), async {
        while st.nodes["db"].view.lock().unwrap().pid == 0 {
            sleep(Duration::from_millis(10)).await
        }
        assert_eq!(st.nodes["api"].status(), "Waking");
        c.execute("stop", "db", "").await.unwrap();
        assert_eq!(
            task.await.unwrap().unwrap_err().to_string(),
            "Startup cancelled"
        );
    })
    .await
    .unwrap();
    for n in st.nodes.values() {
        let v = n.view.lock().unwrap();
        assert_eq!(v.status, "Stopped");
        assert!(v.message.is_empty());
    }
    assert!(!dir.path().join("unexpected").exists());
}

#[test]
fn terminate_discovered_listener() {
    let p = port();
    let (_dir, core) = setup(&format!("{HEAD}command='sleep 10'"));
    let engine = SwitchboardEngine {
        rt: tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap(),
        core,
    };
    let mut child = std::process::Command::new("/usr/bin/ruby")
        .args([
            "-rsocket",
            "-e",
            &format!("s=TCPServer.new('127.0.0.1',{p});sleep 10"),
        ])
        .spawn()
        .unwrap();
    let pid = child.id() as i32;
    let reaper = std::thread::spawn(move || child.wait().unwrap());
    let row = (0..60)
        .find_map(|_| {
            std::thread::sleep(Duration::from_millis(30));
            engine
                .discover()
                .into_iter()
                .find(|r| r.port == p && r.owner.pid == pid)
        })
        .unwrap();
    let mut wrong = row.owner.clone();
    wrong.born += 1;
    assert!(!engine.terminate_listener(p, wrong).is_empty());
    assert!(doctor::alive(pid));
    assert_eq!(engine.terminate_listener(p, row.owner), "");
    use std::os::unix::process::ExitStatusExt;
    assert_eq!(reaper.join().unwrap().signal(), Some(libc::SIGTERM));
}

#[test]
fn imported_command_diagnostics() {
    let (dir, core) = setup(&format!("{HEAD}command=\"'DIR/quoted folder/postgres'\""));
    let st = core.state();
    let s = st.config.get("db").unwrap();
    let n = &st.nodes["db"];
    fs::create_dir(dir.path().join("quoted folder")).unwrap();
    std::os::unix::fs::symlink("/bin/echo", dir.path().join("quoted folder/postgres")).unwrap();
    assert!(!doctor::diagnose(s, n, &HashMap::new(), true));
    n.log(
        "stderr",
        "postgres does not know where to find the server configuration file.".into(),
    );
    assert!(doctor::diagnose(s, n, &HashMap::new(), true));
    assert!(n.view.lock().unwrap().message.contains("PGDATA"));
}

#[tokio::test]
#[ignore = "requires local Homebrew PostgreSQL 18"]
async fn disposable_postgres() {
    use tokio::process::Command;
    let bin = "/opt/homebrew/opt/postgresql@18/bin";
    let p = port();
    let (dir, core) = setup(&format!("{HEAD}command=\"{bin}/postgres -D DIR/db\"\nport={p}\nstop_signal='SIGINT'\nstop_timeout_secs=120\n[services.readiness]\ntype='tcp_port'\ntimeout_secs=15"));
    let data = dir.path().join("db");
    let init = Command::new(format!("{bin}/initdb"))
        .arg("-D")
        .arg(&data)
        .args(["--no-sync", "--locale=C", "-E", "UTF8", "-A", "trust"])
        .output()
        .await
        .unwrap();
    assert!(
        init.status.success(),
        "{}",
        String::from_utf8_lossy(&init.stderr)
    );
    fs::write(
        data.join("postgresql.auto.conf"),
        format!("listen_addresses='127.0.0.1'\nport={p}\nunix_socket_directories=''\n"),
    )
    .unwrap();
    let n = core.state().nodes["db"].clone();
    let mut child = Command::new(format!("{bin}/postgres"))
        .arg("-D")
        .arg(&data)
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let pid = child.id().unwrap() as i32;
    let reaper = tokio::spawn(async move { child.wait().await.unwrap() });
    for _ in 0..100 {
        if fs::read_to_string(data.join("postmaster.pid")).is_ok_and(|f| f.contains("ready")) {
            break;
        }
        sleep(Duration::from_millis(50)).await;
    }
    core.radar().await;
    assert_eq!(doctor::scan(p).unwrap().pid, pid);
    let token = n.view.lock().unwrap().token();
    core.execute("adopt", "db", &token).await.unwrap();
    assert!(core.execute("stopAdopted", "db", "old").await.is_err());
    assert!(doctor::alive(pid));
    let token = n.view.lock().unwrap().token();
    core.execute("stopAdopted", "db", &token).await.unwrap();
    assert!(reaper.await.unwrap().success());
    assert!(!data.join("postmaster.pid").exists());
    core.execute("start", "db", "").await.unwrap();
    assert_eq!(n.status(), "Ready");
    assert_eq!(doctor::scan(p).unwrap().pid, n.view.lock().unwrap().pid);
    core.execute("stop", "db", "").await.unwrap();
    assert!(!data.join("postmaster.pid").exists());
    assert!(doctor::scan(p).is_none());
}
