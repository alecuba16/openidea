//! Tests for the .NET Source Link slice of `dotnet_symbols.rs` (the upstream file
//! also tests symbol-server prefetch and ILSpy decompilation, not ported).

use super::*;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// A PE32+ image with one section holding a debug directory of `entries` (type, minor, data).
fn fake_pe(entries: &[(u32, u16, Vec<u8>)]) -> Vec<u8> {
    let (header, optional_size, raw, va) = (0x80usize, 240usize, 0x200usize, 0x1000u32);
    let mut data = vec![0u8; entries.len() * 28];
    for (i, (kind, minor, payload)) in entries.iter().enumerate() {
        let ptr = raw + data.len();
        let e = i * 28;
        data[e + 10..e + 12].copy_from_slice(&minor.to_le_bytes());
        data[e + 12..e + 16].copy_from_slice(&kind.to_le_bytes());
        data[e + 16..e + 20].copy_from_slice(&(payload.len() as u32).to_le_bytes());
        data[e + 24..e + 28].copy_from_slice(&(ptr as u32).to_le_bytes());
        data.extend(payload);
    }
    let mut pe = vec![0u8; raw];
    pe[..2].copy_from_slice(b"MZ");
    pe[0x3c..0x40].copy_from_slice(&(header as u32).to_le_bytes());
    pe[header..header + 4].copy_from_slice(b"PE\0\0");
    pe[header + 6..header + 8].copy_from_slice(&1u16.to_le_bytes());
    pe[header + 20..header + 22].copy_from_slice(&(optional_size as u16).to_le_bytes());
    let optional = header + 24;
    pe[optional..optional + 2].copy_from_slice(&0x20bu16.to_le_bytes());
    let debug_dir = optional + 112 + 6 * 8;
    pe[debug_dir..debug_dir + 4].copy_from_slice(&va.to_le_bytes());
    pe[debug_dir + 4..debug_dir + 8].copy_from_slice(&((entries.len() * 28) as u32).to_le_bytes());
    let section = optional + optional_size;
    let len = data.len() as u32;
    for (o, v) in [(8, len), (12, va), (16, len), (20, raw as u32)] {
        pe[section + o..section + o + 4].copy_from_slice(&v.to_le_bytes());
    }
    pe.extend(data);
    pe
}

fn codeview(path: &str) -> Vec<u8> {
    let mut v = b"RSDS".to_vec();
    v.extend([0x28, 0x73, 0xd7, 0xeb, 0xf5, 0x2f, 0x23, 0x45, 0xbe, 0xac, 0xc8, 0x9c, 0xe2, 0x22, 0x79, 0x41]);
    v.extend(1u32.to_le_bytes());
    v.extend(path.as_bytes());
    v.push(0);
    v
}

#[test]
fn reads_the_debug_directory_of_the_dll() {
    let info = debug_info(&fake_pe(&[(2, 0x504d, codeview("Lib.pdb"))])).unwrap();
    assert_eq!(info.pdb, "Lib.pdb");
    assert_eq!(debug_info(b"not a PE"), None);
}

#[test]
fn reads_the_source_link_of_an_embedded_pdb() {
    use std::io::Write;
    let pdb = br#"BSJB....junk"documents" here {"documents":{"/_/*":"https://raw.example.com/o/r/abc/*"}}\x00tail"#;
    let mut z = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
    z.write_all(pdb).unwrap();
    let mut blob = b"MPDB".to_vec();
    blob.extend((pdb.len() as u32).to_le_bytes());
    blob.extend(z.finish().unwrap());
    let dir = tempfile::tempdir().unwrap();
    let dll = dir.path().join("Lib.dll");
    std::fs::write(&dll, fake_pe(&[(2, 0x504d, codeview("Lib.pdb")), (17, 0x100, blob)])).unwrap();
    let docs = source_link(&read_pdb(&dll).unwrap()).unwrap();
    assert_eq!(docs["/_/*"], "https://raw.example.com/o/r/abc/*");
}

#[test]
fn source_link_mapping() {
    let docs = json!({
        "/_/*": "https://raw.githubusercontent.com/o/r/sha/*",
        "/_/external/lib/*": "https://raw.githubusercontent.com/o/lib/sha2/*",
        "C:\\agent\\_work\\1\\s\\*": "https://dev.azure.com/o/p/_apis/git/repositories/r/items?api-version=1.0&versionType=commit&version=sha&path=/*",
        "/exact/File.cs": "https://example.com/File.cs",
    });
    let docs = docs.as_object().unwrap();
    let map = |d: &str| map_document(docs, d);
    assert_eq!(map("/_/Src/A.cs").unwrap(), "https://raw.githubusercontent.com/o/r/sha/Src/A.cs");
    // The longest prefix wins.
    assert_eq!(map("/_/external/lib/B.cs").unwrap(), "https://raw.githubusercontent.com/o/lib/sha2/B.cs");
    // Windows paths: case-insensitive, backslashes become slashes.
    assert_eq!(
        map("c:\\Agent\\_work\\1\\s\\src\\My Dir\\C#.cs").unwrap(),
        "https://dev.azure.com/o/p/_apis/git/repositories/r/items?api-version=1.0&versionType=commit&version=sha&path=/src/My%20Dir/C%23.cs"
    );
    assert_eq!(map("/exact/file.cs").unwrap(), "https://example.com/File.cs");
    assert_eq!(map("/elsewhere/D.cs"), None);
}

