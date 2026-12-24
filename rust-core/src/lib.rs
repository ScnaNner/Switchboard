use anyhow::{bail, ensure, Context, Result};
use config::{Config, Service};
use doctor::Owner;
use serde::Serialize;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
        Arc, Mutex, RwLock,
    },
    time::{Duration, SystemTime},
};
use tokio::time::{sleep, timeout};
mod bridge;
use bridge::*;
mod config;
mod doctor;
mod env_loader;
mod logs;
mod postgres;
mod proxy;
mod supervisor;
uniffi::setup_scaffolding!();
fn now() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
#[derive(Default, Clone, Serialize)]
struct View {
    status: &'static str,
    pid: i32,
    owner: Option<Owner>,
    message: String,
    action: &'static str,
}
impl View {
    fn token(&self) -> String {
        format!(
            "{}-{}-{}",
            self.message,
            self.owner.as_ref().map_or(0, |o| o.pid),
            self.owner.as_ref().map_or(0, |o| o.born)
        )
    }
}
#[derive(Default)]
struct Node {
    view: Mutex<View>,
    logs: Mutex<logs::Logs>,
    traffic: Mutex<proxy::Traffic>,
    dirty: AtomicBool,
    changed: AtomicBool,
    operation: tokio::sync::Mutex<()>,
    cancelled_through: AtomicU64,
    detached_born: AtomicU64,
    last_activity: AtomicU64,
    in_flight: AtomicU64,
    woken_by_proxy: AtomicBool,
    attempt: AtomicU64,
}
impl Node {
    fn status(&self) -> &'static str {
        self.view.lock().unwrap().status
    }
    fn log(&self, stream: &'static str, text: String) {
        self.logs.lock().unwrap().push(stream, text);
        self.dirty.store(true, Relaxed)
    }
    fn set(&self, status: &'static str, pid: i32) {
        *self.view.lock().unwrap() = View {
            status,
            pid,
            ..Default::default()
        };
        self.changed.store(true, Relaxed)
    }
    fn adopt(&self, o: Owner) {
        self.set("Adopted", o.pid);
        self.view.lock().unwrap().owner = Some(o);
        self.changed.store(true, Relaxed)
    }
    fn fail(&self, message: String, action: &'static str) {
        self.log("system", message.clone());
        let mut v = self.view.lock().unwrap();
        v.status = "Failed";
        v.message = message;
        v.action = action;
        v.pid = 0;
        self.changed.store(true, Relaxed)
    }
}
#[derive(Clone)]
struct State {
    config: Config,
    nodes: HashMap<String, Arc<Node>>,
    raw: String,
}
struct Core {
    state: RwLock<State>,
    path: PathBuf,
    base: tokio::sync::OnceCell<Arc<HashMap<String, String>>>,
    config_lock: tokio::sync::Mutex<()>,
    error: Mutex<String>,
    proxy_error: Mutex<String>,
    closing: AtomicBool,
    changed: AtomicBool,
    client: proxy::Pool,
    proxy: Mutex<Option<(u16, tokio::task::JoinHandle<()>)>>,
    seq: AtomicU64,
}
impl Core {
    fn state(&self) -> State {
        self.state.read().unwrap().clone()
    }
    fn report(&self, e: String) {
        *self.error.lock().unwrap() = e;
        self.changed.store(true, Relaxed)
    }
    fn apply(self: &Arc<Self>, raw: String, save: bool) -> Result<()> {
        let config = Config::parse(&raw)?;
        let old = self.state();
        for s in &old.config.services {
            if config.get(&s.id) != Some(s) {
                ensure!(
                    matches!(old.nodes[&s.id].status(), "Stopped" | "Failed"),
                    "Stop {} before editing it",
                    s.name
                )
            }
        }
        if save {
            use std::io::Write;
            use std::os::unix::fs::OpenOptionsExt;
            let temp = self
                .path
                .with_extension(format!("{}.tmp", std::process::id()));
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&temp)?;
            file.write_all(raw.as_bytes())?;
            std::fs::rename(temp, &self.path)?;
        }
        let nodes = config
            .services
            .iter()
            .map(|s| {
                let n = if old.config.get(&s.id) == Some(s) {
                    old.nodes[&s.id].clone()
                } else {
                    let n = Arc::new(Node::default());
                    n.set("Stopped", 0);
                    n
                };
                (s.id.clone(), n)
            })
            .collect();
        *self.state.write().unwrap() = State { config, nodes, raw };
        self.report(String::new());
        self.listen();
        Ok(())
    }
    async fn radar(&self) {
        let st = self.state();
        let ports: Vec<_> = st.config.services.iter().filter_map(|s| s.port).collect();
        if ports.is_empty() {
            return;
        }
        let Ok(owners) = tokio::task::spawn_blocking(move || doctor::scan_many(ports)).await else {
            return;
        };
        for s in &st.config.services {
            if let Some(p) = s.port {
                let n = &st.nodes[&s.id];
                let Ok(_guard) = n.operation.try_lock() else {
                    continue;
                };
                let owner = owners.get(&p).cloned();
                let mut v = n.view.lock().unwrap();
                let detached = n.detached_born.load(Relaxed);
                if detached != 0 && owner.as_ref().is_none_or(|o| o.born != detached) {
                    n.detached_born.store(0, Relaxed);
                }
                if v.owner != owner {
                    if v.status == "Adopted" || matches!(v.action, "conflict" | "occupied") {
                        *v = View {
                            status: "Stopped",
                            ..Default::default()
                        };
                    }
                    v.owner = owner;
                    n.changed.store(true, Relaxed)
                }
                if v.status == "Stopped" && v.action != "occupied" {
                    if let Some(o) = v.owner.clone() {
                        if o.born != detached && doctor::matches_binary(s, &o) {
                            drop(v);
                            n.adopt(o)
                        } else {
                            v.action = "occupied";
                            let name = o.path.rsplit('/').next().unwrap_or(&o.path);
                            v.message = format!("Port {p} in use by {name} · PID {}", o.pid);
                            n.changed.store(true, Relaxed);
                        }
                    }
                }
            }
        }
    }
    async fn run(self: Arc<Self>, listener: Box<dyn EngineEventListener>) {
        use notify::Watcher;
        let (tx, mut rx) = tokio::sync::mpsc::channel(1);
        let path = self.path.clone();
        let watcher = notify::recommended_watcher(move |e: notify::Result<notify::Event>| {
            if e.is_ok_and(|e| e.paths.contains(&path)) {
                let _ = tx.try_send(());
            }
        });
        let _watcher = watcher
            .and_then(|mut watcher| {
                watcher.watch(
                    self.path.parent().unwrap(),
                    notify::RecursiveMode::NonRecursive,
                )?;
                Ok(watcher)
            })
            .map_err(|e| self.report(e.to_string()));
        let c = self.clone();
        tokio::spawn(async move {
            while rx.recv().await.is_some() {
                sleep(Duration::from_millis(150)).await;
                let _guard = c.config_lock.lock().await;
                match std::fs::read_to_string(&c.path) {
                    Ok(raw) if raw != c.state.read().unwrap().raw => {
                        if let Err(e) = c.apply(raw, false) {
                            c.report(e.to_string())
                        }
                    }
                    Err(e) => c.report(e.to_string()),
                    _ => c.report(String::new()),
                }
            }
        });
        let c = self.clone();
        tokio::spawn(async move {
            c.environment().await;
        });
        let c = self.clone();
        tokio::spawn(async move {
            loop {
                c.radar().await;
                c.sleep_idle(now()).await;
                sleep(Duration::from_secs(5)).await
            }
        });
        use tokio::signal::unix::{signal, SignalKind};
        let mut term = signal(SignalKind::terminate()).unwrap();
        let mut interrupt = signal(SignalKind::interrupt()).unwrap();
        let mut tick = 0;
        let mut timer = tokio::time::interval(Duration::from_millis(50));
        timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
              _=term.recv()=>{listener.event(EngineEvent::Quit,String::new());return},
              _=interrupt.recv()=>{listener.event(EngineEvent::Quit,String::new());return},
              _=timer.tick()=>{}
            }
            tick = (tick + 1) % 20;
            let mut changed = self.changed.swap(false, Relaxed);
            let mut dirty = vec![];
            {
                let st = self.state.read().unwrap();
                for (id, n) in &st.nodes {
                    changed |= n.changed.swap(false, Relaxed);
                    if tick == 0 {
                        changed |= n.traffic.lock().unwrap().tick()
                    }
                    if n.dirty.swap(false, Relaxed) {
                        dirty.push(id.clone())
                    }
                }
            }
            if changed {
                listener.event(EngineEvent::State, String::new())
            }
            for id in dirty {
                listener.event(EngineEvent::Log, id)
            }
        }
    }
}
#[uniffi::export(callback_interface)]
pub trait EngineEventListener: Send + Sync {
    fn event(&self, kind: EngineEvent, id: String);
}
#[derive(uniffi::Object)]
pub struct SwitchboardEngine {
    rt: tokio::runtime::Runtime,
    core: Arc<Core>,
}
#[uniffi::export]
impl SwitchboardEngine {
    #[uniffi::constructor]
    pub fn new(listener: Box<dyn EngineEventListener>) -> Arc<Self> {
        let path = std::env::var_os("SWITCHBOARD_CONFIG")
            .map(PathBuf::from)
            .unwrap_or_else(|| env_loader::home().join(".config/switchboard/config.toml"));
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let core = Arc::new(Core {
            path,
            state: RwLock::new(State {
                config: Config::parse(config::START).unwrap(),
                raw: String::new(),
                nodes: HashMap::new(),
            }),
            base: Default::default(),
            config_lock: Default::default(),
            error: Default::default(),
            proxy_error: Default::default(),
            closing: false.into(),
            changed: true.into(),
            client: proxy::pool(),
            proxy: Default::default(),
            seq: Default::default(),
        });
        {
            let _entered = rt.enter();
            let init = || -> Result<()> {
                std::fs::create_dir_all(core.path.parent().unwrap())?;
                if !core.path.exists() {
                    core.apply(config::START.into(), true)
                } else {
                    core.apply(std::fs::read_to_string(&core.path)?, false)
                }
            };
            if let Err(e) = init() {
                core.report(e.to_string())
            }
        }
        rt.spawn(core.clone().run(listener));
        Arc::new(Self { rt, core })
    }
    pub fn config(&self) -> String {
        std::fs::read_to_string(&self.core.path).unwrap_or_else(|_| self.core.state().raw)
    }
    pub fn example(&self) -> String {
        format!("{}{}", config::START, config::DEMO)
    }
    pub fn command(&self, action: String, id: String, value: String) -> String {
        let c = &self.core;
        if action == "quit" {
            c.closing.store(true, Relaxed)
        }
        self.rt
            .block_on(c.execute(&action, &id, &value))
            .err()
            .map(|e| e.to_string())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests;
