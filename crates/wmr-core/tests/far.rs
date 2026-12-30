//! Converting, taking parts out and putting chapters in for a file on a server: an FTP server on this computer.
//! Nothing is played.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use libunftp::ServerBuilder;
use unftp_core::auth::{AuthenticationError, Authenticator, Credentials, Principal};
use unftp_sbe_fs::Filesystem;
use wmr_core::chapters::{Mark, Set};
use wmr_core::{convert, disk, extract, netfs, tools};

#[derive(Debug)]
struct Door;

#[async_trait::async_trait]
impl Authenticator for Door {
    async fn authenticate(&self, user: &str, _: &Credentials) -> Result<Principal, AuthenticationError> {
        Ok(Principal { username: user.into() })
    }
}

fn names(d: &Path) -> Vec<String> {
    let mut v: Vec<String> =
        std::fs::read_dir(d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    v.sort();
    v
}

/// Tests run side by side, and the servers are one list for all.
fn add(s: &netfs::Site) {
    static ALL: std::sync::Mutex<Vec<netfs::Site>> = std::sync::Mutex::new(Vec::new());
    let mut all = ALL.lock().unwrap();
    all.push(s.clone());
    netfs::set_sites(all.clone());
}

#[test]
fn works_on_a_server() {
    let Some(ff) = tools::find("ffmpeg") else { return };
    let d = tempfile::tempdir().unwrap();
    let near = d.path().to_path_buf();
    std::fs::write(near.join("a.srt"), "1\n00:00:00,100 --> 00:00:00,900\nHello\n").unwrap();
    let a = "-v error -f lavfi -i testsrc=s=128x72:d=2 -i a.srt -map 0 -map 1 -c:v mpeg4 -c:s copy -metadata:s:s:0 language=eng film.mkv";
    assert!(Command::new(&ff).current_dir(&near).args(a.split(' ')).status().unwrap().success());
    std::fs::remove_file(near.join("a.srt")).unwrap();

    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    let root = near.clone();
    rt.spawn(async move {
        let b =
            ServerBuilder::new(Box::new(move || Filesystem::new(root.clone()).unwrap())).authenticator(Arc::new(Door));
        b.passive_ports(49152..=65535).build().unwrap().listen(format!("127.0.0.1:{port}")).await.unwrap()
    });
    while std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
        std::thread::sleep(Duration::from_millis(20));
    }
    let site = netfs::Site {
        scheme: netfs::Scheme::Ftp,
        host: "127.0.0.1".into(),
        port,
        user: "me".into(),
        password: "x".into(),
        ..Default::default()
    };
    add(&site);
    let far = |n: &str| -> PathBuf { site.root().join(n) };
    let film = far("film.mkv");
    let stop = AtomicBool::new(false);

    let parts = extract::look(&film).unwrap();
    let took = extract::take(&film, &parts, &stop).unwrap();
    assert!(took.failed.is_empty() && took.made.contains(&far("film.en.srt")), "{took:?}");
    assert!(std::fs::read_to_string(near.join("film.en.srt")).unwrap().contains("Hello"));

    let marks = [0.0, 1.0].iter().map(|t| Mark { start: *t, title: format!("At {t}"), ..Mark::default() }).collect();
    wmr_core::chapters::embed(&film, &[Set { marks, ..Set::default() }]).unwrap();
    let v = wmr_core::probe::ffprobe(&near.join("film.mkv")).unwrap();
    assert_eq!(wmr_core::chapters::embedded(&v).len(), 2);

    let p = convert::presets().into_iter().find(|p| p.engine == convert::Engine::FFmpeg && p.ext == "mkv").unwrap();
    let out = convert::output(&film, None, &p);
    let mut last = 0.0;
    convert::run(&film, &out, &p, &stop, |d| {
        assert!(d >= last, "went back from {last} to {d}");
        last = d;
    })
    .unwrap();
    assert_eq!(last, 1.0);
    assert_eq!(names(&near), ["film (converted).mkv", "film.en.srt", "film.mkv"]);
    assert!(wmr_core::probe::ffprobe(&near.join("film (converted).mkv")).is_some());

    // Stopped while it is sent: nothing is left on the server.
    let big = d.path().join("big.bin");
    std::fs::write(&big, vec![5u8; 30 << 20]).unwrap();
    let e = disk::copy_watched(&big, &far("half.bin"), &mut |n| n < 5 << 20).unwrap_err();
    assert!(e.to_string().contains("Stopped"), "{e}");
    assert!(!near.join("half.bin").exists());
    stop.store(true, Ordering::Relaxed);
    assert!(convert::run(&film, &far("never.mkv"), &p, &stop, |_| {}).is_err());
    assert!(!names(&near).iter().any(|n| n.starts_with(".wmr") || n.starts_with("never")));
}

