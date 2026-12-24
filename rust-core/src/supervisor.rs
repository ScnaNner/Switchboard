use super::*;
use futures_util::future::join_all;
use std::process::Stdio;
use tokio::time::Instant;
impl Core {
    pub async fn environment(&self) -> &Arc<HashMap<String, String>> {
        self.base
            .get_or_init(|| async { Arc::new(env_loader::login().await) })
            .await
    }
    pub async fn execute(self: &Arc<Self>, action: &str, id: &str, value: &str) -> Result<()> {
        let ticket = self.seq.fetch_add(1, Relaxed) + 1;
        if action == "quit" {
            self.closing.store(true, Relaxed);
        }
        ensure!(
            !self.closing.load(Relaxed) || action == "quit",
            "Shutting down"
        );
        let st = self.state();
        match action {
            "save" => {
                let _guard = self.config_lock.lock().await;
                return self.apply(value.into(), true);
            }
            "scan" => {
                self.radar().await;
                return Ok(());
            }
            "quit" => {
                if let Some((_, task)) = self.proxy.lock().unwrap().take() {
                    task.abort()
                }
            }
            "clear" => {
                st.nodes
                    .get(id)
                    .context("Unknown service")?
                    .logs
                    .lock()
                    .unwrap()
                    .clear();
                return Ok(());
            }
            "stopAdopted" => {
                let s = st.config.get(id).context("Unknown service")?;
                let n = &st.nodes[id];
                let _guard = n.operation.lock().await;
                let view = n.view.lock().unwrap().clone();
                ensure!(
                    view.status == "Adopted" && view.token() == value,
                    "Listener changed. Review again."
                );
                let owner = view.owner.context("No owner")?;
                let port = s.port.context("Missing port")?;
                n.set("Stopping", owner.pid);
                let result = doctor::stop_adopted(port, &owner).await;
                if result.is_err() && doctor::scan(port).as_ref() == Some(&owner) {
                    n.adopt(owner);
                } else {
                    n.set("Stopped", 0);
                }
                n.log(
                    "system",
                    match &result {
                        Ok(()) => format!("Stopped {}", s.name),
                        Err(err) => err.to_string(),
                    },
                );
                return result;
            }
            "restart" => {
                let s = st.config.get(id).context("Unknown service")?;
                let node = &st.nodes[id];
                let _guard = node.operation.lock().await;
                ensure!(
                    matches!(node.status(), "Ready" | "Failed"),
                    "Cannot restart this service now"
                );
                self.stop(s, node, false).await;
            }
            "start" | "stop" | "startGroup" | "stopGroup" | "wake" => {}
            _ => {
                let s = st.config.get(id).context("Unknown service")?;
                let n = &st.nodes[id];
                let _guard = n.operation.lock().await;
                ensure!(
                    matches!(n.status(), "Failed" | "Stopped"),
                    "Refresh diagnostics"
                );
                if action == "kill" {
                    let v = n.view.lock().unwrap();
                    ensure!(
                        !v.owner
                            .as_ref()
                            .is_some_and(|o| o.pid == std::process::id() as i32),
                        "Cannot terminate Switchboard"
                    );
                }
                doctor::heal(s, n, action, value).await?;
                if action == "adopt" {
                    return Ok(());
                }
            }
        }
        let ids: std::collections::HashSet<_> = st
            .config
            .services
            .iter()
            .filter(|s| match action {
                "quit" => true,
                "startGroup" | "stopGroup" => s.group_id == id,
                _ => s.id == id,
            })
            .map(|s| s.id.clone())
            .collect();
        ensure!(!ids.is_empty() || action == "quit", "No matching services");
        let layers = st.config.layers(ids.clone())?;
        if matches!(action, "stop" | "stopGroup" | "quit") {
            for id in &ids {
                st.nodes[id].cancelled_through.fetch_max(ticket, Relaxed);
            }
            for layer in layers.iter().rev() {
                for s in layer {
                    if ids.contains(&s.id) {
                        let _guard = st.nodes[&s.id].operation.lock().await;
                        self.stop(s, &st.nodes[&s.id], action == "quit").await
                    }
                }
            }
            return Ok(());
        }
        if ids.len() == 1 {
            let target = &st.nodes[ids.iter().next().unwrap()];
            let mut v = target.view.lock().unwrap();
            if v.status == "Stopped" && target.cancelled_through.load(Relaxed) < ticket {
                v.status = "Waking";
                target.changed.store(true, Relaxed);
            }
        }
        let cancel_waking = || {
            for id in &ids {
                let node = &st.nodes[id];
                let mut view = node.view.lock().unwrap();
                if view.status == "Waking" {
                    *view = View {
                        status: "Stopped",
                        ..Default::default()
                    };
                    node.changed.store(true, Relaxed);
                }
            }
        };
        for layer in layers {
            // A dependency may have exited while another sibling was still probing.
            for s in &layer {
                if let Some(id) = s
                    .depends_on
                    .iter()
                    .find(|id| !matches!(st.nodes[*id].status(), "Ready" | "Adopted"))
                {
                    if st.nodes[id].cancelled_through.load(Relaxed) >= ticket {
                        cancel_waking();
                        bail!("Startup cancelled")
                    }
                    let message = format!("Dependency {id} is no longer ready");
                    for target in &ids {
                        let n = &st.nodes[target];
                        if n.cancelled_through.load(Relaxed) < ticket
                            && matches!(n.status(), "Stopped" | "Waking")
                        {
                            n.fail(message.clone(), "")
                        }
                    }
                    bail!("{message}")
                }
            }
            let results = join_all(
                layer
                    .iter()
                    .map(|s| self.start(s, &st.nodes[&s.id], action == "wake", ticket)),
            )
            .await;
            if let Some(i) = results.iter().position(|ok| !*ok) {
                let failed = &layer[i];
                let node = &st.nodes[&failed.id];
                let view = node.view.lock().unwrap().clone();
                if view.status == "Stopped"
                    || node.cancelled_through.load(Relaxed) >= ticket
                    || ids
                        .iter()
                        .all(|id| st.nodes[id].cancelled_through.load(Relaxed) >= ticket)
                {
                    cancel_waking();
                    bail!("Startup cancelled")
                }
                let msg = if view.message.is_empty() {
                    format!("{} did not start", failed.name)
                } else {
                    format!("{} · {}", failed.name, view.message)
                };
                for target in &ids {
                    let t = &st.nodes[target];
                    if t.cancelled_through.load(Relaxed) < ticket
                        && matches!(t.status(), "Stopped" | "Waking")
                    {
                        t.fail(format!("Dependency failed · {msg}"), "")
                    }
                }
                bail!("{msg}")
            }
        }
        Ok(())
    }
    async fn start(&self, s: &Service, n: &Arc<Node>, wake: bool, ticket: u64) -> bool {
        let _op = n.operation.lock().await;
        let config_guard = self.config_lock.lock().await;
        if self.closing.load(Relaxed)
            || n.cancelled_through.load(Relaxed) >= ticket
            || !self
                .state
                .read()
                .unwrap()
                .nodes
                .get(&s.id)
                .is_some_and(|current| Arc::ptr_eq(current, n))
        {
            return false;
        }
        if matches!(n.status(), "Ready" | "Adopted") {
            return true;
        }
        if wake && n.status() == "Failed" && n.attempt.load(Relaxed) >= ticket {
            return false;
        }
        n.detached_born.store(0, Relaxed);
        n.woken_by_proxy.store(wake, Relaxed);
        n.last_activity.store(now(), Relaxed);
        n.set("Starting", 0);
        drop(config_guard);
        let ok = self.launch(s, n, ticket).await;
        if let Err(e) = ok {
            n.fail(e.to_string(), "")
        }
        n.attempt.store(self.seq.load(Relaxed), Relaxed);
        matches!(n.status(), "Ready" | "Adopted")
    }
    async fn launch(&self, s: &Service, n: &Arc<Node>, ticket: u64) -> Result<()> {
        let env = loop {
            tokio::select! {
               env=self.environment()=>break env,
               _=sleep(Duration::from_millis(40))=>if self.closing.load(Relaxed)||n.cancelled_through.load(Relaxed)>=ticket{n.set("Stopped",0);return Ok(())}
            }
        };
        if doctor::diagnose(s, n, env, false) {
            return Ok(());
        }
        let probe = s.readiness.as_ref();
        {
            let mut logs = n.logs.lock().unwrap();
            logs.matched = false;
            logs.stale = false;
            logs.missing_pgdata = false;
            logs.probe = probe
                .filter(|p| p.kind == "log_match")
                .and_then(|p| p.pattern.as_ref())
                .map(|r| regex::Regex::new(r).unwrap())
        }
        let mut child = s
            .shell(&s.command, env)?
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let pid = child.id().unwrap() as i32;
        n.set("Starting", pid);
        n.log("system", format!("Starting {} · PID {pid}", s.name));
        let stdout = tokio::spawn(logs::read(
            child.stdout.take().unwrap(),
            n.clone(),
            "stdout",
        ));
        let stderr = tokio::spawn(logs::read(
            child.stderr.take().unwrap(),
            n.clone(),
            "stderr",
        ));
        let node = n.clone();
        let spec = s.clone();
        let base = env.clone();
        tokio::spawn(async move {
            let exit = child.wait().await;
            if node.status() == "Stopping" {
                return;
            }
            if doctor::alive(-pid) {
                unsafe {
                    libc::killpg(pid, libc::SIGKILL);
                }
            }
            let _ = timeout(Duration::from_millis(100), async {
                let _ = tokio::join!(stdout, stderr);
            })
            .await;
            {
                let mut v = node.view.lock().unwrap();
                if v.pid != pid || v.status == "Stopping" {
                    return;
                }
                v.status = "Exited";
            }
            if !doctor::diagnose(&spec, &node, &base, true) {
                node.fail(
                    format!(
                        "{} exited · {}",
                        spec.name,
                        exit.map(|x| x.to_string())
                            .unwrap_or_else(|e| e.to_string())
                    ),
                    "",
                )
            }
        });
        let started = Instant::now();
        let limit = Duration::from_secs(probe.and_then(|p| p.timeout_secs).unwrap_or(30));
        loop {
            if self.closing.load(Relaxed) || n.cancelled_through.load(Relaxed) >= ticket {
                self.stop(s, n, false).await;
                return Ok(());
            }
            if n.status() == "Failed" {
                return Ok(());
            }
            let ready = match probe.map(|p| p.kind.as_str()) {
                Some("log_match") => n.logs.lock().unwrap().matched,
                Some("tcp_port") => timeout(
                    Duration::from_millis(150),
                    proxy::connect_loopback(probe.unwrap().port.or(s.port).unwrap()),
                )
                .await
                .is_ok_and(|r| r.is_ok()),
                Some("delay") => {
                    started.elapsed()
                        >= Duration::from_millis(probe.unwrap().delay_ms.unwrap_or(1000))
                }
                _ => started.elapsed() >= Duration::from_millis(60),
            };
            if ready {
                let mut v = n.view.lock().unwrap();
                if v.status == "Starting" && doctor::alive(pid) {
                    v.status = "Ready";
                    n.changed.store(true, Relaxed);
                    return Ok(());
                }
            }
            if started.elapsed() >= limit {
                self.stop(s, n, false).await;
                bail!("Readiness timed out after {}s", limit.as_secs())
            }
            sleep(Duration::from_millis(35)).await
        }
    }
    async fn stop(&self, s: &Service, n: &Node, quit: bool) {
        n.woken_by_proxy.store(false, Relaxed);
        let view = n.view.lock().unwrap().clone();
        if view.status == "Adopted" {
            if !quit {
                n.detached_born
                    .store(view.owner.as_ref().map_or(0, |o| o.born), Relaxed);
                n.set("Stopped", 0)
            }
            return;
        }
        let pid = view.pid;
        if pid <= 1 {
            n.set("Stopped", 0);
            return;
        }
        n.set("Stopping", pid);
        let wait = Duration::from_secs(s.stop_timeout_secs.unwrap_or(10));
        if let Some(cmd) = &s.stop_command {
            if let Ok(mut c) = s
                .shell(cmd, self.environment().await)
                .and_then(|mut c| Ok(c.stdout(Stdio::null()).stderr(Stdio::null()).spawn()?))
            {
                let group = c.id().unwrap() as i32;
                if timeout(wait, c.wait()).await.is_err() {
                    unsafe {
                        libc::killpg(group, libc::SIGKILL);
                    }
                    let _ = c.wait().await;
                }
            }
        }
        let sig = if s.stop_signal.as_deref() == Some("SIGINT") {
            libc::SIGINT
        } else {
            libc::SIGTERM
        };
        // The postmaster coordinates shutdown of its own workers.
        let master = postgres::is_postgres(&doctor::executable(s))
            && s.port
                .and_then(doctor::scan)
                .is_some_and(|o| o.pid == pid && postgres::is_postgres(&o.path));
        unsafe {
            if master {
                libc::kill(pid, sig);
            } else {
                libc::killpg(pid, sig);
            }
        }
        let start = Instant::now();
        while doctor::alive(-pid) {
            if start.elapsed() >= wait {
                unsafe {
                    libc::killpg(pid, libc::SIGKILL);
                }
                break;
            }
            sleep(Duration::from_millis(40)).await
        }
        n.log("system", format!("Stopped {}", s.name));
        n.set("Stopped", 0)
    }
}

impl Core {
    pub async fn sleep_idle(&self, at: u64) {
        let cfg = self.state.read().unwrap().config.proxy.clone();
        let limit = u64::from(cfg.idle_timeout_mins) * 60000;
        if limit == 0 || !cfg.enabled {
            return;
        }
        let st = self.state();
        let Ok(layers) = st.config.layers(st.nodes.keys().cloned().collect()) else {
            return;
        };
        for s in layers.iter().rev().flatten() {
            let n = &st.nodes[&s.id];
            let Ok(_op) = n.operation.try_lock() else {
                continue;
            };
            if !n.woken_by_proxy.load(Relaxed)
                || n.status() != "Ready"
                || n.in_flight.load(Relaxed) > 0
                || n.traffic.lock().unwrap().ws > 0
                || at.saturating_sub(n.last_activity.load(Relaxed)) < limit
            {
                continue;
            }
            if st.config.services.iter().any(|other| {
                other.depends_on.contains(&s.id)
                    && !matches!(st.nodes[&other.id].status(), "Stopped" | "Failed")
            }) {
                continue;
            }
            n.log("system", "Idle timeout reached".into());
            self.stop(s, n, false).await;
        }
    }
}
