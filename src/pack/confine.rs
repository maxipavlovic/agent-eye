//! What an imported pack may name. A pack is a file somebody else made, and its database can say
//! any path.

use crate::agents::{is_inside, Agents};
use crate::archive;
use anyhow::Result;
use rusqlite::{params, Connection};
use std::path::{Component, Path};

/// Drop the paths of the staged database that eye must not use. eye reads a session's transcript
/// path to show and copy it, and an archive path to restore from it, so a transcript path that is
/// not the agent's own, an archive copy that is not inside this machine's archive, and a project
/// folder that climbs out of it are dropped. A session left with no transcript is the archive's
/// or gone.
pub(super) fn confine_paths(conn: &Connection, root: &Path, agents: &Agents) -> Result<()> {
    let archive = root.join("archive");
    let rows: Vec<(String, [Option<String>; 4])> = conn
        .prepare("SELECT id, agent, transcript_path, archive_path, project_dir FROM session")?
        .query_map([], |r| {
            Ok((r.get(0)?, [r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?]))
        })?
        .collect::<rusqlite::Result<_>>()?;
    for (id, [agent, transcript, copy, project]) in rows {
        let owned = |t: &str| {
            agents
                .resolve(agent.as_deref())
                .is_some_and(|a| archive::owns(a.as_ref(), Path::new(t)))
        };
        let copy_ok = copy
            .as_deref()
            .is_none_or(|c| is_inside(&archive, Path::new(c)));
        let project_ok = project.as_deref().is_none_or(|p| {
            Path::new(p)
                .components()
                .all(|c| matches!(c, Component::Normal(_)))
        });
        let transcript_ok = transcript.as_deref().is_none_or(owned);
        if transcript_ok && copy_ok && project_ok {
            continue;
        }
        let copy = copy.filter(|_| copy_ok);
        if !transcript_ok {
            let state = if copy.is_some() {
                "archived"
            } else {
                "deleted"
            };
            conn.execute(
                "UPDATE session SET transcript_path=NULL, transcript_state=?2 WHERE id=?1",
                params![id, state],
            )?;
        }
        conn.execute(
            "UPDATE session SET archive_path=?2, project_dir=?3 WHERE id=?1",
            params![id, copy, project.filter(|_| project_ok)],
        )?;
    }
    Ok(())
}