/// Takes back what a stranger's record says: New.mkv was made from Old.mkv.
fn undo_line(near: &Path, site: &netfs::Site, action: &str) -> Vec<(wmr_core::rename::Step, String)> {
    let r = serde_json::json!({"format": "wittymediarenamer", "version": 1, "renames": [{"batch": "1", "action": action, "oldPath": "Old.mkv", "newName": "New.mkv"}]});
    std::fs::write(near.join(wmr_core::record::FILE), r.to_string()).unwrap();
    let mut all = wmr_core::record::batches_in(&site.root()).unwrap();
    all.iter_mut().flat_map(|b| wmr_core::job::undo(b, &wmr_core::settings::Settings::default(), None)).collect()
}

/// Stands before an FTP server. Once a file was put aside it refuses what is asked about Old.mkv, or everything.
fn failing(server: u16, all: bool) -> u16 {
    use std::io::{BufRead, BufReader, Write};
    use std::net::{Shutdown, TcpListener, TcpStream};
    let door = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = door.local_addr().unwrap().port();
    let bad = Arc::new(AtomicBool::new(false));
    std::thread::spawn(move || {
        for mut client in door.incoming().flatten() {
            let bad = bad.clone();
            if all && bad.load(Ordering::SeqCst) {
                continue;
            }
            let mut to = TcpStream::connect(("127.0.0.1", server)).unwrap();
            let (mut back, mut answer) = (to.try_clone().unwrap(), client.try_clone().unwrap());
            std::thread::spawn(move || {
                let _ = std::io::copy(&mut back, &mut answer);
                let _ = answer.shutdown(Shutdown::Both);
            });
            std::thread::spawn(move || {
                for l in BufReader::new(client.try_clone().unwrap()).lines().map_while(Result::ok) {
                    let is_bad = bad.load(Ordering::SeqCst);
                    if is_bad && all {
                        break;
                    }
                    if is_bad && l.contains("Old.mkv") && !l.starts_with("RN") {
                        let _ = client.write_all(b"451 Try again later\r\n");
                        continue;
                    }
                    let _ = to.write_all(format!("{l}\r\n").as_bytes());
                    if l.starts_with("RNTO") && l.contains("wmr-") {
                        // Its answer still comes through.
                        std::thread::sleep(Duration::from_millis(200));
                        bad.store(true, Ordering::SeqCst);
                    }
                }
                let _ = to.shutdown(Shutdown::Both);
                let _ = client.shutdown(Shutdown::Both);
            });
        }
    });
    port
}

