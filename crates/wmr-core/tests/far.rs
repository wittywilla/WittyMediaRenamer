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
    let mut v: Vec<String> = std::fs::read_dir(d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    v.sort();
    v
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
        let b = ServerBuilder::new(Box::new(move || Filesystem::new(root.clone()).unwrap())).authenticator(Arc::new(Door));
        b.passive_ports(49152..=65535).build().unwrap().listen(format!("127.0.0.1:{port}")).await.unwrap()
    });
    while std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
        std::thread::sleep(Duration::from_millis(20));
    }
    let site = netfs::Site { scheme: netfs::Scheme::Ftp, host: "127.0.0.1".into(), port, user: "me".into(), password: "x".into(), ..Default::default() };
    netfs::set_sites(vec![site.clone()]);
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
