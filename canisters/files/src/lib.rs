//! Files canister: stores receipts and documents for one organization (#79;
//! decision 0017 #2, design doc module 14).
//!
//! Nobody uploads or downloads without a ticket from the organization canister.
//! The ticket is short-lived and single-use; this canister redeems it there
//! (an inter-canister call that canister accepts only from its own files
//! canister) and learns the file's id, uploader, size and SHA-256. Uploads come
//! in 1 MiB chunks from the uploader only, can resume after an interruption, and
//! are checked against the SHA-256 before the organization canister is told the
//! file is stored. A redeemed download ticket opens the file to that caller for
//! ten minutes, chunk by chunk.

use candid::{CandidType, Principal};
use ic_stable_structures::memory_manager::{MemoryId, MemoryManager, VirtualMemory};
use ic_stable_structures::storable::Bound;
use ic_stable_structures::{DefaultMemoryImpl, StableBTreeMap, Storable};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;

/// Name reported by `health`, used by smoke tests after each deploy.
pub const CANISTER_NAME: &str = "files";
pub const CHUNK_BYTES: u64 = 1024 * 1024;
/// Matches the organization canister's cap; a ticket never declares more.
pub const MAX_FILE_BYTES: u64 = 10 * 1024 * 1024;
pub const DOWNLOAD_WINDOW_NS: u64 = 10 * 60 * 1_000_000_000;
/// An upload left unfinished this long is removed with its chunks (#200).
pub const UNFINISHED_UPLOAD_NS: u64 = 24 * 60 * 60 * 1_000_000_000;

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Health {
    pub canister: String,
    pub version: String,
    /// Wasm heap in use, in bytes (#40); absent outside a canister.
    pub heap_bytes: Option<u64>,
}

/// Builds the health report without touching the IC system API, so it can be unit tested.
pub fn health_report() -> Health {
    Health {
        canister: CANISTER_NAME.to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        heap_bytes: heap_bytes(),
    }
}

/// Wasm heap in use, in bytes (#40): the cycles monitor compares it with the
/// canister's Wasm memory limit. None outside a canister.
pub fn heap_bytes() -> Option<u64> {
    #[cfg(target_arch = "wasm32")]
    {
        Some(core::arch::wasm32::memory_size(0) as u64 * 65_536)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        None
    }
}

