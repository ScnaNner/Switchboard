use super::*;
use std::path::Path;
use tokio::process::Command;

pub fn is_postgres(path: &str) -> bool {
    Path::new(path).file_name().is_some_and(|p| p == "postgres")
}

fn formula(path: &str) -> Option<(&str, &str)> {
    for prefix in ["/opt/homebrew", "/usr/local"] {
        if let Some(rest) = path.strip_prefix(prefix) {
            let parts: Vec<_> = rest.split('/').collect();
            let name = match parts.as_slice() {
                ["", "Cellar", name, _, "bin", "postgres"]
                | ["", "opt", name, "bin", "postgres"] => *name,
                _ => return None,
            };
            let major = name.strip_prefix("postgresql@")?;
            return (!major.is_empty() && major.bytes().all(|b| b.is_ascii_digit()))
                .then_some((prefix, name));
        }
    }
    None
}

fn owns_cluster(pidfile: &str, pid: i32, port: u16) -> bool {
    let mut lines = pidfile.lines();
    lines.next().and_then(|v| v.parse().ok()) == Some(pid)
        && lines.nth(2).and_then(|v| v.parse().ok()) == Some(port)
}

#[uniffi::export]
pub fn postgres_command(port: u16, owner: doctor::OwnerSnapshot) -> Option<String> {
    let (prefix, name) = formula(&owner.path)?;
    let bin = format!("{prefix}/opt/{name}/bin/postgres");
    let data = format!("{prefix}/var/{name}");
    let pidfile = std::fs::read_to_string(format!("{data}/postmaster.pid")).ok()?;
    (owns_cluster(&pidfile, owner.pid, port)
        && std::fs::canonicalize(&bin).ok()? == std::fs::canonicalize(&owner.path).ok()?)
    .then(|| format!("{bin} -D {data}"))
}

fn job_matches(output: &str, pid: i32) -> bool {
    output
        .lines()
        .find_map(|line| line.trim().strip_prefix("pid = "))
        .and_then(|p| p.parse().ok())
        == Some(pid)
}

// KeepAlive would undo a direct signal. Only unload a user job with this exact master PID.
pub async fn stop_homebrew(port: u16, owner: &Owner) -> Result<bool> {
    let Some((prefix, name)) = formula(&owner.path) else {
        return Ok(false);
    };
    let job = format!("gui/{}/homebrew.mxcl.{name}", unsafe { libc::getuid() });
    let info = timeout(
        Duration::from_secs(4),
        Command::new("/bin/launchctl")
            .args(["print", &job])
            .kill_on_drop(true)
            .output(),
    )
    .await??;
    if !info.status.success() || !job_matches(&String::from_utf8_lossy(&info.stdout), owner.pid) {
        return Ok(false);
    }
    ensure!(
        doctor::scan(port).as_ref() == Some(owner),
        "PostgreSQL listener changed"
    );
    let stopped = timeout(
        Duration::from_secs(130),
        Command::new(format!("{prefix}/bin/brew"))
            .args(["services", "stop", name])
            .env("HOMEBREW_NO_AUTO_UPDATE", "1")
            .env("HOMEBREW_NO_ANALYTICS", "1")
            .kill_on_drop(true)
            .output(),
    )
    .await
    .context("Homebrew stop timed out")?
    .context("Cannot run brew services stop")?;
    ensure!(
        stopped.status.success(),
        "brew services stop {name} failed · {}",
        String::from_utf8_lossy(&stopped.stderr).trim()
    );
    Ok(true)
}

#[test]
fn service_identity() {
    assert_eq!(
        formula("/opt/homebrew/Cellar/postgresql@18/18.4/bin/postgres"),
        Some(("/opt/homebrew", "postgresql@18"))
    );
    assert!(formula("/usr/local/opt/postgresql@17/bin/postgres").is_some());
    assert!(formula("/usr/local/opt/postgresql@x/bin/postgres").is_none());
    assert!(job_matches("\tpid = 123\n", 123));
    assert!(!job_matches("pid = 1234\nother pid = 123", 123));
    let file = "123\n/data\n9876\n5432\n";
    assert!(owns_cluster(file, 123, 5432));
    assert!(!owns_cluster(file, 123, 5433));
    assert!(!owns_cluster(file, 124, 5432));
}
