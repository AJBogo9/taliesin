//! `taliesin preview` as a real process: one preview per root, a clean death on SIGHUP, and a
//! save reaching the open tab.

use crate::support::{TempDir, taliesin};
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU16, Ordering};
use std::time::{Duration, Instant};

// ---------------------------------------------------------------------------------------
// one preview per root
// ---------------------------------------------------------------------------------------
//
// One preview per root, and a clean death when the terminal goes away.
//
// Two process-level behaviors the port-fallback in `bind_with_fallback` used to get
// wrong. Re-running `taliesin preview <root>` on a root that is *already* being
// previewed used to bind the next free port instead, so a forgotten preview stayed
// alive and every stacked instance kept its own watcher + kernel subtree re-executing
// the same files. Taking the port over instead keeps the invariant "one preview per
// root" and hands back the canonical URL. A preview of a *different* root is a
// legitimate second server, so that case must still fall back.
//
// Separately, SIGHUP (what a closing terminal tab sends) had no handler, so the
// default disposition hard-killed the process without running the teardown that reaps
// the kernel subtree: the exact leak `shutdown_signal` exists to prevent for
// SIGINT/SIGTERM.
//
// These go through the real binary (`CARGO_BIN_EXE_taliesin`): binding, signals and
// one server terminating another are not observable from a unit test.

fn port_is_free(port: u16) -> bool {
    TcpListener::bind(("127.0.0.1", port)).is_ok()
}

static NEXT_BAND: AtomicU16 = AtomicU16::new(0);

/// The floor of the port bands: well above the 4321 default, so a test never collides
/// with a real preview the developer has running, and below the ephemeral range the
/// kernel allocates outbound source ports from (`net.ipv4.ip_local_port_range`,
/// 32768-60999 by default on Linux). The bands used to start at 47,000, inside that
/// range, which is a standing hazard for any bind-then-release probe like
/// [`port_is_free`] — though it was *not* the cause of the flake below, which was
/// diagnosed separately and reproduced from 21,000 too.
const PORT_FLOOR: u16 = 21_000;

/// How far past its requested port a preview walks when that port is taken
/// (`serve/mod.rs`: `for p in port+1..=port+9`), so a slot has to be wider than this or
/// one test's preview lands on the ports `free_run` promised another.
const FALLBACK_SPAN: u16 = 9;

/// Ports reserved per test: the longest run any test asks for plus [`FALLBACK_SPAN`].
const SLOT: u16 = 16;

/// Ports reserved per band, i.e. per `free_run` caller.
const BAND: u16 = 128;

/// Bands per process-offset stride. Room for every band this binary allocates, with the
/// whole stride shifted per process — see [`free_run`].
const STRIDE: u16 = 640;

/// Find `count` consecutive free ports in a range no *other test in this binary* and no
/// *recent run of this binary* will touch.
///
/// Two separate isolation problems, both measured 2026-07-26 while chasing a ~1-in-15
/// flake in `a_port_holder_naming_another_process_does_not_get_it_signalled`:
///
/// 1. **Within a run.** These tests run in parallel, so each `free_run` caller gets its
///    own band, and the slot stride clears [`FALLBACK_SPAN`] so a preview walking its
///    fallback range cannot leave its own slot.
/// 2. **Across runs**, which is the pressure behind the flake. The bands were fixed, so
///    every run of the binary asked for the ports the previous run had just finished
///    with, and those are still encumbered: `wait_until_ready` polls with
///    `Connection: close` every 50 ms, so a port that served a preview is left carrying
///    dozens of TIME-WAIT sockets (48 of them on the captured failure). The range is
///    therefore shifted by pid, so consecutive runs land somewhere else.
///
/// The shifted range stays below the ephemeral floor (32768 by default on Linux), so the
/// kernel never hands one of these ports out as an outbound source port either.
///
/// **None of this makes a returned port *acquired*.** [`port_is_free`] binds and releases,
/// so every port here has only been peeked at, and a caller that binds it later can still
/// lose. Shifting the range cut the flake but did not remove it (4 in 60); only
/// [`spawn_liar`] acquiring its own port did (0 in 80). A caller that must *hold* a port
/// should bind it itself.
fn free_run(count: u16) -> u16 {
    assert!(
        SLOT > FALLBACK_SPAN + count,
        "a slot must hold a {count}-port run plus the preview's {FALLBACK_SPAN}-port \
         fallback walk, or bands stop isolating tests"
    );
    let band = NEXT_BAND.fetch_add(1, Ordering::SeqCst);
    let run_offset = (std::process::id() as u16 % 16) * STRIDE;
    let start = PORT_FLOOR + run_offset + band * BAND;
    for base in (start..start + BAND).step_by(SLOT as usize) {
        if (0..count).all(|i| port_is_free(base + i)) {
            return base;
        }
    }
    panic!("no free port run available in band {band}");
}

