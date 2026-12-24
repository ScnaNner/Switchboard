use super::*;
use std::collections::VecDeque;
#[derive(Clone, uniffi::Record)]
pub struct LogLine {
    seq: u64,
    time: u64,
    stream: String,
    pub text: String,
}
#[derive(Default)]
pub struct Logs {
    lines: VecDeque<LogLine>,
    bytes: usize,
    seq: u64,
    pub probe: Option<regex::Regex>,
    pub matched: bool,
    pub stale: bool,
    pub missing_pgdata: bool,
}
impl Logs {
    pub fn push(&mut self, stream: &'static str, mut text: String) {
        if text.len() > 16384 {
            text.truncate(text.floor_char_boundary(16384))
        }
        if self.probe.as_ref().is_some_and(|r| r.is_match(&text)) {
            self.matched = true;
            self.probe = None
        }
        if text.contains("postmaster.pid") && text.contains("already exists") {
            self.stale = true
        }
        if stream == "stderr"
            && text.contains("does not know where to find the server configuration file")
        {
            self.missing_pgdata = true;
        }
        self.seq += 1;
        self.bytes += text.len();
        self.lines.push_back(LogLine {
            seq: self.seq,
            time: now(),
            stream: stream.into(),
            text,
        });
        while self.lines.len() > 5000 || self.bytes > 2 * 1024 * 1024 {
            self.bytes -= self.lines.pop_front().unwrap().text.len()
        }
    }
    pub fn page(&self, after: u64) -> Vec<LogLine> {
        let mut bytes = 0;
        let mut batch: Vec<_> = self
            .lines
            .iter()
            .rev()
            .take(500)
            .take_while(|l| {
                bytes += l.text.len();
                l.seq > after && bytes < 262144
            })
            .cloned()
            .collect();
        batch.reverse();
        batch
    }
    pub fn clear(&mut self) {
        self.lines.clear();
        self.bytes = 0
    }
}
pub async fn read(mut pipe: impl tokio::io::AsyncRead + Unpin, n: Arc<Node>, stream: &'static str) {
    use tokio::io::AsyncReadExt;
    let mut buf = [0; 8192];
    let mut line = Vec::new();
    while let Ok(len) = pipe.read(&mut buf).await {
        if len == 0 {
            break;
        }
        for &b in &buf[..len] {
            if b == b'\n' || line.len() == 16384 {
                n.log(
                    stream,
                    String::from_utf8_lossy(&line)
                        .trim_end_matches('\r')
                        .to_owned(),
                );
                line.clear()
            }
            if b != b'\n' {
                line.push(b)
            }
        }
    }
    if !line.is_empty() {
        n.log(stream, String::from_utf8_lossy(&line).into_owned())
    }
}
#[cfg(test)]
impl Logs {
    pub fn len(&self) -> usize {
        self.lines.len()
    }
}
