//! Who gets into the board, through the real daemon and CLI: a link is never printed for a port
//! another program holds, it carries a code that works once and not the token, and the board's port
//! is looked at again after a failed bind.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

/// Stops the daemon when the test ends, however it ends.
struct Daemon(Child);

impl Daemon {
    fn stop(&mut self) {
        // SAFETY: a signal to the child this test started.
        unsafe { libc::kill(self.0.id() as i32, libc::SIGTERM) };
        let _ = self.0.wait();
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        self.stop();
    }
}

/// A HOME with a board that is on, at a port a test chose.
struct Home {
    tmp: tempfile::TempDir,
    port: u16,
}

impl Home {
    fn new(port: u16) -> Home {
        let h = Home {
            tmp: tempfile::tempdir().unwrap(),
            port,
        };
        std::fs::create_dir_all(h.eye_home()).unwrap();
        std::fs::write(
            h.eye_home().join("config.toml"),
            format!(
                "[board]\nenabled = true\nport = {port}\n\n[summary]\nenabled = false\n\n[night]\nenabled = false\n"
            ),
        )
        .unwrap();
        h
    }

    fn path(&self) -> &Path {
        self.tmp.path()
    }

    fn eye_home(&self) -> PathBuf {
        self.path().join(".agent-eye")
    }

    fn log(&self) -> PathBuf {
        self.eye_home().join("logs/daemon.log")
    }

    fn command(&self) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_agent-eye"));
        c.env_clear()
            .env("HOME", self.path())
            .env("PATH", "/usr/bin:/bin")
            .env("NO_COLOR", "1")
            .stdin(Stdio::null());
        if let Some(v) = std::env::var_os("LLVM_PROFILE_FILE") {
            c.env("LLVM_PROFILE_FILE", v);
        }
        c
    }

    fn eye(&self, args: &[&str]) -> Output {
        self.command().args(args).output().unwrap()
    }

    fn start_daemon(&self) -> Daemon {
        Daemon(
            self.command()
                .arg("daemon")
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap(),
        )
    }

    fn token(&self) -> String {
        std::fs::read_to_string(self.eye_home().join("board.token"))
            .unwrap()
            .trim()
            .to_string()
    }

    /// One request to the board, as a browser on this page would make it: the loopback Host and
    /// Origin, plus whatever else `headers` adds. The status and the body.
    fn http(
        &self,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: &str,
    ) -> (u16, String) {
        let mut s = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        let mut req = format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{p}\r\nOrigin: http://127.0.0.1:{p}\r\nConnection: close\r\nContent-Length: {}\r\n",
            body.len(),
            p = self.port
        );
        if !body.is_empty() {
            req.push_str("Content-Type: application/json\r\n");
        }
        for (k, v) in headers {
            req.push_str(&format!("{k}: {v}\r\n"));
        }
        write!(s, "{req}\r\n{body}").unwrap();
        let mut raw = String::new();
        s.read_to_string(&mut raw).unwrap();
        let status = raw.split(' ').nth(1).unwrap().parse().unwrap();
        let body = raw
            .split_once("\r\n\r\n")
            .map_or("", |(_, b)| b)
            .to_string();
        (status, body)
    }
}

fn wait_for(log: &Path, what: &str) -> String {
    let since = Instant::now();
    loop {
        let text = std::fs::read_to_string(log).unwrap_or_default();
        if text.contains(what) {
            return text;
        }
        assert!(
            since.elapsed() < Duration::from_secs(30),
            "no '{what}' in the log:\n{text}"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn said(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

#[test]
fn a_port_another_program_holds_gets_no_link_and_the_daemon_takes_it_when_it_is_free() {
    // Loopback ports are not per user: someone else (or a leftover dev server) holds the port
    // first. A link to it would hand them the request line.
    let squatter = TcpListener::bind("127.0.0.1:0").unwrap();
    let home = Home::new(squatter.local_addr().unwrap().port());
    let mut daemon = home.start_daemon();
    wait_for(&home.log(), "board not served");

    let o = home.eye(&["board"]);
    let text = said(&o);
    assert!(!o.status.success(), "{text}");
    assert!(
        !text.contains("http://") && !text.contains("code="),
        "no link for a port eye does not serve: {text}"
    );
    assert!(
        text.contains(&home.port.to_string()),
        "names the port: {text}"
    );

    // the squatter goes; the daemon looks again on its next tick and serves the board
    drop(squatter);
    wait_for(&home.log(), "board at");
    let o = home.eye(&["board"]);
    assert!(o.status.success(), "{}", said(&o));
    let link = String::from_utf8_lossy(&o.stdout).trim().to_string();
    let token = home.token();
    let prefix = format!("http://127.0.0.1:{}/?code=", home.port);
    assert!(link.starts_with(&prefix), "{link}");
    assert!(
        !link.contains(&token),
        "the link holds a code, not the token: {link}"
    );

    // the page trades the code for the token, once
    let code = link.trim_start_matches(&prefix);
    let body = format!("{{\"code\":\"{code}\"}}");
    let (st, got) = home.http("POST", "/api/landing", &[], &body);
    assert_eq!(st, 200, "{got}");
    assert!(got.contains(&token), "{got}");
    let (st, got) = home.http("POST", "/api/landing", &[], &body);
    assert_eq!(st, 401, "a code works once: {got}");
    assert!(!got.contains(&token));
    let (st, _) = home.http("GET", "/api/prefs", &[("X-Eye-Token", &token)], "");
    assert_eq!(st, 200);
    let (st, _) = home.http("GET", "/api/prefs", &[], "");
    assert_eq!(st, 401);

    // a daemon that has stopped serves nothing, and `eye board` says so
    daemon.stop();
    let o = home.eye(&["board"]);
    let text = said(&o);
    assert!(!o.status.success() && !text.contains("http://"), "{text}");
}

#[test]
fn a_code_that_nobody_asked_for_opens_nothing() {
    let home = Home::new(free_port());
    let _daemon = home.start_daemon();
    wait_for(&home.log(), "board at");
    for body in [
        "{\"code\":\"\"}",
        "{\"code\":\"0000\"}",
        "{\"code\":\"x\"}",
        "{}",
        "nope",
    ] {
        let (st, got) = home.http("POST", "/api/landing", &[], body);
        assert!(st == 401 || st == 400 || st == 422, "{body}: {st} {got}");
        assert!(!got.contains(&home.token()), "{body}: {got}");
    }
}