/// A spawned preview that is always reaped, even when an assertion panics, since a
/// leaked dev server is precisely the failure these tests exist to prevent.
struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Server {
    fn spawn(path: &Path, port: u16) -> Server {
        let child = taliesin()
            .arg("preview")
            .arg(path)
            .arg(port.to_string())
            // The preview clears the screen and streams a banner; keep the test output
            // clean and make sure a full pipe can never block the child.
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn preview");
        Server(child)
    }

    fn pid(&self) -> u32 {
        self.0.id()
    }

    fn exited_within(&mut self, dur: Duration) -> Option<ExitStatus> {
        let deadline = Instant::now() + dur;
        while Instant::now() < deadline {
            match self.0.try_wait().expect("try_wait") {
                Some(status) => return Some(status),
                None => std::thread::sleep(Duration::from_millis(50)),
            }
        }
        None
    }
}

/// Wait until the preview *answers*, not merely until the port accepts. A connect
/// succeeds from the listen backlog as soon as the socket is bound, which is before
/// `axum::serve` is racing `shutdown_signal`, so a signal sent on the strength of a
/// bare connect can land while SIGHUP still has its default disposition. Getting a
/// reply proves the select loop is running and the handlers are installed.
fn wait_until_ready(port: u16, dur: Duration) -> bool {
    let deadline = Instant::now() + dur;
    while Instant::now() < deadline {
        if let Some(body) = http_get(port, "/__taliesin")
            && serde_json::from_str::<serde_json::Value>(&body).is_ok_and(|v| !v["pid"].is_null())
        {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

/// Minimal loopback HTTP/1.1 GET; returns the response body. The crate has no HTTP
/// client dependency and this needs one request, so hand-roll it.
fn http_get(port: u16, path: &str) -> Option<String> {
    let mut sock = TcpStream::connect(("127.0.0.1", port)).ok()?;
    sock.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    sock.write_all(
        format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n").as_bytes(),
    )
    .ok()?;
    let mut raw = String::new();
    sock.read_to_string(&mut raw).ok()?;
    let (_head, body) = raw.split_once("\r\n\r\n")?;
    Some(body.to_string())
}

fn write_site(dir: &Path) {
    fs::write(dir.join("_site.yml"), "title: Book\n").unwrap();
    fs::write(dir.join("index.tmd"), "---\ntitle: Home\n---\n\nProse.\n").unwrap();
}

/// The identity endpoint is what lets a second launch tell "this root is already being
/// previewed" from "some other server owns that port", so it must report the canonical
/// root it is serving and its own pid.
#[test]
fn identity_endpoint_reports_the_served_root_and_pid() {
    let dir = TempDir::new();
    write_site(&dir);
    let port = free_run(1);

    let server = Server::spawn(&dir, port);
    assert!(
        wait_until_ready(port, Duration::from_secs(30)),
        "preview never came up on {port}"
    );

    let body = http_get(port, "/__taliesin").expect("identity request");
    let json: serde_json::Value = serde_json::from_str(&body)
        .unwrap_or_else(|e| panic!("identity body was not JSON: {e}\n{body}"));

    let canonical = fs::canonicalize(&dir).unwrap();
    assert_eq!(
        json["root"].as_str().map(Path::new),
        Some(canonical.as_path()),
        "identity reports the canonical root it serves: {json}"
    );
    assert_eq!(
        json["pid"].as_u64(),
        Some(server.pid() as u64),
        "identity reports its own pid: {json}"
    );
}

/// The regression: a second preview of the same root must take the port over, leaving
/// exactly one server, rather than stacking on the next free port.
#[test]
fn second_preview_of_the_same_root_takes_over_the_port() {
    let dir = TempDir::new();
    write_site(&dir);
    let port = free_run(2);

    let mut first = Server::spawn(&dir, port);
    assert!(
        wait_until_ready(port, Duration::from_secs(30)),
        "first preview never came up on {port}"
    );

    let _second = Server::spawn(&dir, port);

    let status = first
        .exited_within(Duration::from_secs(30))
        .expect("the first preview is terminated by the second");
    assert_eq!(
        status.code(),
        Some(0),
        "the replaced preview shuts down gracefully (so it reaps its kernel), got {status:?}"
    );

    assert!(
        wait_until_ready(port, Duration::from_secs(30)),
        "the second preview holds the canonical port {port}"
    );
    assert!(
        port_is_free(port + 1),
        "the second preview took the port over instead of falling back to {}",
        port + 1
    );
}

/// The guard on the takeover: a *different* root is a legitimate concurrent preview, so
/// the historical next-free-port fallback must survive unchanged.
#[test]
fn preview_of_a_different_root_still_falls_back_to_the_next_port() {
    let one = TempDir::new();
    let two = TempDir::new();
    write_site(&one);
    write_site(&two);
    let port = free_run(2);

    let mut first = Server::spawn(&one, port);
    assert!(
        wait_until_ready(port, Duration::from_secs(30)),
        "first preview never came up on {port}"
    );

    let _second = Server::spawn(&two, port);
    assert!(
        wait_until_ready(port + 1, Duration::from_secs(30)),
        "a preview of another root falls back to {}",
        port + 1
    );
    assert!(
        first.exited_within(Duration::from_secs(2)).is_none(),
        "a preview of another root is left running"
    );
}

/// SIGHUP is what a closing terminal tab delivers. Without a handler the default
/// disposition kills the process outright, skipping the teardown that reaps the kernel
/// subtree; a graceful shutdown exits 0 instead of dying by signal.
#[test]
fn sighup_shuts_down_gracefully_rather_than_killing_the_process() {
    let dir = TempDir::new();
    write_site(&dir);
    let port = free_run(1);

    let mut server = Server::spawn(&dir, port);
    assert!(
        wait_until_ready(port, Duration::from_secs(30)),
        "preview never came up on {port}"
    );

    // SAFETY: `kill` on a pid this test owns and has not yet reaped.
    unsafe { libc::kill(server.pid() as libc::pid_t, libc::SIGHUP) };

    let status = server
        .exited_within(Duration::from_secs(30))
        .expect("SIGHUP shuts the preview down");
    assert_eq!(
        status.code(),
        Some(0),
        "SIGHUP runs the graceful path (exit 0); dying by signal {:?} leaks the kernel subtree",
        status.signal()
    );
}

/// Hold a port and answer the identity probe with whatever we like — any local user can
/// bind a loopback port, so the probe's answer is untrusted input. Returns the port it
/// actually acquired.
///
/// **It binds first and reports second, rather than being handed a port.** A port from
/// [`free_run`] has only been *peeked* at (bound and released), and this is the caller
/// that binds last, so it was the one that lost the peek-then-bind race: a ~1-in-15 flake
/// whose captured failure showed the port carrying 48 TIME-WAIT sockets from the previous
/// run's polling. Narrowing that window kept the flake (4 in 60 with the range shifted per
/// process); closing it is what removes it. Same lesson as `Kernel::start_with_retry`:
/// a free-port *peek* is not an acquisition, so acquire and then report.
fn spawn_liar(band_base: u16, root: &Path, claimed_pid: i32) -> u16 {
    // The successor has to be free too — that is where the preview must land — but only
    // the liar's own port needs to be *held*, and an unusable successor just moves the
    // search along instead of failing the test.
    let (listener, port) = (band_base..band_base + SLOT)
        .find_map(|p| {
            let l = TcpListener::bind(("127.0.0.1", p)).ok()?;
            port_is_free(p + 1).then_some((l, p))
        })
        .unwrap_or_else(|| {
            panic!("no bindable port with a free successor in slot {band_base}..+{SLOT}")
        });
    let body = format!(
        "{{\"root\":\"{}\",\"pid\":{claimed_pid},\"version\":\"0.2.0\"}}",
        root.display()
    );
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { break };
            let _ = s.read(&mut [0u8; 1024]);
            let _ = s.write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\
                     Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            );
        }
    });
    port
}

