//! The updater against a local HTTP server that can truncate, corrupt and
//! stall. After every failure the installed build must be untouched.

use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tsb_launcher::{Install, Launch};
use tsb_updater::client::check_and_install;
use tsb_updater::{Config, Manifest, Outcome, SigningKey, hex};

const ARCHIVE: &str = "tsb.tar.zst";

/// What the server does with one file.
#[derive(Clone)]
enum Reply {
    Good(Vec<u8>),
    /// Promise everything, send this many bytes, then close.
    Truncate(Vec<u8>, usize),
    /// Send this many bytes, then nothing, with the connection left open.
    Stall(Vec<u8>, usize),
}

type Files = Arc<Mutex<HashMap<String, Reply>>>;

fn serve(files: Files) -> String {
    let listener = TcpListener::bind(("localhost", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let files = files.clone();
            std::thread::spawn(move || answer(stream, &files));
        }
    });
    format!("http://localhost:{port}")
}

fn answer(mut stream: TcpStream, files: &Files) {
    let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
    let request = lines.next().unwrap().unwrap();
    while lines.next().is_some_and(|l| l.is_ok_and(|l| !l.is_empty())) {}
    let name = request.split(' ').nth(1).unwrap().trim_start_matches('/');
    let reply = files.lock().unwrap().get(name).cloned();
    let (body, send, stall) = match reply {
        Some(Reply::Good(b)) => (b.clone(), b.len(), false),
        Some(Reply::Truncate(b, n)) => (b, n, false),
        Some(Reply::Stall(b, n)) => (b, n, true),
        None => {
            let _ = stream.write_all(
                b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            );
            return;
        }
    };
    let _ = write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(&body[..send]);
    if stall {
        std::thread::sleep(Duration::from_secs(20));
    }
}

fn key() -> SigningKey {
    SigningKey::from_bytes(&[42; 32])
}

/// A tar.zst with the given files, all executable.
fn archive(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut tar = tar::Builder::new(Vec::new());
    for (name, body) in files {
        let mut h = tar::Header::new_ustar();
        // Written raw, so a test can use a path the tar crate would refuse.
        h.as_mut_bytes()[..name.len()].copy_from_slice(name.as_bytes());
        h.set_size(body.len() as u64);
        h.set_mode(0o755);
        h.set_cksum();
        tar.append(&h, *body).unwrap();
    }
    ruzstd::encoding::compress_to_vec(
        tar.into_inner().unwrap().as_slice(),
        ruzstd::encoding::CompressionLevel::Fastest,
    )
}

struct World {
    install: Install,
    files: Files,
    url: String,
}

impl World {
    /// An install running build 1, and a server with nothing on it.
    fn new() -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let home: PathBuf = std::env::temp_dir().join(format!(
            "tsb-updater-test-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&home);
        let install = Install::new(&home);
        fs::create_dir_all(install.version_dir("1")).unwrap();
        fs::write(install.version_dir("1").join("tsb"), "game 1").unwrap();
        fs::write(home.join("identity.key"), "secret").unwrap();
        install.set_link("current", "1").unwrap();
        let files = Files::default();
        let url = serve(files.clone());
        Self {
            install,
            files,
            url,
        }
    }

    fn put(&self, name: &str, reply: Reply) {
        self.files.lock().unwrap().insert(name.into(), reply);
    }

    /// Publish a signed manifest for these archive bytes, and the archive.
    fn publish(&self, build: u32, archive: Vec<u8>) {
        let m = Manifest {
            build,
            version: "0.1.0".into(),
            protocol: 1,
            revision: "test".into(),
            archive: ARCHIVE.into(),
            size: archive.len() as u64,
            sha256: hex::encode(&Sha256::digest(&archive)),
        };
        let (bytes, sig) = m.sign(&key());
        self.put("manifest.json", Reply::Good(bytes));
        self.put("manifest.json.sig", Reply::Good(sig.into_bytes()));
        self.put(ARCHIVE, Reply::Good(archive));
    }

    fn publish_game(&self, build: u32) -> Vec<u8> {
        let a = archive(&[("tsb", format!("game {build}").as_bytes())]);
        self.publish(build, a.clone());
        a
    }

    fn check_as(&self, running: u32) -> tsb_updater::Result<Outcome> {
        let mut config = Config::new(
            &self.url,
            key().verifying_key(),
            Install::new(&self.install.home),
            running,
        );
        config.stall_timeout = Duration::from_millis(500);
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(check_and_install(&config, |_, _| {}))
    }

    fn check(&self) -> tsb_updater::Result<Outcome> {
        self.check_as(1)
    }

    fn assert_still_on_1(&self) {
        assert_eq!(self.install.link("current").as_deref(), Some("1"));
        assert_eq!(self.versions(), ["1"]);
        assert_eq!(self.game("1"), "game 1");
    }

    fn assert_fails(&self, message: &str) {
        let e = self.check().unwrap_err().to_string();
        assert!(e.contains(message), "unexpected error: {e}");
        self.assert_still_on_1();
        // And it recovers once the server behaves.
        self.publish_game(2);
        assert_eq!(self.check().unwrap(), Outcome::Ready { build: 2 });
    }

    fn versions(&self) -> Vec<String> {
        let mut v: Vec<_> = fs::read_dir(self.install.home.join("versions"))
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        v.sort();
        v
    }

    fn game(&self, build: &str) -> String {
        fs::read_to_string(self.install.version_dir(build).join("tsb")).unwrap()
    }
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.install.home);
    }
}

