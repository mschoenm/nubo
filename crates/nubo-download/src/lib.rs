//! Downloads test data over HTTPS and checks it, for Nubo's developer tools:
//! the test ROM runner, the CPU test runner and xtask. Nothing players get
//! uses it. The HTTP client finds a proxy and trusted certificates the way
//! the system's own tools do, from the `HTTPS_PROXY` variable and the
//! system's certificate store, so it works behind the proxies of CI and
//! cloud machines. [`target_dir`] says where they keep what they download.

use sha2::{Digest, Sha256};
use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

/// How many files [`download_all`] downloads at the same time.
const PARALLEL_DOWNLOADS: usize = 16;

/// How long a connection may take to open before the download fails.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
/// How long a whole download may take before it fails, so a connection that
/// stalls doesn't hang the tools (and CI) for good.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(600);

/// How many bytes of a download are read and written at a time.
const COPY_BUFFER_SIZE: usize = 64 * 1024;

/// How long to wait before each new try of a download that failed for a
/// reason that may pass, such as a server that is too busy. After the last
/// one the download fails.
const RETRY_DELAYS: [Duration; 3] = [
    Duration::from_secs(2),
    Duration::from_secs(10),
    Duration::from_secs(30),
];

/// Cargo's target folder: `CARGO_TARGET_DIR` when set, otherwise `target/`
/// in the workspace root. The tools keep their downloads and builds there.
#[must_use]
pub fn target_dir() -> PathBuf {
    env::var_os("CARGO_TARGET_DIR").map_or_else(
        || {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .ancestors()
                .nth(2)
                .expect("nubo-download lives in crates/nubo-download")
                .join("target")
        },
        PathBuf::from,
    )
}

/// An HTTP client that finds a proxy and trusted certificates the way the
/// system's own tools do, and gives up on a download that takes too long.
#[must_use]
pub fn agent() -> ureq::Agent {
    ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .timeout_global(Some(DOWNLOAD_TIMEOUT))
            .tls_config(
                ureq::tls::TlsConfig::builder()
                    .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                    .build(),
            )
            .build(),
    )
}

/// Downloads `url` to `destination` with `agent`. The file is written next
/// to `destination` with `.part` added to its name and renamed once it is
/// complete, so a failed download never leaves part of a file at
/// `destination`. A failure that may pass, such as a server error or a lost
/// connection, is tried again up to three times, within a minute.
///
/// # Errors
///
/// When the download keeps failing or `destination` can't be written.
pub fn download_with(agent: &ureq::Agent, url: &str, destination: &Path) -> Result<(), String> {
    download_with_retries(agent, url, destination, &RETRY_DELAYS)
}

/// [`download_with`], with a new try after each of `delays`.
fn download_with_retries(
    agent: &ureq::Agent,
    url: &str,
    destination: &Path,
    delays: &[Duration],
) -> Result<(), String> {
    for delay in delays {
        match download_once(agent, url, destination) {
            Err(failure) if failure.may_pass => {
                eprintln!("{}; trying again in {delay:?}", failure.message);
                thread::sleep(*delay);
            }
            result => return result.map_err(|failure| failure.message),
        }
    }
    download_once(agent, url, destination).map_err(|failure| failure.message)
}

/// Why one try of a download failed.
struct DownloadFailure {
    message: String,
    /// Whether a new try may succeed, as after a server error.
    may_pass: bool,
}

/// Whether a request that failed with `error` may succeed when it is tried
/// again: the server had a problem or was too busy, or the connection
/// failed. A file that doesn't exist stays missing, and a download that used
/// up [`DOWNLOAD_TIMEOUT`] would only do so again.
fn may_pass(error: &ureq::Error) -> bool {
    match error {
        ureq::Error::StatusCode(status) => matches!(status, 408 | 429 | 500..=599),
        ureq::Error::Timeout(timeout) => !matches!(timeout, ureq::Timeout::Global),
        ureq::Error::Io(_) | ureq::Error::ConnectionFailed | ureq::Error::HostNotFound => true,
        _ => false,
    }
}

/// Tries to download `url` to `destination` once.
fn download_once(
    agent: &ureq::Agent,
    url: &str,
    destination: &Path,
) -> Result<(), DownloadFailure> {
    let response = agent.get(url).call().map_err(|error| DownloadFailure {
        message: format!("failed to download {url}: {error}"),
        may_pass: may_pass(&error),
    })?;
    let part = part_file(destination);
    let written = fs::File::create(&part)
        .map_err(|error| DownloadFailure {
            message: format!("failed to create {}: {error}", part.display()),
            may_pass: false,
        })
        .and_then(|mut file| {
            copy_body(response.into_body().into_reader(), &mut file).map_err(|failure| {
                DownloadFailure {
                    message: format!("failed to download {url}: {}", failure.message),
                    ..failure
                }
            })
        })
        .and_then(|()| {
            fs::rename(&part, destination).map_err(|error| DownloadFailure {
                message: format!(
                    "failed to move {} to {}: {error}",
                    part.display(),
                    destination.display()
                ),
                may_pass: false,
            })
        });
    if written.is_err() {
        let _ = fs::remove_file(&part);
    }
    written
}

/// Copies a response's `body` to `file`. Unlike with [`std::io::copy`], the
/// failure tells whether reading or writing failed: a lost connection may
/// pass, a full disk doesn't.
fn copy_body(body: impl Read, file: &mut impl Write) -> Result<(), DownloadFailure> {
    let mut body = BufReader::with_capacity(COPY_BUFFER_SIZE, body);
    loop {
        let bytes = body.fill_buf().map_err(|error| DownloadFailure {
            message: error.to_string(),
            may_pass: may_pass(&ureq::Error::from(error)),
        })?;
        if bytes.is_empty() {
            return Ok(());
        }
        file.write_all(bytes).map_err(|error| DownloadFailure {
            message: error.to_string(),
            may_pass: false,
        })?;
        let length = bytes.len();
        body.consume(length);
    }
}

