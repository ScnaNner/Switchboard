use super::*;
use serde::Deserialize;
use std::collections::HashSet;
pub const START: &str = r#"version = 1

[proxy]
enabled = true
listen_port = 7070
idle_timeout_mins = 0
"#;
pub const DEMO: &str = r#"
[[groups]]
id = "studio"
name = "Studio"

[[services]]
id = "worker"
group_id = "studio"
name = "Background worker"
command = "echo 'Worker online'; while true; do sleep 30; echo heartbeat; done"
[services.readiness]
type = "log_match"
pattern = "Worker online"

[[services]]
id = "preview"
name = "Preview server"
group_id = "studio"
command = "ruby -rsocket -e 's=TCPServer.new(%q{127.0.0.1},8787); loop { c=s.accept; begin; while (l=c.gets) && !l.strip.empty?; end; c.write(%Q{HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: text/plain\r\n\r\nHello from Switchboard!}); puts :served; rescue SystemCallError; ensure; c.close; end }'"
port = 8787
depends_on = ["worker"]
[services.readiness]
type = "tcp_port"
port = 8787
[services.proxy]
subdomain = "studio"
wake_on_request = true
"#;
#[derive(uniffi::Record, Clone, Serialize, Deserialize)]
pub struct Config {
    pub version: u8,
    #[serde(default)]
    pub proxy: Proxy,
    #[serde(default)]
    pub groups: Vec<GroupSnapshot>,
    #[serde(default)]
    pub services: Vec<Service>,
}
#[derive(uniffi::Record, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Proxy {
    pub enabled: bool,
    pub listen_port: u16,
    pub idle_timeout_mins: u32,
}
impl Default for Proxy {
    fn default() -> Self {
        Self {
            enabled: true,
            listen_port: 7070,
            idle_timeout_mins: 0,
        }
    }
}
#[derive(uniffi::Record, Clone, Serialize, Deserialize)]
pub struct GroupSnapshot {
    pub id: String,
    pub name: String,
}
#[derive(uniffi::Record, Clone, Serialize, Deserialize, PartialEq)]
pub struct ServiceSpec {
    pub id: String,
    pub name: String,
    pub group_id: String,
    pub command: String,
    pub port: Option<u16>,
    pub working_dir: Option<String>,
    pub env_file: Option<String>,
    #[serde(default)]
    pub env: HashMap<String, String>,
    pub stop_command: Option<String>,
    pub stop_signal: Option<String>,
    pub stop_timeout_secs: Option<u64>,
    #[serde(default)]
    pub depends_on: Vec<String>,
    pub readiness: Option<Probe>,
    pub proxy: Option<RouteSnapshot>,
    #[serde(default)]
    pub auto_adopt: bool,
}
#[derive(uniffi::Record, Clone, Serialize, Deserialize, PartialEq)]
pub struct Probe {
    #[serde(rename = "type")]
    pub kind: String,
    pub timeout_secs: Option<u64>,
    pub port: Option<u16>,
    pub pattern: Option<String>,
    pub delay_ms: Option<u64>,
}
#[derive(uniffi::Record, Clone, Serialize, Deserialize, PartialEq)]
pub struct RouteSnapshot {
    pub subdomain: String,
    #[serde(default)]
    pub wake_on_request: bool,
}
impl Config {
    pub fn parse(raw: &str) -> Result<Self> {
        let c: Self = toml::from_str(raw)?;
        ensure!(
            c.version == 1 && c.proxy.listen_port > 0,
            "Expected version 1 and a valid proxy port"
        );
        let mut groups = HashSet::new();
        let mut ids = HashSet::new();
        let mut hosts = HashSet::new();
        let hostname = regex::Regex::new(r"^[a-z0-9-]+(\.[a-z0-9-]+)*$")?;
        for g in &c.groups {
            ensure!(
                !g.id.is_empty() && groups.insert(&g.id),
                "Invalid or duplicate group {}",
                g.id
            )
        }
        for s in &c.services {
            ensure!(
                groups.contains(&s.group_id)
                    && !s.id.is_empty()
                    && ids.insert(&s.id)
                    && !s.command.trim().is_empty(),
                "Check service ID, group and command for {}",
                s.id
            );
            ensure!(
                s.port != Some(0)
                    && matches!(s.stop_signal.as_deref(), None | Some("SIGTERM" | "SIGINT"))
                    && s.stop_timeout_secs.unwrap_or(10) <= 3600,
                "Invalid port or shutdown options for {}",
                s.id
            );
            if let Some(r) = &s.proxy {
                ensure!(
                    s.port.is_some()
                        && (!c.proxy.enabled || s.port != Some(c.proxy.listen_port))
                        && hostname.is_match(&r.subdomain)
                        && hosts.insert(&r.subdomain),
                    "Invalid or duplicate route for {}",
                    s.id
                )
            }
            if let Some(p) = &s.readiness {
                ensure!(
                    p.timeout_secs.unwrap_or(30) <= 86400,
                    "Probe timeout too large"
                );
                match p.kind.as_str() {
                    "none" | "delay" => {}
                    "tcp_port" => ensure!(p.port.or(s.port).unwrap_or(0) > 0, "Missing TCP port"),
                    "log_match" => {
                        regex::Regex::new(p.pattern.as_deref().context("Missing pattern")?)?;
                    }
                    _ => bail!("Unknown readiness probe"),
                }
            }
        }
        c.layers(c.services.iter().map(|s| s.id.clone()).collect())?;
        Ok(c)
    }
    pub fn get(&self, id: &str) -> Option<&Service> {
        self.services.iter().find(|s| s.id == id)
    }
    pub fn layers(&self, mut todo: HashSet<String>) -> Result<Vec<Vec<Service>>> {
        let mut queue: Vec<_> = todo.iter().cloned().collect();
        while let Some(id) = queue.pop() {
            for dep in &self
                .get(&id)
                .with_context(|| format!("Missing dependency {id}"))?
                .depends_on
            {
                if todo.insert(dep.clone()) {
                    queue.push(dep.clone())
                }
            }
        }
        let mut out = vec![];
        while !todo.is_empty() {
            let layer: Vec<_> = self
                .services
                .iter()
                .filter(|s| todo.contains(&s.id) && s.depends_on.iter().all(|d| !todo.contains(d)))
                .cloned()
                .collect();
            ensure!(!layer.is_empty(), "Dependency cycle involving {todo:?}");
            for s in &layer {
                todo.remove(&s.id);
            }
            out.push(layer)
        }
        Ok(out)
    }
}
pub type Service = ServiceSpec;