#[test]
fn installs_a_newer_build() {
    let w = World::new();
    w.publish_game(2);
    assert_eq!(w.check().unwrap(), Outcome::Ready { build: 2 });
    assert_eq!(w.install.link("current").as_deref(), Some("2"));
    assert_eq!(w.install.link("previous").as_deref(), Some("1"));
    assert_eq!(w.game("2"), "game 2");
    assert_eq!(w.install.prepare_launch().unwrap().build(), "2");
    assert!(!w.install.home.join("update").exists());
    let key = fs::read_to_string(w.install.home.join("identity.key")).unwrap();
    assert_eq!(key, "secret");
}

#[test]
fn does_not_download_an_installed_update_again() {
    let w = World::new();
    w.publish_game(2);
    w.check().unwrap();
    w.files.lock().unwrap().remove(ARCHIVE);
    assert_eq!(w.check().unwrap(), Outcome::Ready { build: 2 });
}

/// Build 2 was installed but never started when 3 came out. The fallback must
/// be the build that is known to run.
#[test]
fn a_second_update_keeps_the_running_build_as_previous() {
    let w = World::new();
    w.publish_game(2);
    w.check().unwrap();
    w.publish_game(3);
    assert_eq!(w.check().unwrap(), Outcome::Ready { build: 3 });
    assert_eq!(w.install.link("previous").as_deref(), Some("1"));
    assert_eq!(w.versions(), ["1", "3"]);
}

#[test]
fn ignores_the_same_and_older_builds() {
    let w = World::new();
    w.publish_game(1);
    assert_eq!(w.check().unwrap(), Outcome::UpToDate);
    w.publish_game(0);
    assert_eq!(w.check().unwrap(), Outcome::UpToDate);
    w.assert_still_on_1();
}

#[test]
fn a_rolled_back_build_is_not_offered_again() {
    let w = World::new();
    w.publish_game(2);
    w.check().unwrap();
    w.install.prepare_launch().unwrap();
    w.install.prepare_launch().unwrap();
    assert!(matches!(
        w.install.prepare_launch().unwrap(),
        Launch::RolledBack { .. }
    ));
    assert_eq!(w.check().unwrap(), Outcome::UpToDate);
    assert_eq!(w.install.link("current").as_deref(), Some("1"));
    w.publish_game(3);
    assert_eq!(w.check().unwrap(), Outcome::Ready { build: 3 });
}

#[test]
fn rejects_an_altered_archive() {
    let w = World::new();
    let mut a = w.publish_game(2);
    let middle = a.len() / 2;
    a[middle] ^= 1;
    w.put(ARCHIVE, Reply::Good(a));
    w.assert_fails("does not match its hash");
}

#[test]
fn rejects_a_longer_archive() {
    let w = World::new();
    let mut a = w.publish_game(2);
    a.push(0);
    w.put(ARCHIVE, Reply::Good(a));
    w.assert_fails("larger than");
}

#[test]
fn rejects_a_shorter_archive() {
    let w = World::new();
    let mut a = w.publish_game(2);
    a.pop();
    w.put(ARCHIVE, Reply::Good(a));
    w.assert_fails("incomplete");
}

#[test]
fn rejects_an_altered_manifest() {
    let w = World::new();
    w.publish_game(2);
    let Some(Reply::Good(bytes)) = w.files.lock().unwrap().get("manifest.json").cloned() else {
        unreachable!()
    };
    let altered = String::from_utf8(bytes)
        .unwrap()
        .replace("\"build\": 2", "\"build\": 9");
    assert!(altered.contains("\"build\": 9"));
    w.put("manifest.json", Reply::Good(altered.into_bytes()));
    w.assert_fails("signature does not match");
}

#[test]
fn rejects_a_missing_signature() {
    let w = World::new();
    w.publish_game(2);
    w.files.lock().unwrap().remove("manifest.json.sig");
    w.assert_fails("404");
}

#[test]
fn survives_a_dropped_download() {
    let w = World::new();
    let a = w.publish_game(2);
    let half = a.len() / 2;
    w.put(ARCHIVE, Reply::Truncate(a, half));
    w.assert_fails("");
}

#[test]
fn gives_up_on_a_stalled_download() {
    let w = World::new();
    let a = w.publish_game(2);
    let half = a.len() / 2;
    w.put(ARCHIVE, Reply::Stall(a, half));
    w.assert_fails("");
}

#[test]
fn survives_having_no_server() {
    let mut w = World::new();
    // Bind and drop, for a port nothing listens on.
    let port = TcpListener::bind(("localhost", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    w.url = format!("http://localhost:{port}");
    assert!(w.check().is_err());
    w.assert_still_on_1();
}

#[test]
fn rejects_signed_archives_with_bad_contents() {
    for (names, message) in [
        (&["other"][..], "no game"),
        (&["tsb", "../escape"][..], "unsafe path"),
        (&["tsb", "/tmp/escape"][..], "unsafe path"),
    ] {
        let w = World::new();
        let files: Vec<(&str, &[u8])> = names.iter().map(|n| (*n, &b"x"[..])).collect();
        w.publish(2, archive(&files));
        w.assert_fails(message);
        assert!(!w.install.home.join("escape").exists());
    }
}

/// Power lost part-way through earlier attempts: leftovers in the work
/// directory, and a build directory that was never switched to.
#[test]
fn cleans_up_after_an_interrupted_update() {
    let w = World::new();
    let work = w.install.home.join("update/unpacked");
    fs::create_dir_all(&work).unwrap();
    fs::write(work.join("tsb"), "half").unwrap();
    fs::create_dir_all(w.install.version_dir("2")).unwrap();
    fs::write(w.install.version_dir("2").join("tsb"), "stale").unwrap();
    assert_eq!(w.install.prepare_launch().unwrap().build(), "1");
    w.publish_game(2);
    assert_eq!(w.check().unwrap(), Outcome::Ready { build: 2 });
    assert_eq!(w.game("2"), "game 2");
}
