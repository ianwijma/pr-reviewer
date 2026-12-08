//! Tiny CLI: `kr <secret-service|keyutils> <set|get|delete>`.
//! Dummy service, dummy value. One call per process so tests can prove
//! persistence across separate process runs.
use std::process::ExitCode;

const SERVICE: &str = "prr-spike-dummy-service";
const USER: &str = "dummy-user";
const SECRET: &str = "dummy-secret-not-real";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let (backend, op) = match (args.get(1), args.get(2)) {
        (Some(b), Some(o)) => (b.as_str(), o.as_str()),
        _ => {
            eprintln!("usage: kr <secret-service|keyutils> <set|get|delete>");
            return ExitCode::from(2);
        }
    };

    let result = match backend {
        "secret-service" => run_v1(op),
        "keyutils" => run_keyutils(op),
        _ => Err(format!("unknown backend {backend}")),
    };
    match result {
        Ok(msg) => {
            println!("{msg}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            println!("ERR {e}");
            ExitCode::from(1)
        }
    }
}

fn check(got: String) -> String {
    if got == SECRET { "OK value-matches".into() } else { "OK value-DIFFERS".into() }
}

fn run_v1(op: &str) -> Result<String, String> {
    // Real store is chosen on the first Entry::new; report init status.
    if let Err(e) = keyring::Entry::store_status() {
        return Err(format!("store init failed: {e}"));
    }
    let entry = keyring::Entry::new(SERVICE, USER).map_err(|e| e.to_string())?;
    match op {
        "set" => entry.set_password(SECRET).map(|_| "OK set".into()),
        "get" => entry.get_password().map(check),
        "delete" => entry.delete_credential().map(|_| "OK deleted".into()),
        _ => return Err(format!("unknown op {op}")),
    }
    .map_err(|e| e.to_string())
}

fn run_keyutils(op: &str) -> Result<String, String> {
    let store = linux_keyutils_keyring_store::Store::new().map_err(|e| e.to_string())?;
    keyring_core::set_default_store(store);
    let entry = keyring_core::Entry::new(SERVICE, USER).map_err(|e| e.to_string())?;
    match op {
        "set" => entry.set_password(SECRET).map(|_| "OK set".into()),
        "get" => entry.get_password().map(check),
        "delete" => entry.delete_credential().map(|_| "OK deleted".into()),
        _ => return Err(format!("unknown op {op}")),
    }
    .map_err(|e| e.to_string())
}
