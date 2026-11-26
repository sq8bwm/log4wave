//! Tokeny Waveloga — wyłącznie w systemowym sejfie haseł, nigdy w bazie ani w plikach.
//! Usługa „pl.sq8bwm.log4wave” (do 26.11.2026 „pl.sq8bwm.logger” — przenoszone przy pierwszym odczycie), użytkownik =
//! identyfikator konta (np. „wavelog:3@https://…”).

const SERVICE: &str = crate::db::APP_ID;
const OLD_SERVICE: &str = crate::db::OLD_APP_ID;

fn entry(user: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(SERVICE, user).map_err(|e| format!("sejf haseł: {e}"))
}

/// Token spod starej nazwy usługi → nowa: zapis, sprawdzenie odczytem, dopiero potem usunięcie starego.
fn migrate(user: &str) -> Result<Option<String>, String> {
    let old = keyring::Entry::new(OLD_SERVICE, user).map_err(|e| format!("sejf haseł: {e}"))?;
    let tok = match old.get_password() {
        Ok(s) => s,
        Err(keyring::Error::NoEntry) => return Ok(None),
        Err(e) => return Err(format!("odczyt z sejfu haseł (stara nazwa): {e}")),
    };
    set(user, &tok)?;
    if entry(user)?.get_password().ok().as_deref() == Some(tok.as_str()) {
        let _ = old.delete_credential();
        eprintln!("sejf haseł: token {user} przeniesiony pod nową nazwę usługi ({SERVICE})");
    }
    Ok(Some(tok))
}

pub fn set(user: &str, secret: &str) -> Result<(), String> {
    entry(user)?.set_password(secret).map_err(|e| format!("zapis do sejfu haseł: {e}"))
}

pub fn get(user: &str) -> Result<Option<String>, String> {
    match entry(user)?.get_password() {
        Ok(s) => Ok(Some(s)),
        Err(keyring::Error::NoEntry) => migrate(user),
        Err(e) => Err(format!("odczyt z sejfu haseł: {e}")),
    }
}

pub fn delete(user: &str) -> Result<(), String> {
    match entry(user)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(format!("usunięcie z sejfu haseł: {e}")),
    }
}