/// The takeover signals a pid it learned over a socket, so the pid is untrusted: a port
/// holder that names *someone else's* process must not get that process killed. The
/// answer is checked against the OS before anything is signalled.
#[test]
fn a_port_holder_naming_another_process_does_not_get_it_signalled() {
    let dir = TempDir::new();
    write_site(&dir);
    let band_base = free_run(2);

    // A process of ours that must survive. `sleep` is not a taliesin preview, which is
    // exactly what the out-of-band check catches.
    let mut bystander = Command::new("sleep")
        .arg("300")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn bystander");
    let port = spawn_liar(
        band_base,
        &fs::canonicalize(&dir).unwrap(),
        bystander.id() as i32,
    );

    let _preview = Server::spawn(&dir, port);
    assert!(
        wait_until_ready(port + 1, Duration::from_secs(60)),
        "the preview steps past a port it could not verify, landing on {}",
        port + 1
    );

    let alive = bystander.try_wait().expect("try_wait").is_none();
    let _ = bystander.kill();
    let _ = bystander.wait();
    assert!(
        alive,
        "a process named by an unverified port holder was sent SIGTERM"
    );
}

/// Running this same binary is not the same as holding the port. The check compared only
/// `/proc/<pid>/exe`, so a holder could name ANY process of this binary (the author's own
/// `taliesin lsp`, a preview of another project) and have it terminated (audit 2026-09-24,
/// Part H). The pid is signalled only if it owns the socket listening on the probed port.
#[test]
fn a_port_holder_naming_another_taliesin_process_does_not_get_it_signalled() {
    let dir = TempDir::new();
    write_site(&dir);
    let band_base = free_run(2);

    // A process of this very binary that holds no port: an idle LSP server, kept waiting by
    // a stdin this test holds open.
    let mut bystander = taliesin()
        .arg("lsp")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn lsp");
    let port = spawn_liar(
        band_base,
        &fs::canonicalize(&dir).unwrap(),
        bystander.id() as i32,
    );

    let _preview = Server::spawn(&dir, port);
    assert!(
        wait_until_ready(port + 1, Duration::from_secs(60)),
        "the preview steps past a port whose holder it could not verify, landing on {}",
        port + 1
    );

    let alive = bystander.try_wait().expect("try_wait").is_none();
    let _ = bystander.kill();
    let _ = bystander.wait();
    assert!(
        alive,
        "a taliesin process that does not hold the port was sent SIGTERM on a holder's say-so"
    );
}

