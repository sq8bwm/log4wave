//! Tokeny Waveloga — wyłącznie w systemowym sejfie haseł, nigdy w bazie ani w plikach.
//! Usługa „pl.sq8bwm.logger”, użytkownik = identyfikator konta (np. „wavelog:3”).

const SERVICE: &str = "pl.sq8bwm.logger";

fn entry(user: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(SERVICE, user).map_err(|e| format!("sejf haseł: {e}"))
}

pub fn set(user: &str, secret: &str) -> Result<(), String> {
    entry(user)?.set_password(secret).map_err(|e| format!("zapis do sejfu haseł: {e}"))
}

pub fn get(user: &str) -> Result<Option<String>, String> {
    match entry(user)?.get_password() {
        Ok(s) => Ok(Some(s)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(format!("odczyt z sejfu haseł: {e}")),
    }
}

pub fn delete(user: &str) -> Result<(), String> {
    match entry(user)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(format!("usunięcie z sejfu haseł: {e}")),
    }
}
