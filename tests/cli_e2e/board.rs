use super::*;

#[test]
fn board_on_with_a_port_writes_it_where_the_daemon_reads_it() {
    let w = World::new();
    let said = w.ok(&["board", "on", "--no-service", "--port", "7611"]);
    // nothing serves the port yet, so there is no link to print; the row says so
    assert!(said.contains("on; no link yet"), "{said}");
    assert!(!said.contains("http://"), "{said}");
    let cfg = std::fs::read_to_string(w.paths().config_path()).unwrap();
    assert!(
        cfg.contains("enabled = true") && cfg.contains("port = 7611"),
        "{cfg}"
    );
    // later asks, with no port given, use the one in the file
    assert!(w.err(&["board"]).contains("port 7611"));
    // without --port the file's port stays
    w.ok(&["board", "off", "--no-service"]);
    w.ok(&["board", "on", "--no-service"]);
    let cfg = std::fs::read_to_string(w.paths().config_path()).unwrap();
    assert!(cfg.contains("port = 7611"), "{cfg}");
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// `eye serve` on a free port, and the link it printed. It stops with the guard.
struct Served {
    child: std::process::Child,
    port: u16,
    link: String,
}

impl Drop for Served {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Served {
    fn start(w: &World) -> Served {
        // another process can take the port between asking for a free one and serving on it
        for _ in 0..5 {
            let port = free_port();
            let mut child = w
                .cmd()
                .args(["serve", "--port", &port.to_string()])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let mut first = String::new();
            std::io::BufRead::read_line(
                &mut std::io::BufReader::new(child.stdout.as_mut().unwrap()),
                &mut first,
            )
            .unwrap();
            if let Some(link) = first.trim().strip_prefix("board: ") {
                return Served {
                    link: link.to_string(),
                    child,
                    port,
                };
            }
            let _ = child.wait();
        }
        panic!("eye serve did not print its link on any of 5 ports");
    }

    fn stop(&mut self) {
        // SAFETY: a signal to the child this test started.
        unsafe { libc::kill(self.child.id() as i32, libc::SIGTERM) };
        let _ = self.child.wait();
    }
}

#[test]
fn a_link_holds_a_code_that_is_new_each_time_and_never_the_token() {
    let w = World::new();
    let served = Served::start(&w);
    let token = std::fs::read_to_string(w.paths().home.join("board.token")).unwrap();
    let prefix = format!("http://127.0.0.1:{}/?code=", served.port);
    assert!(served.link.starts_with(&prefix), "{}", served.link);
    // the board is off in the file, but one runs: `eye board` has a link for it
    let port = served.port.to_string();
    let again = w.ok(&["board", "--port", &port]).trim().to_string();
    assert!(again.starts_with(&prefix), "{again}");
    assert_ne!(again, served.link);
    for l in [&served.link, &again] {
        assert!(!l.contains(token.trim()), "{l}");
        assert_eq!(l.len(), prefix.len() + 32, "{l}");
    }
}

#[test]
fn eye_board_has_no_link_for_a_board_that_has_stopped() {
    let w = World::new();
    std::fs::write(
        w.paths().config_path(),
        "[board]\nenabled = true\n\n[summary]\nenabled = false\n\n[night]\nenabled = false\n",
    )
    .unwrap();
    let mut served = Served::start(&w);
    let port = served.port.to_string();
    assert!(w.ok(&["board", "--port", &port]).contains("/?code="));
    served.stop();
    // the note that it served the port went with it
    let said = w.err(&["board", "--port", &port]);
    assert!(
        said.contains(&format!("port {port}")) && !said.contains("code="),
        "{said}"
    );
}

#[test]
fn the_board_has_a_new_token_once_after_an_upgrade_and_then_the_same_one() {
    let w = World::new();
    // an install from before: a token file and no flag in the database
    let old = "d".repeat(64);
    std::fs::write(w.paths().home.join("board.token"), &old).unwrap();
    let token = || std::fs::read_to_string(w.paths().home.join("board.token")).unwrap();
    let first = Served::start(&w);
    let new = token();
    assert_ne!(new, old);
    assert!(!first.link.contains(&old) && !first.link.contains(&new));
    drop(first);
    // the next run, and `eye board`, find the same one
    let again = Served::start(&w);
    assert_eq!(token(), new);
    let port = again.port.to_string();
    w.ok(&["board", "--port", &port]);
    assert_eq!(token(), new);
}
