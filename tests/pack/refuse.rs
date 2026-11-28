use super::*;

/// Unpack `pack_file`, let `tamper` change the manifest, and write it again as `out`.
fn repack(pack_file: &Path, out: &Path, tamper: impl FnOnce(&mut pack::Manifest)) {
    let dir = tempfile::tempdir().unwrap();
    let mut m = pack::read(pack_file, dir.path()).unwrap().manifest;
    tamper(&mut m);
    let items: Vec<pack::Item> = m
        .files
        .keys()
        .map(|n| pack::Item {
            name: n.clone(),
            src: dir.path().join(n),
        })
        .collect();
    pack::write(out, &m, &items).unwrap();
}

#[test]
fn a_damaged_or_newer_pack_is_refused_before_anything_changes() {
    let t = tempfile::tempdir().unwrap();
    let (a, b) = (Local::new(t.path(), "a"), Local::new(t.path(), "b"));
    a.session(S1, "alpha", 10);
    let da = a.scan();
    let good = t.path().join("good.eyepack");
    export_to(&a, &da, &good);

    let bad = t.path().join("bad.eyepack");
    repack(&good, &bad, |m| {
        m.files.get_mut("eye.db").unwrap().sha256 = "0".repeat(64);
    });
    let e = pack::plan(&b.paths, &b.cfg, &bad)
        .err()
        .expect("refused")
        .to_string();
    assert!(e.contains("damaged") && e.contains("eye.db"), "{e}");

    let newer = t.path().join("newer.eyepack");
    repack(&good, &newer, |m| m.schema = SCHEMA_VERSION + 1);
    let e = pack::plan(&b.paths, &b.cfg, &newer)
        .err()
        .expect("refused")
        .to_string();
    assert!(e.contains("newer eye"), "{e}");

    let future = t.path().join("future.eyepack");
    repack(&good, &future, |m| m.format = pack::FORMAT + 1);
    assert!(pack::plan(&b.paths, &b.cfg, &future).is_err());

    // cut short: the end of the file is missing
    let cut = t.path().join("cut.eyepack");
    let bytes = std::fs::read(&good).unwrap();
    std::fs::write(&cut, &bytes[..bytes.len() / 2]).unwrap();
    assert!(pack::plan(&b.paths, &b.cfg, &cut).is_err());
    // not a pack at all
    let junk = t.path().join("junk.eyepack");
    std::fs::write(&junk, b"hello").unwrap();
    assert!(pack::plan(&b.paths, &b.cfg, &junk).is_err());

    // nothing changed in B, and the scratch folder is gone
    let db = Db::open(&b.paths.db_path()).unwrap();
    assert_eq!(count(&db, "SELECT COUNT(*) FROM session"), 0);
    assert!(!b.paths.home.join("archive").exists());
    assert!(backup::list(&backup::dir(&b.paths)).is_empty());
    assert!(std::fs::read_dir(b.paths.home.join("tmp")).map_or(true, |mut d| d.next().is_none()));
}

#[test]
fn the_commands_refuse_without_asking_in_a_script_and_keep_the_old_database() {
    let t = tempfile::tempdir().unwrap();
    let a = home_a(t.path());
    a.ok(&[
        "export",
        "--to",
        &t.path().join("p.eyepack").to_string_lossy(),
    ]);
    let b = Home::new(t.path(), "b/home/max");
    b.write_transcript(S3, "local work", 9);
    b.ok(&["scan"]);
    let asked = b.eye(&["import", &t.path().join("p.eyepack").to_string_lossy()]);
    assert!(!asked.status.success());
    assert!(text(&asked).contains("--yes"), "{}", text(&asked));
    assert_eq!(session_ids(&b).len(), 1);
    let done = b.ok(&[
        "import",
        &t.path().join("p.eyepack").to_string_lossy(),
        "--yes",
    ]);
    assert!(done.contains("2 new and 0 updated"), "{done}");
    assert_eq!(session_ids(&b).len(), 3);
    let ls = b.ok(&["backup", "ls"]);
    assert!(ls.contains("pre-import"), "{ls}");
}

/// Write a pack by hand: `manifest` as given and each file with its real bytes, so the header can
/// disagree with the manifest.
fn handmade(out: &Path, manifest: &pack::Manifest, dir: &Path) {
    let file = std::fs::File::create(out).unwrap();
    let mut tar = tar::Builder::new(zstd::stream::write::Encoder::new(file, 3).unwrap());
    let json = serde_json::to_vec(manifest).unwrap();
    let mut h = tar::Header::new_gnu();
    h.set_size(json.len() as u64);
    h.set_mode(0o600);
    tar.append_data(&mut h, "manifest.json", &json[..]).unwrap();
    for name in manifest.files.keys() {
        let data = std::fs::read(dir.join(name)).unwrap();
        let mut h = tar::Header::new_gnu();
        h.set_size(data.len() as u64);
        h.set_mode(0o600);
        tar.append_data(&mut h, name, &data[..]).unwrap();
    }
    tar.into_inner().unwrap().finish().unwrap();
}

#[test]
fn a_pack_bigger_than_its_manifest_says_is_refused() {
    let t = tempfile::tempdir().unwrap();
    let (a, b) = (Local::new(t.path(), "a"), Local::new(t.path(), "b"));
    a.session(S1, "alpha", 10);
    let da = a.scan();
    let good = t.path().join("good.eyepack");
    export_to(&a, &da, &good);
    let dir = tempfile::tempdir().unwrap();
    let m = pack::read(&good, dir.path()).unwrap().manifest;

    // the manifest claims fewer bytes in all than its files add up to
    let small = t.path().join("small.eyepack");
    let mut mm = m.clone();
    mm.counts.bytes /= 2;
    handmade(&small, &mm, dir.path());
    let e = pack::plan(&b.paths, &b.cfg, &small)
        .err()
        .expect("refused")
        .to_string();
    assert!(e.contains("refusing"), "{e}");

    // a file whose size in the pack is not the size in the manifest
    let liar = t.path().join("liar.eyepack");
    let mut mm = m.clone();
    mm.files.get_mut("eye.db").unwrap().bytes -= 1;
    mm.counts.bytes -= 1;
    handmade(&liar, &mm, dir.path());
    let e = pack::plan(&b.paths, &b.cfg, &liar)
        .err()
        .expect("refused")
        .to_string();
    assert!(e.contains("eye.db") && e.contains("manifest"), "{e}");

    // within 1% of the claim is accepted: the real pack still reads
    assert!(pack::plan(&b.paths, &b.cfg, &good).is_ok());
}
