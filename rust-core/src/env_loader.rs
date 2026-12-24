use super::*;
pub fn home() -> PathBuf {
    std::env::var_os("HOME").unwrap().into()
}
pub fn expand(p: &str) -> PathBuf {
    if p == "~" {
        home()
    } else if let Some(t) = p.strip_prefix("~/") {
        home().join(t)
    } else {
        p.into()
    }
}
pub async fn login() -> HashMap<String, String> {
    let mut vars: HashMap<_, _> = std::env::vars().collect();
    if let Ok(Ok(out)) = timeout(
        Duration::from_secs(8),
        tokio::process::Command::new("/bin/zsh")
            .kill_on_drop(true)
            .args(["-lic", r"printf '\0__SWITCHBOARD_ENV__\0'; /usr/bin/env -0"])
            .stdin(std::process::Stdio::null())
            .output(),
    )
    .await
    {
        merge_login(&mut vars, &out.stdout)
    }
    vars
}
pub fn merge_login(vars: &mut HashMap<String, String>, out: &[u8]) {
    let text = String::from_utf8_lossy(out);
    let Some((_, env)) = text.split_once("\0__SWITCHBOARD_ENV__\0") else {
        return;
    };
    for item in env.split('\0') {
        if let Some((k, v)) = item.split_once('=') {
            if !k.is_empty() && !k.contains('\n') {
                vars.insert(k.into(), v.into());
            }
        }
    }
}
impl Service {
    pub fn dir(&self) -> PathBuf {
        self.working_dir.as_deref().map(expand).unwrap_or_else(home)
    }
    pub fn dotenv(&self) -> Option<PathBuf> {
        self.env_file.as_deref().map(|f| self.dir().join(expand(f)))
    }
    pub fn shell(
        &self,
        cmd: &str,
        base: &HashMap<String, String>,
    ) -> Result<tokio::process::Command> {
        let mut c = tokio::process::Command::new("/bin/zsh");
        c.args(["-c", cmd])
            .process_group(0)
            .kill_on_drop(true)
            .current_dir(self.dir())
            .envs(base)
            .env("FORCE_COLOR", "1")
            .env("CLICOLOR_FORCE", "1")
            .stdin(std::process::Stdio::null());
        if let Some(f) = self.dotenv() {
            for entry in dotenvy::from_path_iter(f)? {
                let (k, v) = entry?;
                c.env(k, v);
            }
        }
        c.envs(&self.env);
        Ok(c)
    }
}
