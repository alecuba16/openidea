//! .NET frames under netcoredbg whose recorded source path is not on disk, done on
//! the IDE side because netcoredbg has no Source Link: a module's portable PDB is
//! read only from beside the DLL (or embedded in it), and a frame's recorded path
//! is mapped through the PDB's Source Link JSON to a URL. `fetch_source` downloads
//! it into the cache, opened read-only. Symbol-server prefetch, ILSpy decompilation
//! and Just My Code placement stay upstream-only for now (dotnet_symbols.rs:465+).

use crate::StackFrame;
use crate::session::Session;
use ide_core::{IdeError, IdeResult};
use percent_encoding::{AsciiSet, CONTROLS, utf8_percent_encode};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

pub(crate) const ADAPTER: &str = "netcoredbg";

const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_SOURCE: u64 = 20 << 20;
const MAX_PDB: u64 = 512 << 20;

/// Session-side state: module id → DLL (from `module` events) and each DLL's Source Link map.
#[derive(Default)]
pub(crate) struct DotnetState {
    modules: HashMap<String, PathBuf>,
    links: HashMap<PathBuf, Option<Arc<Map<String, Value>>>>,
}

static CACHE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// The IDE's cache folder (`<data>/cache`), set once by the host at startup.
pub fn set_cache_root(dir: PathBuf) {
    let _ = CACHE.set(dir);
}

pub(crate) fn cache_root() -> Option<PathBuf> {
    CACHE.get().cloned().or_else(|| dirs::cache_dir().map(|c| c.join("OpenIDEA")))
}

// --- PE / PDB ---------------------------------------------------------------------------

/// What a DLL's debug directory says about its PDB.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct DebugInfo {
    /// PDB file name from the CodeView record (directories dropped).
    pub pdb: String,
    /// `SHA256:<hex>` from the PDB checksum entry (the NuGet symbol server requires it).
    pub checksum: Option<String>,
    /// Raw `MPDB` blob of an embedded PDB.
    pub embedded: Option<Vec<u8>>,
}

fn u16_at(b: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(o..o + 2)?.try_into().ok()?))
}

fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
}

/// GUID bytes as stored (little-endian first three fields) → `XXXXXXXXXXXX…` upper-case.
/// Only the portable-PDB key needs it (symbol servers, dotnet_symbols.rs:130 TS), kept
/// for that lane.
#[allow(dead_code)]
fn guid_hex(g: &[u8]) -> String {
    let mut out = String::with_capacity(32);
    for i in [3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15] {
        out.push_str(&format!("{:02X}", g[i]));
    }
    out
}

pub(crate) fn debug_info(pe: &[u8]) -> Option<DebugInfo> {
    if pe.get(..2)? != b"MZ" {
        return None;
    }
    let header = u32_at(pe, 0x3c)? as usize;
    if pe.get(header..header + 4)? != b"PE\0\0" {
        return None;
    }
    let sections = u16_at(pe, header + 6)? as usize;
    let optional_size = u16_at(pe, header + 20)? as usize;
    let optional = header + 24;
    let dirs = optional + if u16_at(pe, optional)? == 0x20b { 112 } else { 96 };
    let (rva, size) = (u32_at(pe, dirs + 6 * 8)?, u32_at(pe, dirs + 6 * 8 + 4)? as usize);
    let table = optional + optional_size;
    let offset = (0..sections).find_map(|i| {
        let s = table + i * 40;
        let (virtual_size, va, raw_size, raw) =
            (u32_at(pe, s + 8)?, u32_at(pe, s + 12)?, u32_at(pe, s + 16)?, u32_at(pe, s + 20)?);
        (va <= rva && rva < va + virtual_size.max(raw_size)).then(|| (rva - va + raw) as usize)
    })?;
    let mut info = DebugInfo::default();
    for e in (0..size / 28).map(|i| offset + i * 28) {
        let (_, kind, len, ptr) =
            (u16_at(pe, e + 10)?, u32_at(pe, e + 12)?, u32_at(pe, e + 16)? as usize, u32_at(pe, e + 24)? as usize);
        let data = pe.get(ptr..ptr + len)?;
        match kind {
            // CodeView: `RSDS`, GUID, age, path. Minor version `PM` marks a portable PDB.
            2 if data.starts_with(b"RSDS") && data.len() > 24 => {
                let path = &data[24..];
                let path = String::from_utf8_lossy(&path[..path.iter().position(|b| *b == 0).unwrap_or(path.len())]);
                info.pdb = path.rsplit(['/', '\\']).next().unwrap_or_default().to_owned();
            }
            17 => info.embedded = Some(data.to_vec()),
            19 => {
                let name_end = data.iter().position(|b| *b == 0)?;
                let hex: String = data[name_end + 1..].iter().map(|b| format!("{b:02X}")).collect();
                info.checksum = Some(format!("{}:{hex}", String::from_utf8_lossy(&data[..name_end])));
            }
            _ => {}
        }
    }
    (!info.pdb.is_empty() || info.embedded.is_some()).then_some(info)
}

