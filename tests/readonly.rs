//! Read-only toward IB: no source in this repository may call an order,
//! account, position, PnL or execution API of the TWS client (Rust) or of
//! a Python IB client. The test reads every source file and fails on the
//! first forbidden call.
use std::path::{Path, PathBuf};

/// Calls of `ibapi` 6.2 client methods that send orders or request account,
/// position, PnL or execution data, plus their Python counterparts.
const FORBIDDEN: &[&str] = &[
    // Orders.
    ".place_order(",
    ".submit_order(",
    ".submit_orders(",
    ".submit_all(",
    ".submit_oca_orders(",
    ".cancel_order(",
    ".cancel_order_with(",
    ".global_cancel(",
    ".global_cancel_with(",
    ".next_order_id(",
    ".next_valid_order_id(",
    ".open_orders(",
    ".all_open_orders(",
    ".auto_open_orders(",
    ".completed_orders(",
    ".order_update_stream(",
    ".order_status_stream(",
    ".exercise_options(",
    ".what_if(",
    ".order(",
    "order_builder",
    // Account, positions, PnL, executions.
    ".account_summary(",
    ".account_updates(",
    ".account_updates_multi(",
    ".managed_accounts(",
    ".handshake_managed_accounts(",
    ".family_codes(",
    ".positions(",
    ".positions_multi(",
    ".pnl(",
    ".pnl_single(",
    ".executions(",
    ".replace_fa(",
    ".user_info(",
    // Python IB clients.
    "placeOrder",
    "cancelOrder",
    "reqGlobalCancel",
    "reqOpenOrders",
    "reqAllOpenOrders",
    "reqAutoOpenOrders",
    "reqCompletedOrders",
    "reqIds",
    "reqPositions",
    "reqPositionsMulti",
    "reqAccountSummary",
    "reqAccountUpdates",
    "reqAccountUpdatesMulti",
    "reqManagedAccts",
    "reqPnL",
    "reqPnLSingle",
    "reqExecutions",
    "accountValues",
    "accountSummary",
    "portfolio(",
    "exerciseOptions",
];

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            sources(&p, out);
        } else if matches!(
            p.extension().and_then(|x| x.to_str()),
            Some("rs" | "py" | "sh")
        ) {
            out.push(p);
        }
    }
}

#[test]
fn no_order_account_or_position_calls() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = vec![];
    for dir in ["src", "examples", "tests", "scripts"] {
        sources(&root.join(dir), &mut files);
    }
    let me = root.join("tests").join("readonly.rs");
    assert!(files.len() > 20, "zu wenige Quelldateien gefunden");
    let mut hits = vec![];
    for f in files.iter().filter(|f| **f != me) {
        let text = std::fs::read_to_string(f).unwrap();
        for (n, line) in text.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            for pat in FORBIDDEN {
                if code.contains(pat) {
                    hits.push(format!("{}:{}: {pat}", f.display(), n + 1));
                }
            }
        }
    }
    assert!(hits.is_empty(), "Verbotene IB-Aufrufe:\n{}", hits.join("\n"));
}

#[test]
fn the_scan_never_imports_order_or_account_modules() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = vec![];
    sources(&root.join("src"), &mut files);
    sources(&root.join("examples"), &mut files);
    for f in files {
        let text = std::fs::read_to_string(&f).unwrap();
        for pat in ["ibapi::orders", "ibapi::accounts"] {
            assert!(!text.contains(pat), "{}: {pat}", f.display());
        }
    }
}
