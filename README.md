<div align="center">

# Switchboard

**A native macOS menu-bar supervisor for local development stacks.**

Run databases, workers, Docker containers, and local servers in dependency order—without keeping a dozen Terminal tabs open.

![macOS 14+](https://img.shields.io/badge/macOS-14%2B-000000?logo=apple&logoColor=white)
![Swift 5.10+](https://img.shields.io/badge/Swift-5.10%2B-F05138?logo=swift&logoColor=white)
![Rust](https://img.shields.io/badge/Rust-Stable-000000?logo=rust&logoColor=white)
![UniFFI](https://img.shields.io/badge/Bridge-UniFFI-3B82F6)

</div>

---

Switchboard lives quietly in your macOS menu bar (`LSUIElement`—hidden from the Dock and `⌘Tab`) and pairs a **SwiftUI + AppKit** interface with an embedded **Rust** process supervisor over typed **UniFFI** bindings. Close the dashboard anytime and your services keep running; quit the app and managed process groups shut down cleanly in reverse dependency order.

## Highlights

- **1-Click Project Stacks & DAG Ordering** — Group services by project, launch independent siblings in parallel, and wait for readiness probes (`tcp_port`, `log_match`, `delay`, or `none`) before booting dependent services. Cancel a slow startup mid-flight or restart a single service without touching its dependencies.
- **`.localhost` Reverse Proxy with Wake-on-Request** — Route `http://<subdomain>.localhost:7070` to local services over IPv4 or IPv6 loopback (HTTP/1.1, cleartext HTTP/2, streaming responses, and WebSocket upgrades) with pooled upstream connections, live 60-second traffic sparklines (`req/s`, `p95`, `5xx`, active WebSockets), and optional `idle_timeout_mins` auto-sleep.
- **Port Radar & Process Adoption** — Continuously inspects listening TCP ports via Darwin `libproc`, resolves prefork servers to their master PID, and lets you **Adopt**, **Detach**, **Import as Service**, or **Kill** (with TOCTOU identity verification and `SIGTERM` → `SIGKILL` escalation). Includes built-in awareness for versioned Homebrew PostgreSQL clusters and stale `postmaster.pid` locks.
- **Fast ANSI Console** — Bounded ring buffers in Rust (5,000 lines / 2 MiB) and AppKit `NSTextView` (1,000 lines / 512 KiB) handle 100k-line bursts without freezing. Supports standard, 256-color, and 24-bit TrueColor ANSI codes, plain-text search & copy, stream filtering (`stdout`, `stderr`, `system`, `proxy`), and auto-pause/auto-resume follow on scroll.
- **Form Editor + Plain-Text TOML** — Add or edit services through a native SwiftUI sheet (with directory/env-file pickers and literal command fields) or edit `~/.config/switchboard/config.toml` directly in a plain-text editor with smart quotes/dashes disabled.
- **Native macOS Crash Alerts** — Receive macOS notifications when a running service exits unexpectedly while the dashboard is inactive; click the notification to jump straight to its console.

---

## Architecture

```mermaid
flowchart LR
    subgraph macOS["macos-app (SwiftUI + AppKit)"]
        MB["MenuBarExtra Popover"]
        DB["Overview, Console, Port Radar & Forms"]
        ED["Plain-Text CodeEditor & ANSI LogViewer"]
    end

    subgraph FFI["Typed UniFFI Boundary"]
        BR["uniffi::Record & uniffi::Enum"]
    end

    subgraph Core["rust-core (Tokio + Hyper + libproc)"]
        SUP["DAG Supervisor & Process Groups"]
        PRX["Dual-Stack Reverse Proxy & Idle Sleep"]
        DOC["Diagnostics, Env Loader & Postgres Helper"]
        RAD["Port Radar (C libproc Bridge)"]
        LOG["Bounded Log Ring Buffer"]
    end

    macOS <--> FFI <--> Core
```

---

## Quick Start

### Prerequisites
- **macOS 14.0+** (Sonoma or later)
- **Xcode** with Swift 5.10+
- **Rust** stable toolchain (`cargo`, `rustc`)

### Build & Run
```sh
git clone https://github.com/ScnaNner/Switchboard.git
cd Switchboard
make run
```

`make run` compiles the Rust static library, generates typed Swift/C UniFFI bindings, builds the app icon and release binary, ad-hoc signs `build/Switchboard.app`, and launches it in your menu bar.

### Try the Built-In Studio Demo
1. Click the **switches** icon in the menu bar and choose **Open dashboard**.
2. Click **Try the Studio example** to load a sample background worker and loopback Ruby HTTP server (uses ports `7070` and `8787`), then press `⌘S` to save.
3. Click the `studio.localhost:7070` link in the popover—or run:
   ```sh
   curl -H 'Host: studio.localhost' http://127.0.0.1:7070/
   ```
   Switchboard wakes the worker, waits for its log readiness match, starts the Ruby server, and serves the response automatically.

---

## Configuration

Switchboard creates `~/.config/switchboard/config.toml` on first launch and hot-reloads valid external edits. You can also isolate a test instance by setting `SWITCHBOARD_CONFIG=/path/to/config.toml` and running `build/Switchboard.app/Contents/MacOS/Switchboard --dashboard` (add `--console` to jump straight to the first service).

### Example `config.toml`

```toml
version = 1

[proxy]
enabled = true
listen_port = 7070
idle_timeout_mins = 15 # 0 disables idle auto-sleep

[[groups]]
id = "backend"
name = "Backend Stack"

[[services]]
id = "postgres"
group_id = "backend"
name = "PostgreSQL"
command = "postgres -D /opt/homebrew/var/postgresql@18"
port = 5432
auto_adopt = true
[services.readiness]
type = "tcp_port"
port = 5432
timeout_secs = 20

[[services]]
id = "redis"
group_id = "backend"
name = "Redis"
command = "redis-server"
port = 6379
[services.readiness]
type = "tcp_port"

[[services]]
id = "api"
group_id = "backend"
name = "API Server"
command = "npm run dev"
working_dir = "~/Projects/my-api"
env_file = ".env"
port = 3000
depends_on = ["postgres", "redis"]
[services.readiness]
type = "log_match"
pattern = "Listening on"
timeout_secs = 30
[services.proxy]
subdomain = "api"
wake_on_request = true
```

### Key Options
| Option | Details |
| :--- | :--- |
| `working_dir` / `env_file` | Defaults to `$HOME`. Login `zsh` environment loads once at startup; `.env` resolves relative to `working_dir`; inline `env = { ... }` overrides `.env`. |
| `readiness.type` | `none`, `tcp_port` (checks IPv4 & IPv6 loopback), `log_match` (regex), or `delay` (`delay_ms`). Default timeout: `30s`. |
| `stop_signal` / `stop_command` | Sends `SIGTERM` (or `SIGINT`) to the entire Unix process group (`killpg`), with optional `stop_command` and `stop_timeout_secs` before `SIGKILL`. |
| `auto_adopt` | Automatically adopts an existing listener whose executable matches the service command; manual **Detach** stays detached until you start/adopt again or the process changes. |
| `proxy.idle_timeout_mins` | Stops proxy-woken services after `N` minutes of inactivity (skipped while requests, WebSockets, or running dependents are active). |

> [!NOTE]
> **Port 80 URLs:** Switchboard binds only to loopback (`127.0.0.1` / `::1`) and never modifies system firewall rules. For port-free `http://api.localhost` URLs, configure a loopback-only `pf` redirect to your `listen_port`.

---

## Keyboard Shortcuts

| Shortcut | Action |
| :--- | :--- |
| `⌘1` | Open **Overview** |
| `⌘2` | Open **Port Radar** |
| `⌘,` | Open **Configuration** (`config.toml`) |
| `⌘N` | **Add Service** form |
| `⌘S` | Save configuration |
| `⌘F` | Filter console output |
| `⌘R` | Rescan listeners in Port Radar |
| `⌘D` / `⌘Q` | Open Dashboard / Quit (from menu bar popover) |

---

## Development & Verification

| Command | Description |
| :--- | :--- |
| `make bindings` | Build `librust_core.a` and regenerate Swift/C UniFFI bindings |
| `make build` | Build app icon, compile release Swift binary, and ad-hoc sign `build/Switchboard.app` |
| `make run` | Build and open `build/Switchboard.app` |
| `make test` | Run Rust unit & integration tests (temp dirs, local processes, ephemeral loopback ports) |
| `make swift-test` | Run XCTest suite (ANSI rendering, plain-text editors, console follow/eviction, UniFFI bridge) |
| `make previews` | Render light & dark UI layouts with sample data into `build/previews` |
| `make smoke` | Launch isolated app, edit config, wake demo route via proxy, check RSS & clean shutdown |

To stress-test the console with a 100,000-line output burst while the dashboard is open:
```sh
BURST=1 bash scripts/smoke.sh --dashboard
```

---

## Security & Trust Model

- **Local-only:** Switchboard makes no external network calls and binds its reverse proxy strictly to loopback.
- **Trusted configs only:** Service commands execute as your user via `/bin/zsh -c`, and local HTTP requests to `*.localhost` can wake services configured with `wake_on_request = true`. Only use configuration files you trust.