// ---------------------------------------------------------------- types shared with the organization canister

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilePurpose {
    Upload,
    Download,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct FileGrant {
    pub file_id: u64,
    pub owner: Principal,
    pub mime: String,
    pub size: u64,
    pub sha256: Vec<u8>,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum ApiError {
    Denied(String),
    NotFound(String),
    Invalid(String),
    Internal,
}

pub type FilesResult<T> = Result<T, ApiError>;

// ---------------------------------------------------------------- this canister's interface

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct UploadStart {
    pub file_id: u64,
    pub size: u64,
    pub chunk_bytes: u64,
    pub chunks: u32,
    /// Chunks already received (an interrupted upload resumes from here).
    pub have: Vec<u32>,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct DownloadStart {
    pub file_id: u64,
    pub mime: String,
    pub size: u64,
    pub chunks: u32,
    pub sha256: Vec<u8>,
    pub open_until_ns: u64,
}

/// A file as kept here.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct FileRec {
    pub owner: Principal,
    pub mime: String,
    pub size: u64,
    pub sha256: Vec<u8>,
    pub complete: bool,
    /// The organization canister has been told it is stored.
    pub confirmed: bool,
    /// When the upload began; records from before #200 get it at the first sweep.
    pub started_ns: Option<u64>,
}

impl Storable for FileRec {
    fn to_bytes(&self) -> Cow<'_, [u8]> {
        Cow::Owned(candid::encode_one(self).expect("encode file record"))
    }
    fn into_bytes(self) -> Vec<u8> {
        candid::encode_one(&self).expect("encode file record")
    }
    fn from_bytes(bytes: Cow<'_, [u8]>) -> Self {
        candid::decode_one(&bytes).expect("decode file record")
    }
    const BOUND: Bound = Bound::Unbounded;
}

pub fn chunks_of(size: u64) -> u32 {
    size.div_ceil(CHUNK_BYTES) as u32
}

/// The exact length chunk `index` must have.
pub fn chunk_len(size: u64, index: u32) -> Option<u64> {
    let n = chunks_of(size);
    if index >= n {
        return None;
    }
    if index + 1 < n {
        Some(CHUNK_BYTES)
    } else {
        Some(size - CHUNK_BYTES * (n as u64 - 1))
    }
}

type Mem = VirtualMemory<DefaultMemoryImpl>;

thread_local! {
    static MM: RefCell<MemoryManager<DefaultMemoryImpl>> =
        RefCell::new(MemoryManager::init(DefaultMemoryImpl::default()));
    static FILES: RefCell<StableBTreeMap<u64, FileRec, Mem>> =
        RefCell::new(StableBTreeMap::init(MM.with(|m| m.borrow().get(MemoryId::new(0)))));
    static CHUNKS: RefCell<StableBTreeMap<(u64, u32), Vec<u8>, Mem>> =
        RefCell::new(StableBTreeMap::init(MM.with(|m| m.borrow().get(MemoryId::new(1)))));
    /// Open downloads: (caller, file) → until when. Short-lived, so kept on the heap.
    static DOWNLOADS: RefCell<HashMap<(Principal, u64), u64>> = RefCell::new(HashMap::new());
}

fn invalid(m: &str) -> ApiError {
    ApiError::Invalid(m.to_string())
}

// ---------------------------------------------------------------- rules (no system API, unit tested)

/// Starts or resumes an upload once the organization canister has redeemed the
/// caller's ticket.
pub fn start_upload(g: &FileGrant, now_ns: u64) -> FilesResult<UploadStart> {
    if g.size == 0 || g.size > MAX_FILE_BYTES || g.sha256.len() != 32 {
        return Err(invalid("the ticket's file size or SHA-256 is not valid"));
    }
    let rec = FILES.with(|f| f.borrow().get(&g.file_id));
    if let Some(r) = &rec {
        if r.complete {
            return Err(invalid("that file is already stored"));
        }
        if r.owner != g.owner || r.size != g.size || r.sha256 != g.sha256 {
            return Err(ApiError::Denied(
                "that file belongs to another upload".into(),
            ));
        }
    } else {
        FILES.with(|f| {
            f.borrow_mut().insert(
                g.file_id,
                FileRec {
                    owner: g.owner,
                    mime: g.mime.clone(),
                    size: g.size,
                    sha256: g.sha256.clone(),
                    complete: false,
                    confirmed: false,
                    started_ns: Some(now_ns),
                },
            )
        });
    }
    let n = chunks_of(g.size);
    let have = CHUNKS.with(|c| {
        let c = c.borrow();
        (0..n)
            .filter(|i| c.contains_key(&(g.file_id, *i)))
            .collect()
    });
    Ok(UploadStart {
        file_id: g.file_id,
        size: g.size,
        chunk_bytes: CHUNK_BYTES,
        chunks: n,
        have,
    })
}

/// Takes one chunk from the uploader.
pub fn put(caller: Principal, file_id: u64, index: u32, bytes: Vec<u8>) -> FilesResult<()> {
    let r = FILES
        .with(|f| f.borrow().get(&file_id))
        .ok_or_else(|| ApiError::NotFound(format!("upload {file_id}")))?;
    if r.owner != caller {
        return Err(ApiError::Denied(
            "only the uploader sends its chunks".into(),
        ));
    }
    if r.complete {
        return Err(invalid("that file is already stored"));
    }
    match chunk_len(r.size, index) {
        Some(len) if len == bytes.len() as u64 => {}
        Some(len) => return Err(invalid(&format!("chunk {index} must be {len} bytes"))),
        None => return Err(invalid(&format!("the file has no chunk {index}"))),
    }
    CHUNKS.with(|c| c.borrow_mut().insert((file_id, index), bytes));
    Ok(())
}

/// Checks every chunk is in and the SHA-256 matches. A mismatch drops the chunks
/// so the upload starts over. Returns the SHA-256 to confirm.
pub fn complete(caller: Principal, file_id: u64) -> FilesResult<Vec<u8>> {
    let mut r = FILES
        .with(|f| f.borrow().get(&file_id))
        .ok_or_else(|| ApiError::NotFound(format!("upload {file_id}")))?;
    if r.owner != caller {
        return Err(ApiError::Denied(
            "only the uploader finishes its upload".into(),
        ));
    }
    if r.complete {
        return Ok(r.sha256);
    }
    let n = chunks_of(r.size);
    let mut hash = Sha256::new();
    let missing = CHUNKS.with(|c| {
        let c = c.borrow();
        let mut missing = Vec::new();
        for i in 0..n {
            match c.get(&(file_id, i)) {
                Some(b) => hash.update(&b),
                None => missing.push(i),
            }
        }
        missing
    });
    if !missing.is_empty() {
        return Err(invalid(&format!("chunks still missing: {missing:?}")));
    }
    if hash.finalize().as_slice() != r.sha256.as_slice() {
        CHUNKS.with(|c| {
            let mut c = c.borrow_mut();
            for i in 0..n {
                c.remove(&(file_id, i));
            }
        });
        return Err(invalid(
            "the file doesn't match its SHA-256; upload it again",
        ));
    }
    r.complete = true;
    let sha = r.sha256.clone();
    FILES.with(|f| f.borrow_mut().insert(file_id, r));
    Ok(sha)
}

/// Removes uploads left unfinished for a day, with their chunks. A record with
/// no start time (from before #200) gets one now. Returns how many went.
pub fn sweep(now_ns: u64) -> usize {
    let mut stale = Vec::new();
    let mut undated = Vec::new();
    FILES.with(|f| {
        for e in f.borrow().iter() {
            let (id, r) = (*e.key(), e.value());
            if r.complete {
                continue;
            }
            match r.started_ns {
                None => undated.push((id, r)),
                Some(t) if now_ns.saturating_sub(t) >= UNFINISHED_UPLOAD_NS => stale.push((id, r)),
                Some(_) => {}
            }
        }
    });
    FILES.with(|f| {
        let mut f = f.borrow_mut();
        for (id, mut r) in undated {
            r.started_ns = Some(now_ns);
            f.insert(id, r);
        }
    });
    for (id, r) in &stale {
        CHUNKS.with(|c| {
            let mut c = c.borrow_mut();
            for i in 0..chunks_of(r.size) {
                c.remove(&(*id, i));
            }
        });
        FILES.with(|f| f.borrow_mut().remove(id));
    }
    stale.len()
}

pub fn mark_confirmed(file_id: u64) {
    FILES.with(|f| {
        let mut f = f.borrow_mut();
        if let Some(mut r) = f.get(&file_id) {
            r.confirmed = true;
            f.insert(file_id, r);
        }
    });
}

/// Opens a stored file to `caller` for ten minutes once its download ticket is redeemed.
pub fn open(caller: Principal, g: &FileGrant, now_ns: u64) -> FilesResult<DownloadStart> {
    let r = FILES
        .with(|f| f.borrow().get(&g.file_id))
        .filter(|r| r.complete)
        .ok_or_else(|| ApiError::NotFound(format!("file {}", g.file_id)))?;
    let until = now_ns + DOWNLOAD_WINDOW_NS;
    DOWNLOADS.with(|d| {
        let mut d = d.borrow_mut();
        d.retain(|_, t| *t > now_ns);
        d.insert((caller, g.file_id), until);
    });
    Ok(DownloadStart {
        file_id: g.file_id,
        mime: r.mime,
        size: r.size,
        chunks: chunks_of(r.size),
        sha256: r.sha256,
        open_until_ns: until,
    })
}

/// One chunk of a file the caller has open.
pub fn chunk(caller: Principal, file_id: u64, index: u32, now_ns: u64) -> FilesResult<Vec<u8>> {
    let open = DOWNLOADS.with(|d| d.borrow().get(&(caller, file_id)).copied());
    if !open.is_some_and(|t| t > now_ns) {
        return Err(ApiError::Denied(
            "open the file with a download ticket first".into(),
        ));
    }
    CHUNKS
        .with(|c| c.borrow().get(&(file_id, index)))
        .ok_or_else(|| ApiError::NotFound(format!("chunk {index}")))
}

/// Does the caller have an upload in progress? (cost filter for chunks)
pub fn uploading(caller: Principal) -> bool {
    FILES.with(|f| {
        f.borrow()
            .iter()
            .any(|e| !e.value().complete && e.value().owner == caller)
    })
}

// ---------------------------------------------------------------- endpoints

#[cfg(target_arch = "wasm32")]
fn organization() -> FilesResult<Principal> {
    let name = "PUBLIC_CANISTER_ID:organization";
    if !ic_cdk::api::env_var_name_exists(name) {
        return Err(ApiError::Internal);
    }
    Principal::from_text(ic_cdk::api::env_var_value(name)).map_err(|_| ApiError::Internal)
}

#[cfg(target_arch = "wasm32")]
async fn redeem(ticket: Vec<u8>, purpose: FilePurpose) -> FilesResult<FileGrant> {
    let caller = ic_cdk::api::msg_caller();
    let reply = ic_cdk::call::Call::bounded_wait(organization()?, "redeem_file_ticket")
        .with_args(&(ticket, caller, purpose))
        .await
        .map_err(|_| invalid("could not reach the organization; try again"))?;
    let g: FilesResult<FileGrant> = reply.candid().map_err(|_| ApiError::Internal)?;
    let g = g?;
    if purpose == FilePurpose::Upload && g.owner != caller {
        return Err(ApiError::Denied("that ticket is for someone else".into()));
    }
    Ok(g)
}

#[cfg(not(target_arch = "wasm32"))]
async fn redeem(_ticket: Vec<u8>, _purpose: FilePurpose) -> FilesResult<FileGrant> {
    Err(ApiError::Internal)
}

/// Starts the hourly sweep of unfinished uploads (on install and upgrade).
fn arm() {
    #[cfg(target_arch = "wasm32")]
    ic_cdk_timers::set_timer_interval(std::time::Duration::from_secs(3_600), || async {
        sweep(ic_cdk::api::time());
    });
}

#[ic_cdk::init]
fn init() {
    arm();
}

#[ic_cdk::post_upgrade]
fn post_upgrade() {
    arm();
}

/// Liveness check used by the deploy pipeline's smoke test.
#[ic_cdk::query]
fn health() -> Health {
    health_report()
}

/// Starts (or resumes) an upload with a ticket from the organization canister.
#[ic_cdk::update]
async fn begin_upload(ticket: Vec<u8>) -> FilesResult<UploadStart> {
    let g = redeem(ticket, FilePurpose::Upload).await?;
    start_upload(&g, ic_cdk::api::time())
}

/// Sends chunk `index` (1 MiB; the last one shorter). Uploader only.
#[ic_cdk::update]
fn put_chunk(file_id: u64, index: u32, bytes: Vec<u8>) -> FilesResult<()> {
    put(ic_cdk::api::msg_caller(), file_id, index, bytes)
}

/// Checks the SHA-256 and tells the organization canister the file is stored.
/// Safe to call again if that last step failed.
#[ic_cdk::update]
async fn finish_upload(file_id: u64) -> FilesResult<()> {
    let sha = complete(ic_cdk::api::msg_caller(), file_id)?;
    #[cfg(target_arch = "wasm32")]
    {
        let reply = ic_cdk::call::Call::bounded_wait(organization()?, "file_stored")
            .with_args(&(file_id, sha))
            .await
            .map_err(|_| invalid("stored, but the organization didn't answer; finish again"))?;
        let r: FilesResult<()> = reply.candid().map_err(|_| ApiError::Internal)?;
        r?;
    }
    #[cfg(not(target_arch = "wasm32"))]
    let _ = sha;
    mark_confirmed(file_id);
    Ok(())
}

/// Opens a file for ten minutes with a download ticket.
#[ic_cdk::update]
async fn open_download(ticket: Vec<u8>) -> FilesResult<DownloadStart> {
    let g = redeem(ticket, FilePurpose::Download).await?;
    open(ic_cdk::api::msg_caller(), &g, ic_cdk::api::time())
}

/// One chunk of an open file.
#[ic_cdk::query]
fn get_chunk(file_id: u64, index: u32) -> FilesResult<Vec<u8>> {
    chunk(
        ic_cdk::api::msg_caller(),
        file_id,
        index,
        ic_cdk::api::time(),
    )
}

/// Cost filter only (not a security check): no anonymous calls, and chunks only
/// from someone with an upload in progress.
#[ic_cdk::inspect_message]
fn inspect_message() {
    let caller = ic_cdk::api::msg_caller();
    let signed_in = caller != Principal::anonymous();
    let controller = ic_cdk::api::is_controller(&caller);
    if accepts(
        &ic_cdk::api::msg_method_name(),
        signed_in,
        controller,
        || uploading(caller),
    ) {
        ic_cdk::api::accept_message();
    }
}

/// Which ingress messages the canister accepts. `health` is a query: as a paid
/// update only controllers may call it (#463); the scripts read it with
/// `--query`.
pub fn accepts(
    method: &str,
    signed_in: bool,
    controller: bool,
    uploading: impl FnOnce() -> bool,
) -> bool {
    match method {
        "health" => controller,
        "begin_upload" | "finish_upload" | "open_download" => signed_in,
        "put_chunk" => signed_in && uploading(),
        _ => false,
    }
}

ic_cdk::export_candid!();

#[cfg(test)]
mod tests {
    use super::*;

    fn who(n: u8) -> Principal {
        Principal::from_slice(&[n; 29])
    }

    fn grant(id: u64, data: &[u8]) -> FileGrant {
        FileGrant {
            file_id: id,
            owner: who(1),
            mime: "image/jpeg".into(),
            size: data.len() as u64,
            sha256: Sha256::digest(data).to_vec(),
        }
    }

    #[test]
    fn ingress_filter_keeps_paid_health_calls_for_controllers() {
        // health as a paid update: controllers only (#463); everyone reads the query.
        assert!(accepts("health", false, true, || false));
        assert!(!accepts("health", false, false, || false));
        assert!(!accepts("health", true, false, || false));
        assert!(accepts("begin_upload", true, false, || false));
        assert!(!accepts("begin_upload", false, false, || true));
        assert!(accepts("put_chunk", true, false, || true));
        assert!(!accepts("put_chunk", true, false, || false));
        // Internal methods never come in from outside.
        assert!(!accepts("redeem_file_ticket", true, false, || true));
        assert!(!accepts("file_stored", true, false, || true));
    }

    #[test]
    fn health_reports_name_and_version() {
        let h = health_report();
        assert_eq!(h.canister, "files");
        assert_eq!(h.version, env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn chunk_sizes() {
        assert_eq!(chunks_of(1), 1);
        assert_eq!(chunks_of(CHUNK_BYTES), 1);
        assert_eq!(chunks_of(CHUNK_BYTES + 1), 2);
        assert_eq!(chunk_len(CHUNK_BYTES + 5, 0), Some(CHUNK_BYTES));
        assert_eq!(chunk_len(CHUNK_BYTES + 5, 1), Some(5));
        assert_eq!(chunk_len(CHUNK_BYTES + 5, 2), None);
    }

    #[test]
    fn upload_resumes_checks_the_hash_and_downloads_need_an_open_window() {
        let data: Vec<u8> = (0..(CHUNK_BYTES + 10)).map(|i| (i % 251) as u8).collect();
        let g = grant(1, &data);
        let s = start_upload(&g, 0).unwrap();
        assert_eq!((s.chunks, s.have.len()), (2, 0));
        // Someone else can't send chunks; wrong sizes are refused.
        assert!(put(who(2), 1, 0, data[..CHUNK_BYTES as usize].to_vec()).is_err());
        assert!(put(who(1), 1, 0, vec![0; 10]).is_err());
        put(who(1), 1, 0, data[..CHUNK_BYTES as usize].to_vec()).unwrap();
        assert!(complete(who(1), 1).is_err(), "a chunk is missing");
        // Interrupted: starting again reports what is already in.
        assert_eq!(start_upload(&g, 0).unwrap().have, vec![0]);
        put(who(1), 1, 1, data[CHUNK_BYTES as usize..].to_vec()).unwrap();
        assert_eq!(complete(who(1), 1).unwrap(), g.sha256);
        assert!(start_upload(&g, 0).is_err(), "already stored");
        // Download only inside the window opened by a redeemed ticket.
        assert!(chunk(who(3), 1, 0, 100).is_err());
        open(who(3), &g, 100).unwrap();
        assert_eq!(
            chunk(who(3), 1, 1, 200).unwrap(),
            data[CHUNK_BYTES as usize..]
        );
        assert!(chunk(who(3), 1, 1, 100 + DOWNLOAD_WINDOW_NS).is_err());
        assert!(chunk(who(4), 1, 1, 200).is_err());
    }

    #[test]
    fn a_wrong_hash_drops_the_chunks() {
        let mut g = grant(2, b"hello");
        g.sha256 = Sha256::digest(b"other").to_vec();
        start_upload(&g, 0).unwrap();
        put(who(1), 2, 0, b"hello".to_vec()).unwrap();
        assert!(complete(who(1), 2).is_err());
        assert!(start_upload(&g, 0).unwrap().have.is_empty());
    }

    #[test]
    fn an_upload_left_unfinished_for_a_day_is_removed() {
        let day = UNFINISHED_UPLOAD_NS;
        let abandoned = grant(3, b"left behind");
        start_upload(&abandoned, 0).unwrap();
        put(who(1), 3, 0, b"left behind".to_vec()).unwrap();
        let done = grant(4, b"kept");
        start_upload(&done, 0).unwrap();
        put(who(1), 4, 0, b"kept".to_vec()).unwrap();
        complete(who(1), 4).unwrap();
        let recent = grant(5, b"recent");
        start_upload(&recent, day / 2).unwrap();
        assert_eq!(sweep(day - 1), 0);
        assert_eq!(sweep(day), 1);
        assert!(FILES.with(|f| f.borrow().contains_key(&5)), "under a day");
        assert!(FILES.with(|f| !f.borrow().contains_key(&3)));
        assert!(CHUNKS.with(|c| !c.borrow().contains_key(&(3, 0))));
        assert!(
            CHUNKS.with(|c| c.borrow().contains_key(&(4, 0))),
            "stored files stay"
        );
        // Started again later, it begins from nothing.
        assert!(start_upload(&abandoned, day).unwrap().have.is_empty());
    }

    #[test]
    fn candid_interface_matches_committed_file() {
        let committed = include_str!("../files.did");
        let generated = __export_service();
        if std::env::var_os("UPDATE_CANDID").is_some() {
            let path = concat!(env!("CARGO_MANIFEST_DIR"), "/files.did");
            std::fs::write(path, format!("{}\n", generated.trim())).expect("write .did");
            return;
        }
        assert_eq!(
            committed.trim(),
            generated.trim(),
            "files.did is out of date: run scripts/update-candid.sh"
        );
    }
}