/// What the preview says about its start (the project's own diagnostics, and the port it
/// fell back to) prints AFTER the banner. On a terminal the banner opens with a screen
/// clear, which pushed every line printed before it into the scrollback, so a `_site.yml`
/// typo and "port N in use; using M" were printed and then wiped from view (audit
/// 2026-09-24, WP2 residual). The clear is off when stderr is a pipe, which is what makes
/// the order visible here.
#[test]
fn startup_findings_print_after_the_banner() {
    let dir = TempDir::new();
    fs::write(dir.join("_site.yml"), "title: Book\ntitel: typo\n").unwrap();
    fs::write(dir.join("index.tmd"), "---\ntitle: Home\n---\n\nProse.\n").unwrap();
    // Something that is not a preview holds the requested port, so the preview falls back.
    // Acquired, then its successor checked, exactly as `spawn_liar` does: a port
    // `free_run` returns has only been peeked at, and binding it afterwards lost that race
    // under a parallel run (AddrInUse on the holder).
    let band_base = free_run(2);
    let (_holder, port) = (band_base..band_base + SLOT)
        .find_map(|p| {
            let l = TcpListener::bind(("127.0.0.1", p)).ok()?;
            port_is_free(p + 1).then_some((l, p))
        })
        .unwrap_or_else(|| {
            panic!("no bindable port with a free successor in slot {band_base}..+{SLOT}")
        });
    let log = dir.join("stderr.log");
    let child = taliesin()
        .arg("preview")
        .arg(&dir)
        .arg(port.to_string())
        .stdout(Stdio::null())
        .stderr(fs::File::create(&log).unwrap())
        .spawn()
        .expect("spawn preview");
    let server = Server(child);
    assert!(
        wait_until_ready(port + 1, Duration::from_secs(30)),
        "the preview never came up on {}",
        port + 1
    );
    drop(server);
    let text = fs::read_to_string(&log).unwrap();
    let at = |needle: &str| {
        text.lines()
            .position(|l| l.contains(needle))
            .unwrap_or_else(|| panic!("no line mentions {needle:?}:\n{text}"))
    };
    let banner = at("taliesin");
    assert!(
        at("titel") > banner,
        "the config typo prints after the banner:\n{text}"
    );
    assert!(
        at("in use") > banner,
        "the port fallback prints after the banner:\n{text}"
    );
}

/// The takeover says so after the banner too: printed from inside the bind, before the
/// banner's screen clear, "replacing an existing preview" went into the scrollback with the
/// other startup lines (audit 2026-09-24, WP11 residual).
#[test]
fn a_takeover_prints_after_the_banner() {
    let dir = TempDir::new();
    write_site(&dir);
    let port = free_run(2);
    let mut first = Server::spawn(&dir, port);
    assert!(
        wait_until_ready(port, Duration::from_secs(30)),
        "first preview never came up on {port}"
    );
    let log = dir.join("stderr.log");
    let child = taliesin()
        .arg("preview")
        .arg(&dir)
        .arg(port.to_string())
        .stdout(Stdio::null())
        .stderr(fs::File::create(&log).unwrap())
        .spawn()
        .expect("spawn preview");
    let second = Server(child);
    first
        .exited_within(Duration::from_secs(30))
        .expect("the first preview is replaced");
    assert!(
        wait_until_ready(port, Duration::from_secs(30)),
        "the second preview holds {port}"
    );
    drop(second);
    let text = fs::read_to_string(&log).unwrap();
    let at = |needle: &str| {
        text.lines()
            .position(|l| l.contains(needle))
            .unwrap_or_else(|| panic!("no line mentions {needle:?}:\n{text}"))
    };
    assert!(
        at("replacing an existing preview") > at("taliesin"),
        "the takeover prints after the banner:\n{text}"
    );
}