#[test]
fn source_cache_paths_stay_inside_the_cache() {
    let cache = Path::new("/c");
    assert_eq!(
        source_cache_path(cache, "https://raw.githubusercontent.com/o/r/sha/Src/A%20B.cs").unwrap(),
        Path::new("/c/sourcelink/raw.githubusercontent.com/o/r/sha/Src/A B.cs")
    );
    let escaped = source_cache_path(cache, "https://h/a/%2e%2e/%2E%2E/..%2f..%2fx.cs").unwrap();
    assert!(escaped.starts_with("/c/sourcelink/h"), "{escaped:?}");
    assert!(!escaped.components().any(|c| c == std::path::Component::ParentDir), "{escaped:?}");
    assert_eq!(source_cache_path(cache, "file:///etc/passwd"), None);
    assert_eq!(source_cache_path(cache, "https://host-only"), None);
}

/// A minimal HTTP server answering with `respond` on the loopback interface only.
async fn serve(
    respond: impl Fn(&str, &str) -> Option<(&'static str, &'static str, Vec<u8>)> + Send + Sync + 'static,
) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let respond = Arc::new(respond);
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let respond = respond.clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let n = socket.read(&mut buf).await.unwrap_or(0);
                let request = String::from_utf8_lossy(&buf[..n]).into_owned();
                let path = request.split(' ').nth(1).unwrap_or("/").to_owned();
                match respond(&path, &request) {
                    Some((status, kind, body)) => {
                        let head = format!(
                            "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        let _ = socket.write_all(head.as_bytes()).await;
                        let _ = socket.write_all(&body).await;
                    }
                    None => tokio::time::sleep(Duration::from_secs(60)).await,
                }
            });
        }
    });
    format!("http://{addr}")
}

fn http() -> reqwest::Client {
    ide_http::client::build(&Default::default()).unwrap()
}

/// A port nothing listens on.
async fn closed_port() -> String {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    drop(l);
    format!("http://{addr}")
}

#[tokio::test]
async fn fetch_source_caches_and_explains_failures() {
    let base = serve(|path, _| match path {
        "/o/r/sha/A.cs" => Some(("200 OK", "text/plain; charset=utf-8", b"class A {}".to_vec())),
        "/o/private/sha/A.cs" => Some(("401 Unauthorized", "text/plain", vec![])),
        "/o/signin/sha/A.cs" => Some(("200 OK", "text/html", b"<html>Sign in</html>".to_vec())),
        _ => Some(("404 Not Found", "text/plain", vec![])),
    })
    .await;
    let cache = tempfile::tempdir().unwrap();
    let client = http();
    let url = format!("{base}/o/r/sha/A.cs");
    let path = fetch_source_into(&client, cache.path(), &url).await.unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "class A {}");
    assert!(path.starts_with(cache.path().join("sourcelink")));
    // Cached: no request needed.
    assert_eq!(fetch_source_into(&http(), cache.path(), &url).await.unwrap(), path);

    let err = |u: &str| {
        let (client, cache, url) = (client.clone(), cache.path().to_owned(), format!("{base}{u}"));
        async move { fetch_source_into(&client, &cache, &url).await.unwrap_err().to_string() }
    };
    assert!(err("/o/private/sha/A.cs").await.contains("needs authentication"));
    assert!(err("/o/signin/sha/A.cs").await.contains("sign-in"));
    assert!(err("/o/gone/sha/A.cs").await.contains("404"));
    let offline = fetch_source_into(&client, cache.path(), &format!("{}/o/r/sha/B.cs", closed_port().await)).await;
    assert!(offline.unwrap_err().to_string().contains("offline"));
    // No partial or failed file is left behind.
    assert!(!cache.path().join("sourcelink").join(base.trim_start_matches("http://")).join("o/private").exists());
}

#[tokio::test]
async fn a_cancelled_source_download_leaves_no_file() {
    let base = serve(|_, _| None).await;
    let cache = tempfile::tempdir().unwrap();
    let url = format!("{base}/o/r/sha/Slow.cs");
    let (client, dir, u) = (http(), cache.path().to_owned(), url.clone());
    let task = tokio::spawn(async move { fetch_source_into(&client, &dir, &u).await });
    tokio::time::sleep(Duration::from_millis(200)).await;
    task.abort();
    assert!(task.await.unwrap_err().is_cancelled());
    assert!(!source_cache_path(cache.path(), &url).unwrap().exists());
}
