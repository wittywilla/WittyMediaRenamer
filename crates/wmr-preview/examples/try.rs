//! `try <video>`: plays it in a helper for two seconds and says what came.
use wmr_preview::{Player, remote::Remote, vlc};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a[1] == "helper" {
        return vlc::helper(vlc::find(&[]));
    }
    let mut p = Remote::new("VLC", move || { let mut c = std::process::Command::new(std::env::current_exe().unwrap()); c.arg("helper").env(vlc::MUTE, "1"); c }, || {});
    p.open(a[1].as_ref());
    p.volume(0);
    let (mut n, mut last) = (0, None);
    for i in 0..60 {
        std::thread::sleep(std::time::Duration::from_millis(50));
        if i == 30 { p.seek(4000) }
        if let Some(f) = p.frame() { n += 1; last = Some((f.width, f.height, f.data[..4].to_vec(), f.data.iter().any(|b| *b != 0))) }
    }
    println!("{n} pictures, last {last:?}, {:?}", p.state());
}