/// An embedded PDB: `MPDB`, uncompressed size, deflate stream.
fn inflate_embedded(blob: &[u8]) -> Option<Vec<u8>> {
    if blob.get(..4)? != b"MPDB" {
        return None;
    }
    let size = u32_at(blob, 4)? as u64;
    let mut out = Vec::with_capacity(size.min(MAX_PDB) as usize);
    flate2::read::DeflateDecoder::new(&blob[8..]).take(MAX_PDB).read_to_end(&mut out).ok()?;
    Some(out)
}

/// The Source Link JSON's `documents` map. Its custom debug information blob holds the UTF-8
/// JSON verbatim, so it is found in the PDB's blob heap by its opening.
pub(crate) fn source_link(pdb: &[u8]) -> Option<Map<String, Value>> {
    let mut from = 0;
    while let Some(i) = memchr::memmem::find(&pdb[from..], b"\"documents\"").map(|i| i + from) {
        from = i + 1;
        let start = pdb[..i].iter().rposition(|b| !b.is_ascii_whitespace())?;
        if pdb[start] != b'{' {
            continue;
        }
        let parsed = serde_json::Deserializer::from_slice(&pdb[start..]).into_iter::<Value>().next();
        if let Some(Ok(Value::Object(mut json))) = parsed
            && let Some(Value::Object(docs)) = json.remove("documents")
        {
            return Some(docs);
        }
    }
    None
}

const URL_PATH: &AsciiSet =
    &CONTROLS.add(b' ').add(b'"').add(b'#').add(b'%').add(b'<').add(b'>').add(b'?').add(b'`').add(b'{').add(b'}');

/// A document path → its Source Link URL. `*` keys match a prefix (the longest wins) and
/// the rest of the path replaces the value's `*` with `/` separators; matching ignores ASCII
/// case, as Windows-built PDBs record `C:\…` paths.
pub(crate) fn map_document(docs: &Map<String, Value>, doc: &str) -> Option<String> {
    let mut best: Option<(usize, String)> = None;
    for (key, value) in docs {
        let Some(value) = value.as_str() else { continue };
        match key.strip_suffix('*') {
            None if key.eq_ignore_ascii_case(doc) => return Some(value.to_owned()),
            None => {}
            Some(prefix) => {
                let n = prefix.len();
                let matches = doc.len() >= n
                    && doc.is_char_boundary(n)
                    && doc.as_bytes()[..n].eq_ignore_ascii_case(prefix.as_bytes());
                if matches && best.as_ref().is_none_or(|(len, _)| n > *len) {
                    let rest: Vec<String> =
                        doc[n..].split(['/', '\\']).map(|s| utf8_percent_encode(s, URL_PATH).to_string()).collect();
                    best = Some((n, value.replacen('*', &rest.join("/"), 1)));
                }
            }
        }
    }
    best.map(|(_, url)| url)
}

/// Where a Source Link URL is cached: `<cache>/sourcelink/<host>/<path…>`, keeping the file
/// name so the editor picks the language.
pub(crate) fn source_cache_path(cache: &Path, url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    let rest = rest.split(['?', '#']).next()?;
    let mut path = cache.join("sourcelink");
    let mut parts = 0;
    for part in rest.split('/').filter(|p| !p.is_empty()) {
        let decoded = percent_encoding::percent_decode_str(part).decode_utf8_lossy();
        let clean: String =
            decoded.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c }).collect();
        path.push(if clean == "." || clean == ".." { "_" } else { &clean });
        parts += 1;
    }
    (parts >= 2).then_some(path)
}

/// The PDB of `dll` netcoredbg would load: beside it, else embedded.
fn read_pdb(dll: &Path) -> Option<Vec<u8>> {
    let info = debug_info(&std::fs::read(dll).ok()?)?;
    if !info.pdb.is_empty()
        && let Ok(bytes) = std::fs::read(dll.with_file_name(&info.pdb))
    {
        return Some(bytes);
    }
    inflate_embedded(info.embedded.as_deref()?)
}

// --- frames -----------------------------------------------------------------------------

pub(crate) fn on_module_event(s: &Session, body: &Value) {
    let Some(module) = body.get("module") else { return };
    let (Some(id), Some(path)) = (module.get("id").and_then(Value::as_str), module.get("path").and_then(Value::as_str))
    else {
        return;
    };
    let mut state = s.dotnet.lock();
    if body.get("reason").and_then(Value::as_str) == Some("removed") {
        state.modules.remove(id);
        return;
    }
    if !Path::new(path).is_absolute() {
        return;
    }
    state.modules.insert(id.to_owned(), PathBuf::from(path));
}

