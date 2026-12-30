//! Serve a packaged release for trials, optionally slowly enough to cut the
//! connection part-way. Listens on this machine only; to reach a Deck, use an
//! SSH reverse tunnel.

use crate::{Result, USAGE, option};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub fn run(args: &[String]) -> Result<()> {
    let dir = PathBuf::from(args.first().ok_or(USAGE)?);
    let port: u16 = option(args, "--port").unwrap_or("8017").parse()?;
    let kbps: Option<usize> = option(args, "--kbps").map(str::parse).transpose()?;
    let listener = TcpListener::bind(("localhost", port))?;
    println!("serving {} on http://localhost:{port}", dir.display());
    for stream in listener.incoming().flatten() {
        let dir = dir.clone();
        std::thread::spawn(move || {
            // A client that goes away part-way is normal here.
            if let Err(e) = answer(stream, &dir, kbps) {
                println!("  {e}");
            }
        });
    }
    Ok(())
}

fn answer(mut stream: TcpStream, dir: &Path, kbps: Option<usize>) -> std::io::Result<()> {
    let mut lines = BufReader::new(stream.try_clone()?).lines();
    let request = lines.next().transpose()?.unwrap_or_default();
    while lines.next().transpose()?.is_some_and(|l| !l.is_empty()) {}
    println!("{request}");
    let name = request
        .split(' ')
        .nth(1)
        .unwrap_or("")
        .trim_start_matches('/');
    let body = (!name.contains('/') && !name.starts_with('.'))
        .then(|| fs::read(dir.join(name)).ok())
        .flatten();
    let Some(body) = body else {
        return stream.write_all(
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        );
    };
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    match kbps {
        None => stream.write_all(&body),
        Some(kbps) => {
            for chunk in body.chunks((kbps * 100).max(1)) {
                stream.write_all(chunk)?;
                std::thread::sleep(Duration::from_millis(100));
            }
            Ok(())
        }
    }
}