/// A server decides which names are one. Here that is this computer's own disk.
#[test]
fn an_only_copy_on_a_server_is_kept() {
    use wmr_core::settings::Settings;
    let d = tempfile::tempdir().unwrap();
    wmr_core::settings::use_data_dir(&d.path().join("data"));
    let near = d.path().join("served");
    std::fs::create_dir(&near).unwrap();
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    let root = near.clone();
    rt.spawn(async move {
        let b =
            ServerBuilder::new(Box::new(move || Filesystem::new(root.clone()).unwrap())).authenticator(Arc::new(Door));
        b.passive_ports(49152..=65535).build().unwrap().listen(format!("127.0.0.1:{port}")).await.unwrap()
    });
    while std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
        std::thread::sleep(Duration::from_millis(20));
    }
    let site = netfs::Site {
        scheme: netfs::Scheme::Ftp,
        host: "localhost".into(),
        port,
        user: "me".into(),
        password: "x".into(),
        ..Default::default()
    };
    add(&site);
    for (new, old) in
        [("Caf\u{e9}.mkv", "Cafe\u{301}.mkv"), ("Stra\u{df}e.mkv", "STRASSE.mkv"), ("Holiday.mkv", "holiday.mkv")]
    {
        for action in ["copy", "hard-link", "sym-link"] {
            std::fs::write(near.join(new), "the only one").unwrap();
            let r = serde_json::json!({"format": "wittymediarenamer", "version": 1, "renames": [{"batch": "1", "action": action, "oldPath": old, "newName": new}]});
            std::fs::write(near.join(wmr_core::record::FILE), r.to_string()).unwrap();
            for mut b in wmr_core::record::batches_in(&site.root()).unwrap() {
                let _ = wmr_core::job::undo(&mut b, &Settings::default(), None);
            }
            assert_eq!(std::fs::read_to_string(near.join(new)).unwrap(), "the only one", "{action} {old}");
            assert!(!names(&near).iter().any(|n| n.contains("wmr-")), "{:?}", names(&near));
        }
        std::fs::remove_file(near.join(new)).unwrap();
    }
    // The "original" is only a link to the copy, also by another spelling.
    #[cfg(unix)]
    for (action, leads_to) in
        [("copy", "New.mkv"), ("hard-link", "New.mkv"), ("copy", "NEW.mkv"), ("hard-link", "NEW.mkv")]
    {
        std::fs::write(near.join("New.mkv"), "the only one").unwrap();
        std::os::unix::fs::symlink(leads_to, near.join("Old.mkv")).unwrap();
        let left = undo_line(&near, &site, action);
        assert_eq!(left.len(), 1, "{action} {leads_to}");
        assert_eq!(std::fs::read_to_string(near.join("New.mkv")).unwrap(), "the only one", "{action} {leads_to}");
        assert!(!names(&near).iter().any(|n| n.contains("wmr-")), "{:?}", names(&near));
        ["New.mkv", "Old.mkv"].iter().for_each(|n| std::fs::remove_file(near.join(n)).unwrap());
    }
    // A stranger's file can have the same size and the same ends, and be another one.
    let film = |middle: u8| [vec![1; 1 << 20], vec![middle; 1 << 20], vec![1; 1 << 20]].concat();
    for action in ["copy", "hard-link"] {
        std::fs::write(near.join("New.mkv"), film(2)).unwrap();
        std::fs::write(near.join("Old.mkv"), film(3)).unwrap();
        assert_eq!(undo_line(&near, &site, action).len(), 1, "{action}");
        assert!(std::fs::read(near.join("New.mkv")).is_ok_and(|b| b == film(2)), "{action}");
        // One that is the same all through still goes.
        std::fs::write(near.join("Old.mkv"), film(2)).unwrap();
        assert_eq!(undo_line(&near, &site, action), [], "{action}");
        assert_eq!(names(&near).iter().filter(|n| n.ends_with(".mkv")).count(), 1);
        std::fs::remove_file(near.join("Old.mkv")).unwrap();
    }
    // The server fails just when the copy was put aside: for the original only, or for everything.
    for all in [false, true] {
        let through = netfs::Site { port: failing(port, all), ..site.clone() };
        add(&through);
        ["New.mkv", "Old.mkv"].iter().for_each(|n| std::fs::write(near.join(n), "a film").unwrap());
        let left = undo_line(&near, &through, "copy");
        assert_eq!(left.len(), 1);
        let films: Vec<String> =
            names(&near).into_iter().filter(|n| n.ends_with(".mkv") || n.ends_with(".tmp")).collect();
        assert_eq!(films.len(), 2, "{films:?}");
        assert!(films.iter().all(|n| std::fs::read_to_string(near.join(n)).unwrap() == "a film"));
        // Where it couldn't be put back, its name for now is told.
        let put_back = near.join("New.mkv").exists();
        assert!(
            put_back != all && (put_back || films.iter().any(|n| left[0].1.contains(n.as_str()))),
            "{films:?} {}",
            left[0].1
        );
        films.iter().for_each(|n| std::fs::remove_file(near.join(n)).unwrap());
    }
    // A real copy still goes.
    std::fs::write(near.join("a.mkv"), "a film").unwrap();
    let step = wmr_core::rename::Step { from: site.root().join("a.mkv"), to: site.root().join("b.mkv"), info: None };
    let (mut b, bad) =
        wmr_core::rename::apply(&[step], wmr_core::rename::Action::Copy, &wmr_core::pace::Pacer::none(), |_, _| true)
            .unwrap();
    assert!(bad.is_empty() && near.join("b.mkv").exists(), "{bad:?}");
    let left = wmr_core::job::undo(&mut b, &Settings::default(), None);
    assert!(left.is_empty() && near.join("a.mkv").exists() && !near.join("b.mkv").exists(), "{left:?}");
}
