//! Wasm size guards: warn well before a backend canister reaches a limit the
//! Internet Computer checks when it installs a module (`CanisterInvalidWasm`).
//! Every guard fails at about 90% or less of the IC's limit, so there is time to
//! shrink the code or plan a split before a deploy is refused. The limits are in
//! docs/icp-playbook.md ("Wasm limits"), with how to get back under each one.
//!
//! IC limits (docs.internetcomputer.org/references/resource-limits, and
//! `rs/embedders/src/wasm_utils/validation.rs` in dfinity/ic):
//! - code section: 12 MiB
//! - one function: complexity 1,000,000 (roughly 2.6 per byte of function body;
//!   PocketIC refused a 388,500-byte Candid builder at 1,011,710, #595)
//! - declared functions: 50,000
//! - exported methods (`canister_update`, `canister_query`, `canister_composite_query`): 1,000
//! - their names added up: 20,000 characters
//! - public metadata such as `candid:service` (the `.did`): 1 MiB in all
#![cfg(not(target_arch = "wasm32"))]

use integration_tests::*;

const MIB: usize = 1024 * 1024;

/// Our limits: each about 90% of the IC's, or less where the IC's number is a
/// rough conversion (function bytes to complexity).
const CODE_SECTION_LIMIT: usize = 11 * MIB;
const FUNCTION_BYTES_LIMIT: usize = 200_000;
const FUNCTIONS_LIMIT: usize = 45_000;
const METHODS_LIMIT: usize = 900;
const METHOD_NAMES_LIMIT: usize = 18_000;
const DID_LIMIT: usize = 900 * 1024;

#[derive(Default, Debug)]
struct Shape {
    total: usize,
    code_section: usize,
    functions: usize,
    largest_function: usize,
    methods: usize,
    method_names: usize,
}

fn leb(b: &[u8], at: &mut usize) -> usize {
    let (mut v, mut shift) = (0usize, 0);
    loop {
        let byte = b[*at];
        *at += 1;
        v |= usize::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return v;
        }
        shift += 7;
    }
}

/// Reads the parts of a module the IC limits, without a Wasm parser crate.
fn shape(wasm: &[u8]) -> Shape {
    assert_eq!(&wasm[..4], b"\0asm", "not a Wasm module");
    let mut s = Shape {
        total: wasm.len(),
        ..Shape::default()
    };
    let mut at = 8;
    while at < wasm.len() {
        let id = wasm[at];
        at += 1;
        let len = leb(wasm, &mut at);
        let (start, end) = (at, at + len);
        match id {
            // Exports: name, kind, index.
            7 => {
                let mut p = start;
                for _ in 0..leb(wasm, &mut p) {
                    let n = leb(wasm, &mut p);
                    let name = std::str::from_utf8(&wasm[p..p + n]).expect("utf-8 export name");
                    p += n;
                    let kind = wasm[p];
                    p += 1;
                    leb(wasm, &mut p);
                    if kind != 0 {
                        continue;
                    }
                    for prefix in [
                        "canister_update ",
                        "canister_query ",
                        "canister_composite_query ",
                    ] {
                        if let Some(method) = name.strip_prefix(prefix) {
                            s.methods += 1;
                            s.method_names += method.len();
                        }
                    }
                }
            }
            // Code: one body per declared function.
            10 => {
                s.code_section = len;
                let mut p = start;
                s.functions = leb(wasm, &mut p);
                for _ in 0..s.functions {
                    let body = leb(wasm, &mut p);
                    s.largest_function = s.largest_function.max(body);
                    p += body;
                }
            }
            _ => {}
        }
        at = end;
    }
    s
}

fn check(name: &str) -> Vec<String> {
    let s = shape(&built_wasm(name));
    let did = std::fs::metadata(committed_did(name)).map_or(0, |m| m.len() as usize);
    let pct = |v: usize, limit: usize| v * 100 / limit;
    println!(
        "{name}: {} bytes; code section {} bytes ({}% of 12 MiB); {} functions, largest {} bytes; \
         {} methods, names {} chars; .did {} bytes",
        s.total,
        s.code_section,
        pct(s.code_section, 12 * MIB),
        s.functions,
        s.largest_function,
        s.methods,
        s.method_names,
        did
    );
    let mut misses = Vec::new();
    let mut over = |what: &str, v: usize, limit: usize, fix: &str| {
        if v > limit {
            misses.push(format!(
                "{name}: {what} is {v}, over our limit {limit}. {fix}"
            ));
        }
    };
    over(
        "the code section",
        s.code_section,
        CODE_SECTION_LIMIT,
        "The IC refuses over 12 MiB: shrink it or split the canister (icp-playbook.md, Wasm limits).",
    );
    over(
        "the largest function (bytes)",
        s.largest_function,
        FUNCTION_BYTES_LIMIT,
        "Break it up: a big match, json! or generated builder (#595).",
    );
    over(
        "the number of functions",
        s.functions,
        FUNCTIONS_LIMIT,
        "The IC refuses over 50,000.",
    );
    over(
        "the number of methods",
        s.methods,
        METHODS_LIMIT,
        "The IC refuses over 1,000 exported methods.",
    );
    over(
        "the method names (characters)",
        s.method_names,
        METHOD_NAMES_LIMIT,
        "The IC refuses over 20,000 characters.",
    );
    over(
        "the .did (bytes)",
        did,
        DID_LIMIT,
        "candid:service metadata counts toward the IC's 1 MiB.",
    );
    misses
}

#[test]
fn backend_canisters_stay_well_inside_the_ic_wasm_limits() {
    let misses: Vec<String> = ["organization", "files", "directory"]
        .into_iter()
        .flat_map(check)
        .collect();
    assert!(misses.is_empty(), "{}", misses.join("\n"));
}

#[test]
fn the_reader_finds_what_it_measures() {
    // A tiny module: one function with a 3-byte body, one query export.
    let mut m = b"\0asm\x01\0\0\0".to_vec();
    m.extend([1, 4, 1, 0x60, 0, 0]); // type section: () -> ()
    m.extend([3, 2, 1, 0]); // one function of type 0
    let export = b"canister_query hi";
    m.extend([7, (export.len() + 4) as u8, 1, export.len() as u8]);
    m.extend(export);
    m.extend([0, 0]);
    m.extend([10, 5, 1, 3, 0, 1, 0x0b]); // body: no locals, nop, end
    let s = shape(&m);
    assert_eq!((s.functions, s.largest_function), (1, 3));
    assert_eq!((s.methods, s.method_names), (1, 2));
    assert_eq!(s.code_section, 5);
}
