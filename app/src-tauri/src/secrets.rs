//! Wavelog tokens — only in the system password vault, never in the database or in files.
//! Service "pl.sq8bwm.log4wave" (formerly "pl.sq8bwm.logger" — migrated on first read), user = account id
//! (e.g. "wavelog:3@https://…").

const SERVICE: &str = crate::db::APP_ID;
const OLD_SERVICE: &str = crate::db::OLD_APP_ID;

fn entry(user: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(SERVICE, user).map_err(|e| tr!("password vault: {e}", "sejf haseł: {e}"))
}

/// Token under the old service name → new one: write, verify by reading back, only then delete the old entry.
fn migrate(user: &str) -> Result<Option<String>, String> {
    let old = keyring::Entry::new(OLD_SERVICE, user).map_err(|e| tr!("password vault: {e}", "sejf haseł: {e}"))?;
    let tok = match old.get_password() {
        Ok(s) => s,
        Err(keyring::Error::NoEntry) => return Ok(None),
        Err(e) => return Err(tr!("password vault read (old name): {e}", "odczyt z sejfu haseł (stara nazwa): {e}")),
    };
    set(user, &tok)?;
    if entry(user)?.get_password().ok().as_deref() == Some(tok.as_str()) {
        let _ = old.delete_credential();
        eprintln!("password vault: token {user} moved to the new service name ({SERVICE})");
    }
    Ok(Some(tok))
}

pub fn set(user: &str, secret: &str) -> Result<(), String> {
    entry(user)?.set_password(secret).map_err(|e| tr!("password vault write: {e}", "zapis do sejfu haseł: {e}"))
}

pub fn get(user: &str) -> Result<Option<String>, String> {
    match entry(user)?.get_password() {
        Ok(s) => Ok(Some(s)),
        Err(keyring::Error::NoEntry) => migrate(user),
        Err(e) => Err(tr!("password vault read: {e}", "odczyt z sejfu haseł: {e}")),
    }
}

pub fn delete(user: &str) -> Result<(), String> {
    match entry(user)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(tr!("password vault delete: {e}", "usunięcie z sejfu haseł: {e}")),
    }
}
