//! `eye serve` and `eye board`: the optional web board.

use super::args::BoardCmd;
use super::{open_in_browser, Global};
use crate::config;
use crate::paths::Paths;
use crate::report::{Report, Row};
use crate::server;
use anyhow::Result;
use std::time::{Duration, Instant};

/// How long `board on` waits for a restarted daemon to bind the port before it says so.
const BIND_WAIT: Duration = Duration::from_secs(10);

/// A link to the board on `port` (with a code that works once), or the reason there is none. Only a
/// port that a running eye has bound gets one: another program can hold the port, and it would be
/// handed the link's code.
fn link(paths: &Paths, port: u16) -> Result<String, String> {
    if !server::is_served(paths, port) {
        let bin = crate::pick::bin_name();
        return Err(if crate::daemon::running_pid(paths).is_some() {
            format!(
                "no eye serves the board on port {port}. The daemon is up but has not bound it; another program may hold the port (see {}/logs/daemon.log). It looks again every few seconds",
                paths.home.display()
            )
        } else {
            format!(
                "no eye serves the board on port {port}: the daemon is not running. `{bin} restart` starts it, or `{bin} serve` runs the board in this terminal"
            )
        });
    }
    server::landing_link(paths, port).map_err(|e| format!("{e:#}"))
}

/// A restarted daemon binds its port a moment after the service manager returns.
fn wait_until_served(paths: &Paths, port: u16) {
    let since = Instant::now();
    while !server::is_served(paths, port) && since.elapsed() < BIND_WAIT {
        std::thread::sleep(Duration::from_millis(100));
    }
}

pub fn serve(g: &Global, port: Option<u16>, open: bool) -> Result<()> {
    let env = g.open()?;
    let port = port.unwrap_or(env.cfg.board.port);
    if port == env.cfg.board.port && env.cfg.board.enabled {
        if let Some(pid) = crate::daemon::running_pid(&env.paths) {
            if let Ok(url) = link(&env.paths, port) {
                println!("the board already runs in the background (daemon pid {pid}):\n{url}");
                if open {
                    open_in_browser(&url);
                }
                return Ok(());
            }
        }
    }
    let paths = env.paths.clone();
    server::serve(env.paths, env.cfg, port, move |port| {
        let url = server::landing_link(&paths, port)?;
        println!("board: {url}");
        println!("Ctrl-C stops it");
        if open {
            open_in_browser(&url);
        }
        Ok(())
    })
}

pub fn board(g: &Global, sub: Option<BoardCmd>, port: Option<u16>, open: bool) -> Result<()> {
    match sub {
        Some(sub) => switch(g, sub),
        None => {
            let env = g.open()?;
            let port = port.unwrap_or(env.cfg.board.port);
            // `eye serve` runs a board that the file says is off: it gets a link too
            if !env.cfg.board.enabled && !server::is_served(&env.paths, port) {
                eprintln!(
                    "the board is off; turn it on with `{} board on` (or run it once with `{} serve`)",
                    crate::pick::bin_name(),
                    crate::pick::bin_name()
                );
                std::process::exit(1);
            }
            let url = link(&env.paths, port).unwrap_or_else(|why| {
                eprintln!("{why}");
                std::process::exit(1)
            });
            println!("{url}");
            if open {
                open_in_browser(&url);
            }
            Ok(())
        }
    }
}

/// `board on` / `board off`: write the setting and restart the daemon.
fn switch(g: &Global, sub: BoardCmd) -> Result<()> {
    let paths = g.paths()?;
    paths.ensure_home()?;
    let (on, no_service, port) = match &sub {
        BoardCmd::On {
            no_service, port, ..
        } => (true, *no_service, *port),
        BoardCmd::Off { no_service } => (false, *no_service, None),
    };
    config::write_board(&paths.config_path(), on, port)?;
    let mut o = crate::install::Opts::resolve(&paths, None, None)?;
    o.no_service = no_service;
    let restarted = crate::install::restart_daemon(&o);
    let mut report = Report::default();
    let mut open = None;
    match sub {
        BoardCmd::On {
            port,
            open: open_it,
            ..
        } => {
            let cfg = g.config(&paths)?;
            let port = port.unwrap_or(cfg.board.port);
            if crate::install::restarts_daemon(&o) && !restarted.failed {
                wait_until_served(&paths, port);
            }
            match link(&paths, port) {
                Ok(url) => {
                    report.push(Row::new("board", format!("on: {url}")));
                    open = open_it.then_some(url);
                }
                Err(why) => report.push(Row::new("board", format!("on; no link yet: {why}"))),
            }
        }
        BoardCmd::Off { .. } => report.push(Row::new("board", "off")),
    }
    report.extend(restarted);
    print!(
        "{}",
        report.render(
            &format!("agent-eye board {}", if on { "on" } else { "off" }),
            false
        )
    );
    if let Some(url) = open {
        open_in_browser(&url);
    }
    if report.failed {
        std::process::exit(1);
    }
    Ok(())
}