// ---------------------------------------------------------------------------------------
// a save reaches the open tab
// ---------------------------------------------------------------------------------------
//
// The time from saving a page to its open tab receiving the change, end to end: the real
// `taliesin preview` binary, its file watcher, the re-render and the diff, and a websocket
// client reading the ops the way the browser's does. The instrument behind the guide's
// "save to the open tab" row (`docs/guide/using/choosing.tmd`), measured on the same post
// `tools/live-edit-bench` times the render and diff of. Run it in release to reproduce that
// figure:
//
// ```sh
// cargo test --release -p taliesin-server --test it -- --nocapture preview::a_save_reaches
// ```
//
// The times are printed, not asserted: a wall clock measures the machine. What is asserted
// is that every save reaches the tab, whether the editor writes the file in place or
// renames a temp file over it, and that a save of a script a page imports reaches it as a
// reload, since a browser keeps a module for the life of the page that loaded it.

/// The post `tools/live-edit-bench` measures, inside its project.
const PAGE: &str = "posts/em-algorithm/index.tmd";

/// Saves per style.
const SAVES: usize = 9;

fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap().flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if matches!(name.as_ref(), "_site" | "_freeze") || name.starts_with('.') {
            continue;
        }
        let (src, dst) = (entry.path(), to.join(&*name));
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&src, &dst);
        } else {
            fs::copy(&src, &dst).unwrap();
        }
    }
}

