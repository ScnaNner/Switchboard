use super::*;
use std::os::unix::fs::PermissionsExt;
#[derive(uniffi::Record, Clone, Serialize, Default, PartialEq, Debug)]
pub struct OwnerSnapshot {
    pub pid: i32,
    pub path: String,
    pub born: u64,
}
extern "C" {
    fn listeners(
        ports: *const u16,
        count: i32,
        pids: *mut i32,
        paths: *mut u8,
        born: *mut u64,
        path_stride: i32,
    );
}
pub fn scan_many(mut ports: Vec<u16>) -> HashMap<u16, Owner> {
    ports.sort_unstable();
    ports.dedup();
    let count = ports.len();
    if count == 0 {
        return HashMap::new();
    }
    let mut paths = vec![0u8; count * 4096];
    let mut born = vec![0; count];
    let mut pids = vec![0; count];
    unsafe {
        listeners(
            ports.as_ptr(),
            count as i32,
            pids.as_mut_ptr(),
            paths.as_mut_ptr(),
            born.as_mut_ptr(),
            4096,
        )
    }
    ports
        .into_iter()
        .enumerate()
        .filter(|(i, _)| pids[*i] > 0)
        .map(|(i, p)| {
            let path = paths[i * 4096..(i + 1) * 4096]
                .split(|b| *b == 0)
                .next()
                .unwrap();
            (
                p,
                Owner {
                    pid: pids[i],
                    born: born[i],
                    path: String::from_utf8_lossy(path).into(),
                },
            )
        })
        .collect()
}
pub fn scan(port: u16) -> Option<Owner> {
    scan_many(vec![port]).remove(&port)
}
pub fn alive(pid: i32) -> bool {
    unsafe {
        libc::kill(pid, 0) == 0
            || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
    }
}
pub fn docker() -> bool {
    [
        "/var/run/docker.sock",
        "~/.orbstack/run/docker.sock",
        "~/.docker/run/docker.sock",
    ]
    .iter()
    .any(|p| std::os::unix::net::UnixStream::connect(env_loader::expand(p)).is_ok())
}
fn lock(s: &Service) -> PathBuf {
    s.dir()
        .join(s.env.get("PGDATA").map(String::as_str).unwrap_or("."))
        .join("postmaster.pid")
}
fn stale(s: &Service) -> Option<i32> {
    let f = lock(s);
    if !f.symlink_metadata().ok()?.is_file() {
        return None;
    }
    let pid = std::fs::read_to_string(f)
        .ok()?
        .lines()
        .next()?
        .parse::<i32>()
        .ok()?;
    (pid > 1 && !alive(pid)).then_some(pid)
}
pub fn executable(s: &Service) -> String {
    shlex::Shlex::new(&s.command).next().unwrap_or_default()
}
pub fn matches_binary(s: &Service, o: &Owner) -> bool {
    let bin = executable(s);
    s.auto_adopt
        && !o.path.is_empty()
        && std::path::Path::new(&o.path).file_name() == std::path::Path::new(&bin).file_name()
}
pub fn diagnose(s: &Service, n: &Node, base: &HashMap<String, String>, crash: bool) -> bool {
    if !s.dir().is_dir() {
        n.fail(format!("Missing directory · {}", s.dir().display()), "");
        return true;
    }
    if let Some(f) = s.dotenv() {
        if !f.is_file() {
            let example = f.with_file_name(".env.example");
            n.fail(
                format!("Missing {}", f.display()),
                if example.is_file() { "copy" } else { "" },
            );
            return true;
        }
    }
    if crash && n.logs.lock().unwrap().stale {
        if let Some(pid) = stale(s) {
            n.fail(format!("Stale {} · PID {pid}", lock(s).display()), "unlock");
            return true;
        }
    }
    if crash && n.logs.lock().unwrap().missing_pgdata {
        n.fail(
            "PostgreSQL needs a data directory. Add -D /path/to/data or set PGDATA.".into(),
            "",
        );
        return true;
    }
    let command = executable(s);
    let bin = command.as_str();
    if bin == "docker"
        && !docker()
        && !s.env.contains_key("DOCKER_HOST")
        && !base.contains_key("DOCKER_HOST")
    {
        n.fail("Docker daemon unavailable".into(), "docker");
        return true;
    }
    if crash
        && !matches!(
            bin,
            "export"
                | "exec"
                | "source"
                | "."
                | "cd"
                | "ulimit"
                | "eval"
                | "command"
                | "builtin"
                | "umask"
                | "if"
                | "for"
                | "while"
                | "until"
                | "case"
                | "function"
                | "echo"
                | "read"
                | "typeset"
                | "set"
                | "unset"
                | "alias"
                | "local"
                | "return"
                | "exit"
                | "trap"
                | "print"
                | "printf"
                | "true"
                | "false"
                | "test"
                | "[["
                | "!"
                | ":"
                | "pushd"
                | "popd"
                | "wait"
        )
        && !bin.starts_with(['(', '{'])
        && !bin.contains('=')
        && !s
            .env
            .get("PATH")
            .or(base.get("PATH"))
            .into_iter()
            .flat_map(|p| std::env::split_paths(p))
            .any(|d| {
                s.dir()
                    .join(d)
                    .join(bin)
                    .metadata()
                    .is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
            })
        && !s.dir().join(bin).is_file()
    {
        n.fail(format!("Check command and PATH · {bin}"), "");
        return true;
    }
    if let Some(port) = s.port {
        let o = scan(port);
        n.view.lock().unwrap().owner = o.clone();
        if let Some(o) = o {
            if !crash && matches_binary(s, &o) {
                n.adopt(o)
            } else {
                n.fail(
                    format!(
                        "Port {port} held by {} · PID {}",
                        o.path.rsplit('/').next().unwrap_or(""),
                        o.pid
                    ),
                    "conflict",
                )
            }
            return true;
        }
    }
    false
}
pub async fn heal(s: &Service, n: &Node, action: &str, token: &str) -> Result<()> {
    let view = n.view.lock().unwrap().clone();
    ensure!(token == view.token(), "Diagnostic changed. Review again.");
    match action {
        "adopt" | "kill" => {
            let o = view.owner.context("No owner")?;
            ensure!(
                matches!(view.action, "conflict" | "occupied")
                    && o.pid > 1
                    && o.pid != std::process::id() as i32
                    && scan(s.port.unwrap()).as_ref() == Some(&o),
                "Listener changed"
            );
            n.detached_born.store(0, Relaxed);
            if action == "adopt" {
                n.adopt(o);
                return Ok(());
            }
            terminate(s.port.unwrap(), &o).await?;
        }
        "copy" if view.action == "copy" => {
            let f = s.dotenv().unwrap();
            let mut src = std::fs::File::open(f.with_file_name(".env.example"))?;
            use std::os::unix::fs::OpenOptionsExt;
            let mut dst = std::fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .mode(0o600)
                .open(f)?;
            std::io::copy(&mut src, &mut dst)?;
        }
        "docker" if view.action == "docker" => {
            for app in ["OrbStack", "Docker"] {
                if tokio::process::Command::new("/usr/bin/open")
                    .args(["-a", app])
                    .status()
                    .await?
                    .success()
                {
                    break;
                }
            }
            for _ in 0..60 {
                if docker() {
                    break;
                }
                sleep(Duration::from_secs(1)).await
            }
        }
        "unlock" if view.action == "unlock" => {
            let pid = stale(s).context("Lock no longer stale")?;
            ensure!(
                view.message == format!("Stale {} · PID {pid}", lock(s).display()),
                "Lock changed"
            );
            std::fs::remove_file(lock(s))?;
        }
        _ => bail!("Refresh diagnostics"),
    }
    Ok(())
}
pub async fn terminate(port: u16, o: &Owner) -> Result<()> {
    for (sig, steps) in [(libc::SIGTERM, 50), (libc::SIGKILL, 10)] {
        ensure!(
            o.pid > 1 && o.pid != std::process::id() as i32 && scan(port).as_ref() == Some(o),
            "Listener changed. Refresh Port Radar."
        );
        ensure!(
            unsafe { libc::kill(o.pid, sig) } == 0,
            "Cannot signal process {}: {}",
            o.pid,
            std::io::Error::last_os_error()
        );
        for _ in 0..steps {
            sleep(Duration::from_millis(100)).await;
            if !alive(o.pid) {
                return Ok(());
            }
        }
    }
    bail!("Process {} did not exit", o.pid)
}
pub type Owner = OwnerSnapshot;