/// Where a download to `destination` is written until it is complete:
/// `destination` with `.part` added to its name.
fn part_file(destination: &Path) -> PathBuf {
    let mut name = destination.as_os_str().to_owned();
    name.push(".part");
    PathBuf::from(name)
}

/// Downloads `url` to `destination`.
///
/// # Errors
///
/// When the download fails or `destination` can't be written.
pub fn download(url: &str, destination: &Path) -> Result<(), String> {
    download_with(&agent(), url, destination)
}

/// Downloads each URL to its destination, several at a time. A worker
/// thread stops at its first failure, while the others go on until the list
/// is done.
///
/// # Errors
///
/// One of the downloads that failed (the one of the lowest-numbered worker
/// that had a failure).
pub fn download_all(downloads: &[(PathBuf, String)]) -> Result<(), String> {
    let agent = agent();
    let next = AtomicUsize::new(0);
    thread::scope(|scope| {
        let workers: Vec<_> = (0..PARALLEL_DOWNLOADS.min(downloads.len()))
            .map(|_| {
                scope.spawn(|| {
                    while let Some((destination, url)) =
                        downloads.get(next.fetch_add(1, Ordering::Relaxed))
                    {
                        download_with(&agent, url, destination)?;
                    }
                    Ok(())
                })
            })
            .collect();
        workers
            .into_iter()
            .try_for_each(|worker| worker.join().expect("a download thread panicked"))
    })
}

/// The SHA-256 checksum of `bytes` in lowercase hexadecimal.
#[must_use]
pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Whether the file at `path` exists and has the SHA-256 checksum
/// `expected`, in lowercase hexadecimal.
#[must_use]
pub fn has_checksum(path: &Path, expected: &str) -> bool {
    fs::read(path).is_ok_and(|bytes| sha256_hex(&bytes) == expected)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io;
    use std::net::TcpListener;

    /// Starts a web server that answers one request with each of `statuses`
    /// and the body `game`, and gives its address. Its thread returns how
    /// many requests came.
    fn serve(statuses: &'static [&str]) -> (String, thread::JoinHandle<usize>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/game.gb", listener.local_addr().unwrap());
        let server = thread::spawn(move || {
            for status in statuses {
                let (mut stream, _) = listener.accept().unwrap();
                let request = BufReader::new(stream.try_clone().unwrap());
                assert!(
                    request
                        .lines()
                        .any(|line| line.is_ok_and(|line| line.is_empty()))
                );
                write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: 4\r\nConnection: close\r\n\r\ngame"
                )
                .unwrap();
            }
            listener.set_nonblocking(true).unwrap();
            statuses.len() + listener.incoming().take_while(Result::is_ok).count()
        });
        (url, server)
    }

    /// Downloads from a server that answers with `statuses`, with two new
    /// tries and no wait, and gives the result, the file and the number of
    /// requests.
    fn download_from(
        name: &str,
        statuses: &'static [&str],
    ) -> (Result<(), String>, Option<Vec<u8>>, usize) {
        let (url, server) = serve(statuses);
        let agent = ureq::Agent::new_with_config(ureq::Agent::config_builder().proxy(None).build());
        let destination =
            env::temp_dir().join(format!("nubo-download-{}-{name}", std::process::id()));
        let result = download_with_retries(&agent, &url, &destination, &[Duration::ZERO; 2]);
        let file = fs::read(&destination).ok();
        let _ = fs::remove_file(&destination);
        (result, file, server.join().unwrap())
    }

    #[test]
    fn a_server_error_is_tried_again() {
        let (result, file, requests) =
            download_from("retry", &["503 Service Unavailable", "200 OK"]);
        assert_eq!(result, Ok(()));
        assert_eq!(file.as_deref(), Some(&b"game"[..]));
        assert_eq!(requests, 2);
    }

    #[test]
    fn a_server_that_keeps_failing_fails_the_download() {
        let (result, file, requests) = download_from("failing", &["503 Service Unavailable"; 3]);
        assert!(result.unwrap_err().contains("503"));
        assert_eq!(file, None);
        assert_eq!(requests, 3);
    }

    /// A connection that is lost, or a disk that is full, at the first byte.
    struct Broken(io::ErrorKind);

    impl Read for Broken {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(self.0.into())
        }
    }

    impl Write for Broken {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(self.0.into())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_lost_connection_may_pass_but_a_full_disk_does_not() {
        let lost = copy_body(Broken(io::ErrorKind::ConnectionReset), &mut Vec::new());
        assert!(lost.is_err_and(|failure| failure.may_pass));
        let full = copy_body(&b"game"[..], &mut Broken(io::ErrorKind::StorageFull));
        assert!(full.is_err_and(|failure| !failure.may_pass));
    }

    #[test]
    fn a_missing_file_is_not_tried_again() {
        let (result, file, requests) = download_from("missing", &["404 Not Found"]);
        assert!(result.unwrap_err().contains("404"));
        assert_eq!(file, None);
        assert_eq!(requests, 1);
    }

    #[test]
    fn checksums_are_lowercase_hexadecimal_sha256() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn a_missing_file_has_no_checksum() {
        assert!(!has_checksum(Path::new("/no/such/file"), &sha256_hex(b"")));
    }

    #[test]
    fn downloads_are_written_next_to_their_destination() {
        assert_eq!(
            part_file(Path::new("roms/game.zip")),
            Path::new("roms/game.zip.part")
        );
    }

    #[test]
    fn nothing_to_download_downloads_nothing() {
        assert_eq!(download_all(&[]), Ok(()));
    }
}
