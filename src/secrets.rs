//! Passwords and refresh tokens go to the desktop keyring (KWallet / GNOME
//! Keyring via the Secret Service API). If no keyring is available they are
//! kept in the local database, which is readable only by the user (0600).

use crate::store::Store;

const SERVICE: &str = "calvista";

fn on_thread<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    // keyring's Secret Service backend blocks on its own runtime, so keep it
    // off the async executor threads.
    std::thread::spawn(f).join().ok()
}

pub fn set(store: &Store, account_id: i64, value: &str) {
    let v = value.to_string();
    let ok = on_thread(move || {
        keyring::Entry::new(SERVICE, &format!("account-{account_id}"))
            .and_then(|e| e.set_password(&v))
            .is_ok()
    })
    .unwrap_or(false);
    if ok {
        store.delete_secret_fallback(account_id);
    } else {
        store.set_secret_fallback(account_id, value);
    }
}

pub fn get(store: &Store, account_id: i64) -> Option<String> {
    if let Some(v) = store.get_secret_fallback(account_id) {
        return Some(v);
    }
    on_thread(move || {
        keyring::Entry::new(SERVICE, &format!("account-{account_id}"))
            .and_then(|e| e.get_password())
            .ok()
    })
    .flatten()
}

pub fn delete(store: &Store, account_id: i64) {
    store.delete_secret_fallback(account_id);
    on_thread(move || {
        if let Ok(e) = keyring::Entry::new(SERVICE, &format!("account-{account_id}")) {
            let _ = e.delete_credential();
        }
    });
}