pub fn scan_all_listeners() -> Vec<(u16, Owner)> {
    use std::ffi::{c_void, CStr};
    type Rows = HashMap<u16, Owner>;
    extern "C" {
        #[link_name = "scan_all_listeners"]
        fn enumerate(
            visit: extern "C" fn(*mut c_void, u16, i32, u64, *const i8),
            context: *mut c_void,
        );
    }
    extern "C" fn visit(context: *mut c_void, port: u16, pid: i32, born: u64, path: *const i8) {
        // The synchronous C enumerator borrows this map and path only during the call.
        let rows = unsafe { &mut *context.cast::<Rows>() };
        // Match the oldest listener chosen by radar.c, retaining the first on ties.
        if rows.get(&port).is_some_and(|old| old.born <= born) {
            return;
        }
        rows.insert(
            port,
            Owner {
                pid,
                born,
                path: unsafe { CStr::from_ptr(path) }
                    .to_string_lossy()
                    .into_owned(),
            },
        );
    }
    let mut rows = Rows::new();
    unsafe { enumerate(visit, (&mut rows as *mut Rows).cast()) }
    let mut result: Vec<_> = rows.into_iter().collect();
    result.sort_unstable_by_key(|(p, _)| *p);
    result
}

pub async fn stop_adopted(port: u16, owner: &Owner) -> Result<()> {
    ensure!(
        owner.pid > 1 && owner.pid != std::process::id() as i32 && owner.born != 0,
        "Cannot verify listener identity"
    );
    let pg = postgres::is_postgres(&owner.path);
    if !postgres::stop_homebrew(port, owner).await? {
        ensure!(
            scan(port).as_ref() == Some(owner),
            "Listener changed. Refresh Port Radar."
        );
        let signal = if pg { libc::SIGINT } else { libc::SIGTERM };
        ensure!(
            unsafe { libc::kill(owner.pid, signal) } == 0,
            "Cannot stop process · {}",
            std::io::Error::last_os_error()
        );
    }
    for _ in 0..if pg { 1200 } else { 100 } {
        sleep(Duration::from_millis(100)).await;
        if !alive(owner.pid) {
            ensure!(
                scan(port).is_none(),
                "Port {port} is already in use again. Check the service manager."
            );
            return Ok(());
        }
    }
    bail!(
        "PID {} is still running. No forced shutdown was attempted.",
        owner.pid
    )
}