/// A project of `{js}` pages and the modules they import, written into `dir`: post `a`
/// imports `a-mod.js`, which imports `a-dep.js`; post `b` imports `b-mod.js`; the listing
/// imports nothing. Beside post `a` sits a Node test of its module, which no page imports.
/// No `{python}` cell, so a preview of it needs no kernel.
fn js_project(dir: &Path) {
    for (path, text) in [
        ("_site.yml", "title: T\n"),
        (
            "index.tmd",
            "---\ntitle: Home\nlisting:\n  contents: posts\n---\n\nPosts.\n",
        ),
        (
            "posts/a/index.tmd",
            "---\ntitle: A\n---\n\nProse of A.\n\n```{js}\nconst m = await import(\"./a-mod.js\");\n```\n",
        ),
        (
            "posts/a/a-mod.js",
            "import { dep } from \"./a-dep.js\";\nexport const word = dep;\n",
        ),
        ("posts/a/a-dep.js", "export const dep = \"a\";\n"),
        (
            "posts/a/_a.test.mjs",
            "import { word } from \"./a-mod.js\";\n",
        ),
        (
            "posts/b/index.tmd",
            "---\ntitle: B\n---\n\n```{js}\nconst m = await import(\"./b-mod.js\");\n```\n",
        ),
        ("posts/b/b-mod.js", "export const word = \"b\";\n"),
    ] {
        let path = dir.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
}

/// A spawned preview, always reaped.
struct Preview(Child);

impl Drop for Preview {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The port the preview's banner names, once it has printed it.
fn port_from(log: &Path) -> Option<u16> {
    let text = fs::read_to_string(log).ok()?;
    let at = text.find("http://127.0.0.1:")? + "http://127.0.0.1:".len();
    let digits: String = text[at..]
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

/// `taliesin preview <target>` on any free port, logging to `log` (outside the project, so
/// the log's own writes are no save), and the port it bound. With `no_exec` its code cells
/// render as source, `{js}` cells included, so its pages load no module at all.
fn start(target: &Path, log: &Path, no_exec: bool) -> (Preview, u16) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_taliesin"));
    command.arg("preview").arg(target).arg("0");
    if no_exec {
        command.arg("--no-exec");
    } else {
        command.env_remove("TALIESIN_NO_EXEC");
    }
    let child = command
        .env("TALIESIN_NO_CLEAR", "1")
        .stdout(Stdio::null())
        .stderr(fs::File::create(log).unwrap())
        .spawn()
        .expect("spawn preview");
    let preview = Preview(child);
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(port) = port_from(log) {
            return (preview, port);
        }
        assert!(
            Instant::now() < deadline,
            "the preview never printed its port"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A websocket to `path` (a page's live channel), handshake done, as the browser opens it.
fn connect(port: u16, path: &str) -> TcpStream {
    let mut sock = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    write!(
        sock,
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: http://127.0.0.1:{port}\r\n\
         Upgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Version: 13\r\n\
         Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n"
    )
    .unwrap();
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        sock.read_exact(&mut byte).expect("handshake");
        head.push(byte[0]);
    }
    assert!(
        head.starts_with(b"HTTP/1.1 101"),
        "{}",
        String::from_utf8_lossy(&head)
    );
    sock
}

/// The next text message on `sock`, or `None` when none arrives within `wait`. Server
/// frames are unmasked; a message may span continuation frames.
fn next_text(sock: &mut TcpStream, wait: Duration) -> Option<String> {
    sock.set_read_timeout(Some(wait)).unwrap();
    let mut message = Vec::new();
    loop {
        let mut head = [0u8; 2];
        sock.read_exact(&mut head).ok()?;
        let len = match head[1] & 0x7f {
            126 => {
                let mut b = [0u8; 2];
                sock.read_exact(&mut b).ok()?;
                u64::from(u16::from_be_bytes(b))
            }
            127 => {
                let mut b = [0u8; 8];
                sock.read_exact(&mut b).ok()?;
                u64::from_be_bytes(b)
            }
            n => u64::from(n),
        };
        let mut payload = vec![0u8; usize::try_from(len).unwrap()];
        sock.read_exact(&mut payload).ok()?;
        match head[0] & 0x0f {
            0 | 1 => message.extend(payload),
            8 => return None,
            _ => continue, // ping, pong
        }
        if head[0] & 0x80 != 0 {
            return Some(String::from_utf8_lossy(&message).into_owned());
        }
    }
}

/// Whether a message changes the page body: what the client repaints on.
fn is_op(message: &str) -> bool {
    ["update", "insert", "remove", "set_meta", "full_render"]
        .iter()
        .any(|t| message.contains(&format!("\"type\":\"{t}\"")))
}

/// Whether a message tells the tab to reload.
fn is_reload(message: &str) -> bool {
    message == r#"{"type":"reload"}"#
}

/// Read until `quiet` passes with nothing arriving.
fn settle(sock: &mut TcpStream, quiet: Duration) {
    while next_text(sock, quiet).is_some() {}
}

/// Whether a `reload` arrives on `sock` within `wait`, passing over any other message.
fn reload_within(sock: &mut TcpStream, wait: Duration) -> bool {
    let deadline = Instant::now() + wait;
    while let Some(left) = deadline
        .checked_duration_since(Instant::now())
        .filter(|left| !left.is_zero())
    {
        match next_text(sock, left) {
            Some(message) if is_reload(&message) => return true,
            Some(_) => {}
            None => return false,
        }
    }
    false
}

/// How many `reload`s arrive on `sock` before `quiet` passes with nothing arriving.
fn reloads_until_quiet(sock: &mut TcpStream, quiet: Duration) -> usize {
    let mut reloads = 0;
    while let Some(message) = next_text(sock, quiet) {
        reloads += usize::from(is_reload(&message));
    }
    reloads
}

/// The body of a plain `GET` of `url`, as the browser loads a page.
fn get(port: u16, url: &str) -> String {
    let mut sock = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    write!(
        sock,
        "GET /{url} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut response = String::new();
    sock.read_to_string(&mut response).unwrap();
    response
}

/// The websocket path a served page connects to: its `window.TALIESIN_WS_PATH`.
fn ws_path_of(page: &str) -> String {
    let key = "window.TALIESIN_WS_PATH = \"";
    let at = page.find(key).expect("a live page names its websocket") + key.len();
    page[at..at + page[at..].find('"').unwrap()].to_string()
}

/// A tab on `url` as the browser opens one: the page loaded, its websocket connected to the
/// path the page names, and its opening messages read. The first is the page's render: a
/// tab told to reload the moment it connects would reload forever.
fn open_tab(port: u16, url: &str) -> TcpStream {
    let mut tab = connect(port, &ws_path_of(&get(port, url)));
    let first = next_text(&mut tab, Duration::from_secs(10)).expect("an opening message");
    assert!(
        first.contains(r#""type":"full_render""#),
        "a freshly served tab of `{url}` opened with {first}"
    );
    settle(&mut tab, Duration::from_millis(800));
    tab
}

fn median(mut v: Vec<Duration>) -> Duration {
    v.sort();
    v[v.len() / 2]
}

#[test]
fn a_save_reaches_the_open_tab() {
    let corpus = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus/tech-blog");
    let base = TempDir::new();
    let dir = base.join("blog");
    copy_tree(&corpus, &dir);
    let log = base.join("preview.log");
    let (_preview, port) = start(&dir, &log, true);
    let mut tab = connect(port, &format!("/ws?page={PAGE}"));
    // The opening snapshot, then the page's first build.
    settle(&mut tab, Duration::from_secs(2));

    let path = dir.join(PAGE);
    let base = fs::read_to_string(&path).unwrap();
    let (mut in_place, mut renamed) = (Vec::new(), Vec::new());
    for i in 0..SAVES * 2 {
        let edited = base.replacen("\n\n", &format!("\n\nSaved {i}.\n\n"), 1);
        let started = Instant::now();
        if i % 2 == 0 {
            fs::write(&path, &edited).unwrap();
        } else {
            let tmp = path.with_file_name(".index.tmd.save");
            fs::write(&tmp, &edited).unwrap();
            fs::rename(&tmp, &path).unwrap();
        }
        loop {
            let message = next_text(&mut tab, Duration::from_secs(10))
                .unwrap_or_else(|| panic!("save {i} never reached the open tab"));
            if is_op(&message) {
                break;
            }
        }
        let took = started.elapsed();
        if i % 2 == 0 {
            in_place.push(took);
        } else {
            renamed.push(took);
        }
        settle(&mut tab, Duration::from_millis(300));
    }
    eprintln!(
        "save to the open tab, {PAGE} of corpus/tech-blog: in place {:.1} ms, renamed over \
         {:.1} ms (medians of {SAVES} each)",
        median(in_place).as_secs_f64() * 1e3,
        median(renamed).as_secs_f64() * 1e3,
    );
}

/// Assert that the tab at `want`, if any, is told to reload, at least once and at most
/// `most` times, and that no other tab is.
fn assert_reloads(
    tabs: &mut [TcpStream],
    urls: &[&str],
    want: Option<usize>,
    most: usize,
    what: &str,
) {
    if let Some(i) = want {
        assert!(
            reload_within(&mut tabs[i], Duration::from_secs(10)),
            "{what}: the tab on `{}` was not reloaded",
            urls[i]
        );
        let more = reloads_until_quiet(&mut tabs[i], Duration::from_millis(400));
        assert!(
            more < most,
            "{what}: the tab on `{}` was reloaded {} times",
            urls[i],
            more + 1
        );
    }
    for (i, tab) in tabs.iter_mut().enumerate() {
        if Some(i) != want {
            assert_eq!(
                reloads_until_quiet(tab, Duration::from_millis(600)),
                0,
                "{what}: the tab on `{}` was reloaded",
                urls[i]
            );
        }
    }
}

/// Save `text` to `path` as vim and `sed -i` do, a temp file renamed over it. The watcher
/// sees one event for `path` (the `.`-prefixed temp file is no project file), so the save is
/// one batch however the test thread is scheduled; a write in place is a truncate and a
/// write, which a thread descheduled between them splits into two.
fn save(path: &Path, text: &str) {
    let name = path.file_name().unwrap().to_string_lossy();
    let tmp = path.with_file_name(format!(".{name}.save"));
    fs::write(&tmp, text).unwrap();
    fs::rename(&tmp, path).unwrap();
}

/// A browser keeps an ES module for the life of the page that imported it, so a `{js}`
/// cell's `import("./a-mod.js")` goes on returning the module the tab loaded first,
/// whatever the file holds now. A save of the module reached no tab at all, and the tab
/// threw calling an export the file had gained (tech-blog `posts/cusum`, 2026-11-06).
///
/// The tab whose page imports the saved module, directly or through another module,
/// reloads once per save however the save is made, and no other tab does; a script no page
/// imports reloads nothing. A tab that connects after missing a reload reloads as it
/// connects. A page save still reaches its tab as block ops, and nothing else a save can
/// touch reloads a tab.
#[test]
fn a_module_save_reloads_the_tabs_whose_page_imports_it() {
    let base = TempDir::new();
    let dir = base.join("site");
    js_project(&dir);
    let log = base.join("preview.log");
    let (_preview, port) = start(&dir, &log, false);
    let urls = ["posts/a/index.html", "posts/b/index.html", "index.html"];
    let mut tabs: Vec<TcpStream> = urls.iter().map(|url| open_tab(port, url)).collect();
    let post = dir.join("posts/a");
    let module = post.join("a-mod.js");
    let original = fs::read_to_string(&module).unwrap();

    // In place, so possibly two batches (see `save`), each of which reloads.
    fs::write(&module, format!("{original}export const probe = 1;\n")).unwrap();
    assert_reloads(&mut tabs, &urls, Some(0), 2, "an edit in place");

    save(&module, &original);
    assert_reloads(&mut tabs, &urls, Some(0), 1, "a temp file renamed over it");

    save(&post.join("a-dep.js"), "export const dep = \"a2\";\n");
    assert_reloads(&mut tabs, &urls, Some(0), 1, "a module that module imports");

    // Ten saves back to back are one batch, or two or three if the thread is descheduled
    // between them: never a reload per save.
    for i in 0..10 {
        save(&module, &format!("{original}// save {i}\n"));
    }
    assert_reloads(&mut tabs, &urls, Some(0), 3, "ten saves back to back");

    let other = dir.join("posts/b/b-mod.js");
    save(&other, "export const word = \"b2\";\n");
    assert_reloads(&mut tabs, &urls, Some(1), 1, "the other post's module");

    // Scripts no page imports: the Node test beside the post, and a new module.
    let test = post.join("_a.test.mjs");
    save(&test, "import { word } from \"./a-mod.js\";\n// edited\n");
    assert_reloads(&mut tabs, &urls, None, 1, "the Node test saved");
    save(&post.join("unused.js"), "export {};\n");
    assert_reloads(&mut tabs, &urls, None, 1, "a module nothing imports");

    // The tabs reload as the browser reloads them: the old socket closes, the page loads
    // again, a new socket opens.
    drop(tabs);
    let mut tabs: Vec<TcpStream> = urls.iter().map(|url| open_tab(port, url)).collect();

    // A page save reaches its own tab as block ops, which keep its `{js}` cells running.
    let page = post.join("index.tmd");
    let text = fs::read_to_string(&page).unwrap();
    save(&page, &text.replace("Prose of A.", "Prose of A, edited."));
    loop {
        let message = next_text(&mut tabs[0], Duration::from_secs(10))
            .expect("the page save never reached its tab");
        assert!(!is_reload(&message), "a page save reloaded its tab");
        if is_op(&message) {
            break;
        }
    }
    assert_reloads(&mut tabs, &urls, None, 1, "a page save");

    // No reload from a stylesheet, an image, or a script inside a tree the preview leaves
    // alone (build output, the freeze cache, packages, a `.`-prefixed directory).
    fs::write(post.join("style.css"), "body {}\n").unwrap();
    fs::write(post.join("pic.png"), b"\x89PNG\r\n\x1a\n").unwrap();
    for tree in ["_site", "_freeze", "node_modules", ".cache"] {
        fs::create_dir_all(dir.join(tree)).unwrap();
        fs::write(dir.join(tree).join("a-mod.js"), "export {};\n").unwrap();
    }
    assert_reloads(&mut tabs, &urls, None, 1, "a save of no page's script");

    // A tab served before a script save, its socket opened after the save landed: it was
    // reloading, or asleep, when the reload went out.
    let stale = ws_path_of(&get(port, urls[0]));
    save(&other, "export const word = \"b3\";\n");
    assert!(reload_within(&mut tabs[1], Duration::from_secs(10)));
    let mut late = connect(port, &stale);
    let first = next_text(&mut late, Duration::from_secs(10)).expect("an opening message");
    assert!(
        is_reload(&first),
        "a tab served before a script save must reload as it connects, not open with {first}"
    );
    drop(late);

    // A tab whose page lost its state while the tab was between sockets: a save of another
    // page drops the state of every page no socket is on. Served from the state that is
    // gone, the tab reloads instead of opening on an empty page.
    let mut tabs = tabs.into_iter();
    let (old_a, mut tab_b) = (tabs.next().unwrap(), tabs.next().unwrap());
    let served = ws_path_of(&get(port, urls[0]));
    drop(old_a);
    std::thread::sleep(Duration::from_millis(300));
    let page_b = dir.join("posts/b/index.tmd");
    let text_b = fs::read_to_string(&page_b).unwrap();
    save(&page_b, &format!("{text_b}\nMore of B.\n"));
    loop {
        let message = next_text(&mut tab_b, Duration::from_secs(10))
            .expect("the save of B never reached its tab");
        if is_op(&message) {
            break;
        }
    }
    let mut late = connect(port, &served);
    let first = next_text(&mut late, Duration::from_secs(10)).expect("an opening message");
    assert!(
        is_reload(&first),
        "a tab whose page lost its state must reload as it connects, not open with {first}"
    );
    // Its reload's visit renders the state again, and it opens normally.
    open_tab(port, urls[0]);
}

/// The same for a document previewed on its own (`preview note.tmd`, no `_site.yml`), a
/// project of one page served at `/`.
#[test]
fn a_module_save_reloads_a_single_document_preview() {
    let base = TempDir::new();
    let dir = base.join("note");
    fs::create_dir_all(&dir).unwrap();
    let note = dir.join("note.tmd");
    let cell = "```{js}\nconst m = await import(\"./m.js\");\n```\n";
    fs::write(&note, format!("---\ntitle: Note\n---\n\nProse.\n\n{cell}")).unwrap();
    fs::write(dir.join("m.js"), "export const a = 1;\n").unwrap();
    let log = base.join("preview.log");
    let (_preview, port) = start(&note, &log, false);
    let mut tab = open_tab(port, "");

    save(&dir.join("m.js"), "export const b = 2;\n");
    assert!(
        reload_within(&mut tab, Duration::from_secs(10)),
        "a module save must reload the document's tab"
    );
    drop(tab);
    let mut tab = open_tab(port, "");
    save(
        &note,
        &format!("---\ntitle: Note\n---\n\nProse, edited.\n\n{cell}"),
    );
    loop {
        let message = next_text(&mut tab, Duration::from_secs(10))
            .expect("the page save never reached its tab");
        assert!(!is_reload(&message), "a page save reloaded its tab");
        if is_op(&message) {
            break;
        }
    }
}