/// Marks netcoredbg's external frames: a recorded path that isn't on disk gets its Source
/// Link URL (and the cache file as its path). Frames without symbols and decompiled
/// assemblies are upstream-only (dotnet_symbols.rs:293, `missing_source`/`decompiled`).
pub(crate) fn annotate(s: &Session, raw: &[Value], frames: &mut [StackFrame]) {
    let Some(cache) = cache_root() else { return };
    for (raw, frame) in raw.iter().zip(frames.iter_mut()) {
        let module =
            raw.get("moduleId").and_then(Value::as_str).and_then(|id| s.dotnet.lock().modules.get(id).cloned());
        let doc = raw.pointer("/source/path").and_then(Value::as_str);
        let Some(doc) = doc else { continue };
        if frame.path.as_deref().is_some_and(|p| p.exists()) {
            continue;
        }
        let url = module.and_then(|dll| {
            let docs = s.dotnet.lock().links.get(&dll).cloned();
            let docs = match docs {
                Some(docs) => docs,
                None => {
                    let docs = read_pdb(&dll).and_then(|pdb| source_link(&pdb)).map(Arc::new);
                    s.dotnet.lock().links.insert(dll, docs.clone());
                    docs
                }
            };
            map_document(&*docs?, doc)
        });
        match url.as_deref().and_then(|u| Some((u, source_cache_path(&cache, u)?))) {
            Some((url, path)) => {
                frame.source_url = Some(url.to_owned());
                frame.path = Some(path.into());
            }
            None => {}
        }
    }
}

// --- downloads --------------------------------------------------------------------------

fn client() -> IdeResult<reqwest::Client> {
    ide_http::client::shared()
}

/// Downloads a Source Link file into the cache (once); returns its path.
pub async fn fetch_source(url: &str) -> IdeResult<PathBuf> {
    let cache = cache_root().ok_or_else(|| IdeError::unavailable("No cache folder for downloaded sources"))?;
    fetch_source_into(&client()?, &cache, url).await
}

pub(crate) async fn fetch_source_into(client: &reqwest::Client, cache: &Path, url: &str) -> IdeResult<PathBuf> {
    let dest = source_cache_path(cache, url).ok_or_else(|| IdeError::invalid(format!("Not a source URL: {url}")))?;
    if dest.is_file() {
        return Ok(dest);
    }
    let response = client.get(url).timeout(REQUEST_TIMEOUT).send().await.map_err(|e| network_error(url, &e))?;
    let status = response.status();
    if matches!(status.as_u16(), 401 | 403) {
        return Err(IdeError::unavailable(format!(
            "{url} needs authentication ({status}); private repositories aren't supported yet"
        )));
    }
    if status.as_u16() == 404 {
        return Err(IdeError::not_found(format!(
            "{url} was not found (404): the repository may be private, moved, or the commit gone"
        )));
    }
    if !status.is_success() {
        return Err(IdeError::unavailable(format!("{url}: the server answered {status}")));
    }
    // A sign-in page served with 200 (Azure DevOps, some proxies) is not the source.
    let html = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|t| t.starts_with("text/html"));
    if html {
        return Err(IdeError::unavailable(format!(
            "{url} answered with a web page, likely a sign-in: private repositories aren't supported yet"
        )));
    }
    if response.content_length().is_some_and(|n| n > MAX_SOURCE) {
        return Err(IdeError::unavailable(format!("{url}: the file is larger than {} MB", MAX_SOURCE >> 20)));
    }
    let bytes = response.bytes().await.map_err(|e| network_error(url, &e))?;
    write_atomic(&dest, &bytes)?;
    Ok(dest)
}

fn network_error(url: &str, e: &reqwest::Error) -> IdeError {
    if e.is_connect() || e.is_timeout() {
        IdeError::unavailable(format!("Could not reach {} (offline?)", host_of(url)))
    } else {
        IdeError::unavailable(format!("{url}: {e}"))
    }
}

fn host_of(url: &str) -> &str {
    url.split("://").nth(1).and_then(|r| r.split('/').next()).unwrap_or(url)
}

fn write_atomic(dest: &Path, bytes: &[u8]) -> IdeResult<()> {
    let dir = dest.parent().ok_or_else(|| IdeError::invalid("no parent folder"))?;
    std::fs::create_dir_all(dir)?;
    let tmp = tempfile::NamedTempFile::new_in(dir)?;
    std::fs::write(tmp.path(), bytes)?;
    tmp.persist(dest).map_err(|e| IdeError::from(e.error))?;
    Ok(())
}
#[cfg(test)]
#[path = "dotnet_symbols_tests.rs"]
mod tests;
