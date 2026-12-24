# Switchboard

A macOS menu-bar supervisor for local development. The SwiftUI app embeds a Rust library through UniFFI. Closing the dashboard keeps services running. Quit shuts down managed process groups in reverse dependency order.

## Run

Use macOS 14 or later, Xcode with Swift 5.10 or newer, and a current stable Rust toolchain. Run `make run` from this directory. The build creates a locally ad-hoc signed `build/Switchboard.app` for the host architecture. You can also open that bundle directly.

1. Click the switches icon in the menu bar and choose **Open dashboard**.
2. Choose **Try the Studio example** to review a worker and a loopback-only Ruby server. Save with ⌘S. The example requires Ruby and free ports 7070 and 8787.
3. Click the Studio URL in the menu panel or run the command below. The request waits for the worker and server to start. This command works even when a client does not resolve wildcard localhost names.

```sh
curl -H 'Host: studio.localhost' http://127.0.0.1:7070/
```

Open **Overview** (⌘1) to see your stacks, start or stop a stack, and open service routes. Select a service in the sidebar for its console and traffic details. Switch to **Port Radar** with ⌘2. Use ⌘F to filter output, ⌘R in Port Radar to rescan, and ⌘, for Configuration. The error counter opens timestamped proxy markers. The gear opens the plain-text TOML editor. Scroll up to pause following output and return to the bottom to resume. Search and Copy ignore terminal escape codes.

**Add Service** (⌘N) opens the service form. Select or create a group, choose a working directory and environment file, configure dependencies and a readiness probe, and optionally add a local route. **Review changes** prepares a TOML draft. Check it and press ⌘S to apply. The form rewrites TOML, which removes comments and custom formatting. Use the raw editor to retain them. **Edit** in the console opens the same form for updates or deletion.

Stop can cancel a pending start. Restart replaces just the selected service, leaving its dependencies running. The app can send macOS notifications for crashes when the dashboard is inactive. Click one to open that service’s logs.

## Configure

The app creates `~/.config/switchboard/config.toml` on first launch. To isolate a development instance, set `SWITCHBOARD_CONFIG` to an absolute file path and run the bundle executable directly. Use `--dashboard` to open Overview immediately, or `--dashboard --console` to start on the first service. Only use trusted configuration files. Commands run as your user through zsh. Local requests can start services with wake enabled.

- Each service needs a unique ID, a group ID, a name, and a foreground command. Relative env files resolve from the working directory, which defaults to your home directory. The login environment loads once. Service env overrides take precedence over the dotenv file.
- Stop a service before changing its definition. Invalid external edits leave the last valid configuration active. Save again after correcting the file.
- Readiness accepts `none`, `tcp_port`, `log_match` or `delay` with `delay_ms`. The default timeout is 30 seconds. Use an explicit probe when startup takes time. Siblings start in parallel within each dependency layer.
- Port Radar checks visible TCP listeners every five seconds. macOS permissions may hide other users’ processes. Adopt tracks an existing listener. Detach (−) leaves it running, as do group stop and Quit. Confirm Stop (■) to request shutdown of the same adopted PID without force-killing it. For a matching Homebrew PostgreSQL user job this runs `brew services stop postgresql@18` (using the installed major version), which also disables login startup. For standalone PostgreSQL this requests fast shutdown, disconnecting clients and rolling back active transactions. Opt in to `auto_adopt = true` to adopt a matching executable during scans or on start. Detach keeps that process separate until you start or adopt it again. A replacement process is eligible for automatic adoption. An occupied port is informational until a start fails. **Discovered on this Mac** shows the oldest visible listener per TCP port, so prefork workers share one entry with their parent. Import fills in the port and executable path. For versioned Homebrew PostgreSQL, Switchboard checks the default cluster’s postmaster PID and port before including the stable opt path and data directory. Subsequent starts run the server directly. Check the arguments and working directory before saving. A confirmed kill sends SIGTERM and waits five seconds. If the same process still owns the port, Switchboard rechecks its identity and sends SIGKILL.
- The proxy listens on IPv4 loopback and attempts IPv6 loopback. It can reach either kind of local upstream and pools ordinary HTTP connections. It accepts HTTP/1.1 and cleartext HTTP/2 and forwards HTTP/1.1, including streaming responses and WebSocket upgrades. The Configuration panel describes optional port 80 forwarding. No privileged firewall changes are made. Set `idle_timeout_mins` above zero to stop proxy-started services after inactivity. Active requests, WebSockets, and running dependents prevent idle shutdown. Zero disables idle shutdown.
- Traffic metrics cover 60 seconds. The p95 estimate uses the upper edge of a latency histogram bucket and includes startup time through response headers. The engine caps logs at 5,000 lines or 2 MiB per service. The dashboard reads only the selected service, at most 500 recent lines or 256 KiB per batch. It keeps up to 1,000 lines or 512 KiB of text. During bursts it inserts a skipped-line marker between the previous context and live tail.

## Verify

- `make bindings` builds the library and generates the Swift and C interface files.
- `make build` builds and signs the app. `make test` runs Rust tests using temporary files, local processes and ephemeral loopback ports.
- `make swift-test` checks macOS editing, ANSI output, console behavior and the typed service bridge.
- `make previews` renders light and dark layouts with sample data in `build/previews`.
- `make smoke` starts an isolated instance, edits its config, requests the demo route, reports resident memory in KiB, and checks process cleanup.
- After building, run `BURST=1 bash scripts/smoke.sh --dashboard` to add 100,000 lines of output with the window open. The smoke tests use the macOS Ruby executable.
