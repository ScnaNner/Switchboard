use super::*;
use config::{GroupSnapshot, RouteSnapshot, ServiceSpec};

#[derive(uniffi::Enum)]
pub enum EngineEvent {
    State,
    Log,
    Quit,
}
#[derive(uniffi::Enum)]
pub enum ServiceStatus {
    Stopped,
    Waking,
    Starting,
    Ready,
    Adopted,
    Stopping,
    Failed,
    Exited,
}
#[derive(uniffi::Record)]
pub struct StatusSnapshot {
    pub state: ServiceStatus,
    pub pid: i32,
    pub owner: Option<doctor::OwnerSnapshot>,
    pub message: String,
    pub action: String,
}
#[derive(uniffi::Record)]
pub struct TrafficSnapshot {
    pub samples: Vec<u64>,
    pub errors: u64,
    pub ws: u32,
    pub p95: u64,
}
#[derive(uniffi::Record)]
pub struct ServiceSnapshot {
    pub id: String,
    pub name: String,
    pub group: String,
    pub token: String,
    pub port: Option<u16>,
    pub route: Option<RouteSnapshot>,
    pub view: StatusSnapshot,
    pub traffic: TrafficSnapshot,
}
#[derive(uniffi::Record)]
pub struct EngineSnapshot {
    pub groups: Vec<GroupSnapshot>,
    pub services: Vec<ServiceSnapshot>,
    pub proxy: config::Proxy,
    pub error: String,
    pub warning: String,
}
#[derive(uniffi::Record)]
pub struct DiscoveredListener {
    pub port: u16,
    pub owner: doctor::OwnerSnapshot,
    pub managed: bool,
}
#[derive(uniffi::Record)]
pub struct EditResult {
    pub raw: String,
    pub error: String,
}
impl From<View> for StatusSnapshot {
    fn from(v: View) -> Self {
        let state = match v.status {
            "Waking" => ServiceStatus::Waking,
            "Starting" => ServiceStatus::Starting,
            "Ready" => ServiceStatus::Ready,
            "Adopted" => ServiceStatus::Adopted,
            "Stopping" => ServiceStatus::Stopping,
            "Failed" => ServiceStatus::Failed,
            "Exited" => ServiceStatus::Exited,
            _ => ServiceStatus::Stopped,
        };
        Self {
            state,
            pid: v.pid,
            owner: v.owner,
            message: v.message,
            action: v.action.into(),
        }
    }
}

fn edit(
    raw: &str,
    original: &str,
    service: Option<ServiceSpec>,
    group: Option<GroupSnapshot>,
) -> Result<String> {
    let mut c = Config::parse(raw)?;
    if let Some(g) = group {
        c.groups.push(g)
    }
    if original.is_empty() {
        c.services.push(service.context("Missing service")?)
    } else {
        let i = c
            .services
            .iter()
            .position(|s| s.id == original)
            .context("Service no longer exists")?;
        if let Some(spec) = service {
            for s in &mut c.services {
                for dep in &mut s.depends_on {
                    if dep == original {
                        dep.clone_from(&spec.id)
                    }
                }
            }
            c.services[i] = spec;
        } else {
            c.services.remove(i);
        }
    }
    let text = toml::to_string_pretty(&c)?;
    Config::parse(&text)?;
    Ok(text)
}

#[uniffi::export]
impl SwitchboardEngine {
    pub fn parse_config(&self, raw: String) -> Option<Config> {
        Config::parse(&raw).ok()
    }
    pub fn edit_service(
        &self,
        raw: String,
        original: String,
        service: Option<ServiceSpec>,
        group: Option<GroupSnapshot>,
    ) -> EditResult {
        match edit(&raw, &original, service, group) {
            Ok(raw) => EditResult {
                raw,
                error: String::new(),
            },
            Err(e) => EditResult {
                raw,
                error: e.to_string(),
            },
        }
    }
    pub fn snapshot(&self) -> EngineSnapshot {
        let c = &self.core;
        let st = c.state.read().unwrap();
        let services = st
            .config
            .services
            .iter()
            .map(|s| {
                let n = &st.nodes[&s.id];
                let v = n.view.lock().unwrap().clone();
                ServiceSnapshot {
                    id: s.id.clone(),
                    name: s.name.clone(),
                    group: s.group_id.clone(),
                    token: v.token(),
                    port: s.port,
                    route: s.proxy.clone(),
                    view: v.into(),
                    traffic: n.traffic.lock().unwrap().snapshot(),
                }
            })
            .collect();
        EngineSnapshot {
            groups: st.config.groups.clone(),
            services,
            proxy: st.config.proxy.clone(),
            error: c.error.lock().unwrap().clone(),
            warning: c.proxy_error.lock().unwrap().clone(),
        }
    }
    pub fn logs(&self, id: String, after: u64) -> Vec<logs::LogLine> {
        self.core
            .state
            .read()
            .unwrap()
            .nodes
            .get(&id)
            .map(|n| n.logs.lock().unwrap().page(after))
            .unwrap_or_default()
    }
}

impl Core {
    fn managed(&self, owner: &Owner) -> bool {
        let pgid = unsafe { libc::getpgid(owner.pid) };
        owner.pid == std::process::id() as i32
            || self.state.read().unwrap().nodes.values().any(|n| {
                let v = n.view.lock().unwrap();
                v.pid > 1 && (v.pid == owner.pid || pgid == v.pid)
            })
    }
}
#[uniffi::export]
impl SwitchboardEngine {
    pub fn discover(&self) -> Vec<DiscoveredListener> {
        doctor::scan_all_listeners()
            .into_iter()
            .map(|(port, owner)| DiscoveredListener {
                port,
                managed: self.core.managed(&owner),
                owner,
            })
            .collect()
    }
    pub fn terminate_listener(&self, port: u16, owner: doctor::OwnerSnapshot) -> String {
        if self.core.managed(&owner)
            || !doctor::scan_all_listeners().contains(&(port, owner.clone()))
        {
            return "Listener changed or managed. Rescan and use service controls.".into();
        }
        self.rt
            .block_on(doctor::terminate(port, &owner))
            .err()
            .map(|e| e.to_string())
            .unwrap_or_default()
    }
}

#[test]
fn editor_round_trip() {
    let raw = format!("{}{}", config::START, config::DEMO);
    let mut worker = Config::parse(&raw).unwrap().services[0].clone();
    worker.id = "new-worker".into();
    worker.env.insert("TEST".into(), "quoted \"value\"".into());
    let raw = edit(&raw, "worker", Some(worker), None).unwrap();
    let c = Config::parse(&raw).unwrap();
    assert_eq!(c.services[1].depends_on, vec!["new-worker"]);
    assert!(edit(&raw, "new-worker", None, None).is_err());
    let raw = edit(&raw, "preview", None, None).unwrap();
    assert_eq!(Config::parse(&raw).unwrap().services.len(), 1);
}
