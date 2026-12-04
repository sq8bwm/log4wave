//! Synchronization with Wavelog. Wavelog is the source of truth, but it does not say what changed: changes and
//! deletions on its side are detected by comparing the full list with the last seen state (`wavelog_snapshot`).
//!
//! Order of one run for an account:
//! 1. Wavelog stations ↔ locations (callsign, 6 locator characters, references); names from Wavelog ("Dom"),
//! 2. download of all QSOs of the account's stations (5000 per page, handling 429),
//! 3. in one transaction (IMMEDIATE — writes from the window wait instead of breaking it): linked — changes from
//!    Wavelog; changed on both sides — three-way merge (last seen state = common base: a field changed only in Wavelog
//!    comes here, only here — goes to Wavelog, differently in both — a conflict on that field);
//!    unlinked — matching by (station, callsign, minute ±1, band, main mode) or inserted locally;
//!    linked ones no longer in Wavelog — deleted locally (a marker, reversible),
//! 4. upload: new QSOs (POST one at a time — only a single insert returns the id), changes (PATCH of the changed
//!    fields only), deletions (DELETE); failed ones ("error") are retried on the next run. A QSO changed in the window
//!    during the upload (different `sync_version`) waits for the next run — nothing is lost.
//!
//! What it does NOT do on its own: does not send QSOs from QLog that QLog did not send (they may have been skipped on
//! purpose — state "hold"), does not overwrite anything on the first link (only counts the differences), does not
//! resolve conflicts ("conflict"), does not decide about QSOs "sent according to QLog" that Wavelog lacks ("missing").
//! Decisions: `resolve`. States are described with the schema (db.rs, v4).
//! `dry_run`: everything in a transaction that is rolled back; only reads go to Wavelog.

use crate::adif::{adif_pair, main_mode, to_ascii};
use crate::{db, secrets, wavelog::Client};
use rusqlite::types::Value as Sql;
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

type Fields = BTreeMap<String, String>;
type LocKey = (String, String, String, String, String);
type MatchKey = (i64, String, i64, String, String);

pub const NEEDED_SCOPES: [&str; 4] = ["qso:read", "qso:write", "qso:delete", "station:read"];

/// Vault key: user and server, not the account id — ids repeat across databases (test and real). Club token — also
/// the operator: two members' tokens of one club station have the same owner (the club) (schema 12). Personal
/// account — key as before.
pub fn token_key(base_url: &str, user_id: Option<i64>, operator: Option<&str>) -> String {
    match operator {
        Some(op) => format!("wavelog:{}/{}@{}", user_id.unwrap_or(0), op.to_uppercase(), base_url),
        None => format!("wavelog:{}@{}", user_id.unwrap_or(0), base_url),
    }
}

fn e(x: impl std::fmt::Display) -> String {
    x.to_string()
}

// ---------------------------------------------------------------- accounts

#[derive(serde::Serialize, Clone)]
pub struct Account {
    pub id: i64,
    pub name: String,
    pub base_url: String,
    pub owner: String,
    pub user_id: Option<i64>,
    pub scopes: String,
    pub last_sync: Option<String>,
    /// counts from the last run (JSON) — account state in the window
    pub last_result: Option<String>,
    /// operator of QSOs on the account's stations (club token); None — personal account
    pub operator: Option<String>,
    /// selected Wavelog stations (JSON: [id, …]); None — default (see `select_stations`)
    pub stations: Option<String>,
    /// number of accounts (including removed ones) with the same server and owner — >1: several tokens of one club
    #[serde(skip)]
    pub siblings: i64,
}

impl Account {
    /// Explicit station selection (None — default rule).
    pub fn chosen(&self) -> Option<HashSet<i64>> {
        self.stations.as_deref().and_then(|s| serde_json::from_str::<Vec<i64>>(s).ok()).map(|v| v.into_iter().collect())
    }

    pub fn token_key(&self) -> String {
        token_key(&self.base_url, self.user_id, self.operator.as_deref())
    }

    /// Operator of QSOs sent with this token: club — the "Operator" field, personal — the owner.
    pub fn op(&self) -> String {
        self.operator.clone().unwrap_or_else(|| self.owner.clone()).to_uppercase()
    }

    /// Token from the vault. A club token saved before schema 12 (key without operator) is moved to the key with the
    /// operator — only when it is the owner's only account on the server (otherwise it is unknown whose token it is).
    pub fn token(&self) -> Result<String, String> {
        if let Some(t) = secrets::get(&self.token_key())? {
            return Ok(t);
        }
        if self.operator.is_some() && self.siblings <= 1 {
            let old = token_key(&self.base_url, self.user_id, None);
            if let Some(t) = secrets::get(&old)? {
                secrets::set(&self.token_key(), &t)?;
                if secrets::get(&self.token_key())?.as_deref() == Some(t.as_str()) {
                    secrets::delete(&old)?;
                    eprintln!("account \"{}\": token moved to the key with operator {}", self.name, self.op());
                }
                return Ok(t);
            }
        }
        Err(tr!(
            "no token for account \"{}\" in the password vault — add the account again",
            "brak tokenu konta „{}” w sejfie haseł — dodaj konto ponownie",
            self.name
        ))
    }
}

pub fn list_accounts(conn: &Connection) -> Result<Vec<Account>, String> {
    let mut st = conn
        .prepare(
            "SELECT id, name, base_url, owner, user_id, scopes, last_sync, last_result, operator, stations,
                    (SELECT count(*) FROM account b WHERE b.base_url = a.base_url AND b.user_id IS a.user_id)
             FROM account a WHERE removed_at IS NULL ORDER BY id",
        )
        .map_err(e)?;
    let rows = st
        .query_map([], |r| {
            Ok(Account {
                id: r.get(0)?, name: r.get(1)?, base_url: r.get(2)?, owner: r.get(3)?, user_id: r.get(4)?, scopes: r.get(5)?,
                last_sync: r.get(6)?, last_result: r.get(7)?, operator: r.get(8)?, stations: r.get(9)?, siblings: r.get(10)?,
            })
        })
        .map_err(e)?;
    rows.collect::<Result<_, _>>().map_err(e)
}

/// Wavelog API v2 token shape ("wl2_…"); a v1 key or anything else — an explanation of where to find the right one.
fn token_shape(token: &str) -> Result<(), String> {
    if !token.starts_with("wl2_") {
        // the v1 key ("wl…") is on the same Wavelog page, higher up — easy to copy the wrong one
        return Err(if token.starts_with("wl") {
            tr!(
                "this is an old API (v1) key — you need a token from the \"API Tokens (API v2)\" section of the API page in Wavelog (it starts with \"wl2_\" and is shown only once, when created)",
                "to klucz starego API (v1) — potrzebny token z sekcji „API Tokens (API v2)” na stronie API w Wavelogu (zaczyna się od „wl2_”, pokazywany tylko raz, przy tworzeniu)"
            )
        } else {
            tr!(
                "a Wavelog API v2 token starts with \"wl2_\" (Wavelog → account → API → \"API Tokens (API v2)\")",
                "token API v2 Waveloga zaczyna się od „wl2_” (Wavelog → konto → API → „API Tokens (API v2)”)"
            )
        });
    }
    Ok(())
}

/// Replaces an account's token from its card in the settings (simpler than going through "Add account"). The token must
/// belong to the same Wavelog user (user_id) on the same server — otherwise refused
/// (`acc.err.token_other|<token owner>|<account owner>`, translated by the window). Name, operator, locations, station
/// selection and QSO links stay; the token in the vault, the scopes and the owner's callsign (if changed in Wavelog)
/// change.
pub fn replace_token(conn: &Connection, id: i64, token: &str) -> Result<(Account, Vec<String>), String> {
    let token = token.trim();
    token_shape(token)?;
    let acc = list_accounts(conn)?.into_iter().find(|a| a.id == id).ok_or_else(|| tr!("no account {id}", "nie ma konta {id}"))?;
    let (_, info) = Client::probe(&acc.base_url, token)?;
    let owner = info["owner"].as_str().unwrap_or("").to_string();
    if num(&info["user_id"]) != acc.user_id {
        return Err(format!("acc.err.token_other|{owner}|{}", acc.owner));
    }
    let scopes: Vec<String> = info["scopes"].as_array().map(|a| a.iter().filter_map(|s| s.as_str().map(String::from)).collect()).unwrap_or_default();
    conn.execute("UPDATE account SET owner = ?2, scopes = ?3, updated_at = ?4 WHERE id = ?1", params![id, owner, scopes.join(" "), db::now_iso()])
        .map_err(|x| tr!("saving the account: {x}", "zapis konta: {x}"))?;
    secrets::set(&acc.token_key(), token)?;
    let acc = list_accounts(conn)?.into_iter().find(|a| a.id == id).ok_or_else(|| tr!("the account disappeared", "konto zniknęło"))?;
    let missing = NEEDED_SCOPES.iter().filter(|s| !scopes.iter().any(|x| x == *s)).map(|s| s.to_string()).collect();
    Ok((acc, missing))
}

/// Checks the token (GET /token), stores the account in the database and the token in the password vault. Returns the
/// account, missing scopes and whether the account was already known (then only the token is replaced — name and
/// operator unchanged).
///
/// A personal token pasted as a "club token" (owner = an account already on the list) used to be silently UPSERTed:
/// the personal account was renamed and got the other operator — its new QSOs would have gone out with someone else's
/// operator. Now: token of an already known account with an operator given, or owner equal to the operator → error
/// with an explanation (personal token, not a club one); without operator — token replacement (e.g. the old expired).
pub fn add_account(
    conn: &Connection, base_url: &str, name: Option<&str>, token: &str, operator: Option<&str>, club_confirmed: bool,
) -> Result<(Account, Vec<String>, bool), String> {
    let token = token.trim();
    token_shape(token)?;
    let (cl, info) = Client::probe(base_url, token)?;
    let owner = info["owner"].as_str().unwrap_or("").to_string();
    let user_id = num(&info["user_id"]);
    let scopes: Vec<String> = info["scopes"].as_array().map(|a| a.iter().filter_map(|s| s.as_str().map(String::from)).collect()).unwrap_or_default();
    let operator = operator.map(|o| o.trim().to_uppercase()).filter(|o| !o.is_empty());
    // accounts of this owner on the server (including removed ones — it comes back with its links): (id, name, operator).
    // A club may have several tokens (schema 12: one per member) — an account is owner + operator.
    let same_owner: Vec<(i64, String, Option<String>)> = {
        let mut st = conn.prepare("SELECT id, name, operator FROM account WHERE base_url = ?1 AND user_id IS ?2 ORDER BY id").map_err(e)?;
        let v = st.query_map(params![cl.base(), user_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(e)?.collect::<Result<_, _>>().map_err(e)?;
        v
    };
    let club_hint = tr!(
        "A club token is created in Wavelog after switching to the club station (station menu → API Keys) — its owner is then the club (e.g. SN0LPU), not a person.",
        "Token klubowy tworzy się w Wavelogu po przełączeniu na stację klubową (menu stacji → API Keys) — jego właścicielem jest wtedy klub (np. SN0LPU), nie osoba."
    );
    if let Some(op) = &operator {
        // known PERSONAL account (no operator) + operator → not a club token
        if let Some((_, ename, _)) = same_owner.iter().find(|x| x.2.is_none()) {
            return Err(tr!(
                "this token belongs to account \"{ename}\" (owner {owner}), which is already on the list — it is a personal token, not a club one; nothing was changed. {club_hint}",
                "ten token należy do konta „{ename}” (właściciel {owner}), które już jest na liście — to token osobisty, nie klubowy; nic nie zmieniłam. {club_hint}"
            ));
        }
        if owner.eq_ignore_ascii_case(op) {
            return Err(tr!(
                "the token's owner is {owner} — it is a personal token, not a club one (leave the \"Operator\" field empty then). {club_hint}",
                "właścicielem tokenu jest {owner} — to token osobisty, nie klubowy (pole „Operator” zostaw wtedy puste). {club_hint}"
            ));
        }
        // new owner with an operator: Wavelog does not say whether the account is a club (GET /token — only the owner's
        // callsign), and the callsign cannot tell (clubs also have SP/SQ). A personal token with another operator would pass
        // as a club token. The window asks and retries with confirmation; a second token of a known club and a renewal —
        // without asking. The error is a string key with arguments (translated by the window).
        if !club_confirmed && !same_owner.iter().any(|x| x.2.is_some()) {
            return Err(format!("acc.err.club_confirm|{owner}|{op}"));
        }
    }
    // the same account: with operator — that operator (renewal); without — the owner's only account (token replacement)
    let existing = match &operator {
        Some(op) => same_owner.iter().find(|x| x.2.as_deref() == Some(op.as_str())).cloned(),
        None if same_owner.len() > 1 => {
            let names: Vec<&str> = same_owner.iter().map(|x| x.1.as_str()).collect();
            return Err(tr!(
                "the token's owner ({owner}) has several accounts on the list: {} — give the operator this token belongs to; nothing was changed",
                "właściciel tokenu ({owner}) ma na liście kilka kont: {} — podaj operatora, którego to token; nic nie zmieniłam",
                names.join(", ")
            ));
        }
        None => same_owner.first().cloned(),
    };
    if existing.is_none() && operator.is_some() {
        // a second token of the same club: first move the token of the already saved account (key without operator, from
        // before schema 12) to the key with its operator — afterwards it would be unknown whose it is
        for a in list_accounts(conn)?.iter().filter(|a| a.base_url == cl.base() && a.user_id == user_id && a.operator.is_some()) {
            let _ = a.token();
        }
    }
    let now = db::now_iso();
    let id = match &existing {
        Some((id, _, _)) => {
            // known account (also a removed one — it comes back): new token and scopes; name, links and station selection
            // unchanged, operator — if given (club token renewal)
            conn.execute(
                "UPDATE account SET owner = ?2, scopes = ?3, updated_at = ?4, removed_at = NULL, operator = coalesce(?5, operator) WHERE id = ?1",
                params![id, owner, scopes.join(" "), now, operator],
            )
            .map_err(|x| tr!("saving the account: {x}", "zapis konta: {x}"))?;
            *id
        }
        None => {
            let name = name.map(String::from).unwrap_or_else(|| if owner.is_empty() { cl.base().to_string() } else { owner.clone() });
            conn.execute(
                "INSERT INTO account (name, base_url, owner, user_id, scopes, operator, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
                params![name, cl.base(), owner, user_id, scopes.join(" "), operator, now],
            )
            .map_err(|x| tr!("saving the account: {x}", "zapis konta: {x}"))?;
            conn.last_insert_rowid()
        }
    };
    let acc = list_accounts(conn)?.into_iter().find(|a| a.id == id).ok_or_else(|| tr!("the account disappeared", "konto zniknęło"))?;
    secrets::set(&acc.token_key(), token)?;
    let missing = NEEDED_SCOPES.iter().filter(|s| !scopes.iter().any(|x| x == *s)).map(|s| s.to_string()).collect();
    Ok((acc, missing, existing.is_some()))
}

/// Operator of QSOs on the account's stations (club token); empty — personal account.
/// The token in the vault moves to the key with the new operator (the key depends on the operator — schema 12).
pub fn set_operator(conn: &Connection, id: i64, operator: Option<&str>) -> Result<(), String> {
    let op = operator.map(|o| o.trim().to_uppercase()).filter(|o| !o.is_empty());
    let acc = list_accounts(conn)?.into_iter().find(|a| a.id == id).ok_or_else(|| tr!("no account {id}", "nie ma konta {id}"))?;
    if acc.operator == op {
        return Ok(());
    }
    let token = acc.token()?;
    conn.execute("UPDATE account SET operator = ?2 WHERE id = ?1", params![id, op]).map_err(|x| {
        if x.to_string().contains("UNIQUE") {
            tr!(
                "an account with operator {} is already on the list",
                "konto z operatorem {} już jest na liście",
                op.clone().unwrap_or_default()
            )
        } else {
            x.to_string()
        }
    })?;
    let new_key = token_key(&acc.base_url, acc.user_id, op.as_deref());
    secrets::set(&new_key, &token)?;
    if secrets::get(&new_key)?.as_deref() != Some(token.as_str()) {
        return Err(tr!("saving the token under the new operator failed", "zapis tokenu pod nowym operatorem się nie udał"));
    }
    if new_key != acc.token_key() {
        secrets::delete(&acc.token_key())?;
    }
    Ok(())
}

/// Account name on the list (previously only set when adding, e.g. "SN0LPU" → "SN0LPU op SQ8BWA"). Only in the logger.
pub fn rename_account(conn: &Connection, id: i64, name: &str) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(tr!("the account name cannot be empty", "nazwa konta nie może być pusta"));
    }
    let n = conn
        .execute("UPDATE account SET name = ?2, updated_at = ?3 WHERE id = ?1 AND removed_at IS NULL", params![id, name, db::now_iso()])
        .map_err(e)?;
    if n != 1 {
        return Err(tr!("no account {id}", "nie ma konta {id}"));
    }
    Ok(())
}

/// Selection of the account's Wavelog stations; None — back to the default rule.
pub fn set_stations(conn: &Connection, id: i64, stations: Option<&[i64]>) -> Result<(), String> {
    let v = stations.map(|s| serde_json::to_string(s).unwrap_or_default());
    conn.execute("UPDATE account SET stations = ?2 WHERE id = ?1", params![id, v]).map_err(e)?;
    Ok(())
}

/// Stations to synchronize and skipped ones. Explicit selection — according to it. Default: personal account — all;
/// club token (operator set) — only stations matching the logger's locations (already linked or with the same data),
/// so as not to pull in the whole club log with other people's QSOs.
pub fn select_stations(conn: &Connection, acc: &Account, all: &[Value]) -> Result<(Vec<Value>, Vec<Value>), String> {
    let chosen = acc.chosen();
    let (mut sel, mut skip) = (Vec::new(), Vec::new());
    for st in all {
        let Some(sid) = num(&st["id"]) else { continue };
        let take = match &chosen {
            Some(c) => c.contains(&sid),
            None if acc.operator.is_some() => find_location(conn, acc.id, &station_info(st))?.is_some(),
            None => true,
        };
        if take { sel.push(st.clone()) } else { skip.push(st.clone()) }
    }
    Ok((sel, skip))
}

/// The account's stations for the selection dialog: station data, whether selected (now and by default), the matching
/// logger location.
pub fn station_choices(conn: &Connection, acc: &Account, all: &[Value]) -> Result<Vec<Value>, String> {
    let chosen = acc.chosen();
    let mut out = Vec::new();
    for st in all {
        let Some(sid) = num(&st["id"]) else { continue };
        let si = station_info(st);
        let loc = find_location(conn, acc.id, &si)?;
        let default = acc.operator.is_none() || loc.is_some();
        let lname: Option<String> = match loc {
            Some((lid, _)) => conn.query_row("SELECT name FROM location WHERE id = ?1", [lid], |r| r.get(0)).optional().map_err(e)?,
            None => None,
        };
        out.push(json!({
            "id": sid, "name": si.name, "callsign": si.call, "grid": si.grid, "active": st["active"].as_bool().unwrap_or(false),
            "selected": chosen.as_ref().map_or(default, |c| c.contains(&sid)), "default": default, "location": lname,
        }));
    }
    Ok(out)
}

/// Removes an account: token deleted from the vault, account hidden; location and QSO links stay (they come back when
/// the account is added again).
pub fn remove_account(conn: &mut Connection, id: i64) -> Result<(), String> {
    let acc = list_accounts(conn)?.into_iter().find(|a| a.id == id).ok_or_else(|| tr!("no account {id}", "nie ma konta {id}"))?;
    let tx = conn.transaction().map_err(e)?;
    // the account is only hidden (schema 9): QSO and location links stay — adding the same account again (URL + user_id)
    // restores them; until then nothing is sent or downloaded (list_accounts does not see it)
    let n = tx.execute("UPDATE account SET removed_at = ?2 WHERE id = ?1 AND removed_at IS NULL", params![id, db::now_iso()]).map_err(e)?;
    if n != 1 {
        return Err(tr!("no account {id}", "nie ma konta {id}"));
    }
    tx.commit().map_err(e)?;
    secrets::delete(&acc.token_key())
}

// ---------------------------------------------------------------- report

#[derive(Default, serde::Serialize)]
pub struct Bucket {
    pub n: usize,
    pub ex: Vec<String>,
}

/// A report example as a string key with arguments (so the report follows the window's language). The window translates
/// `sync.ex.<key>` with {0}, {1}…; the command line and the log — in English from `EX_EN`. Arguments are data (callsigns,
/// names, numbers); Wavelog and network error texts stay as received. Separator U+001F — never occurs in QSO data.
const EX_SEP: char = '\u{1f}';
fn ex(key: &str, args: &[&dyn std::fmt::Display]) -> String {
    let mut s = format!("{EX_SEP}{key}");
    for a in args {
        s.push(EX_SEP);
        s.push_str(&a.to_string().replace(EX_SEP, " "));
    }
    s
}
/// English patterns for the command line and the log (the same as `sync.ex.*` in frontend/i18n/en.js — a test checks
/// they match; the window has its own translations in every language).
pub const EX_EN: &[(&str, &str)] = &[
    ("linked_shared", "{0} → location {1} (shared with another token of this station)"),
    ("linked", "{0} → location {1}"),
    ("same_data", "{0} has the same data as location “{1}” ({2}) — its contacts go there"),
    ("new_loc", "{0} → new location {1}"),
    ("station_not_created", "location {0}: Wavelog station not created — {1}"),
    ("created", "{0} → station #{1}{2}"),
    ("created_existing", "{0} → station #{1} (already in Wavelog — linked){2}"),
    ("station_updated", "“{0}” → station #{1}"),
    ("station_update_refused", "location “{0}”: Wavelog refused the change of station #{1} — {2}"),
    ("deleted_here_kept", "{0}: deleted here, but present in Wavelog — kept"),
    ("remote_edit", "{0}: was → now: {1}"),
    ("conflict_both", "{0}: changed on both sides (here / Wavelog): {1}"),
    ("merged", "{0}: from Wavelog {1}"),
    ("bad_time", "Wavelog #{0}: bad time “{1}” — skipped"),
    ("stored_diff", "{0}: sent → stored: {1}"),
    ("changed_here_deleted_remote", "{0}: changed here, but deleted in Wavelog"),
    ("deleted_remote_changed_here", "{0}: deleted in Wavelog, but changed here"),
    ("token_unlinked", "location “{0}”: token “{1}” no longer sees station #{2} — unlinked from it (other tokens stay)"),
    ("station_gone", "location “{0}”: station #{1} no longer exists in Wavelog — unlinked"),
    ("link_diff", "{0} (here / Wavelog): {1}"),
    ("foreign", "Wavelog #{0}: station {1} not in the account's station list"),
    ("push_interrupted", "upload interrupted: {0}"),
];
/// The example in English (command line, log); plain text unchanged.
pub fn ex_text(s: &str) -> String {
    let Some(rest) = s.strip_prefix(EX_SEP) else { return s.to_string() };
    let mut it = rest.split(EX_SEP);
    let key = it.next().unwrap_or("");
    let args: Vec<&str> = it.collect();
    let mut out = EX_EN.iter().find(|x| x.0 == key).map(|x| x.1.to_string()).unwrap_or_else(|| format!("{key} {}", args.join(" ")));
    for (i, a) in args.iter().enumerate() {
        out = out.replace(&format!("{{{i}}}"), a);
    }
    out
}
/// Field differences without words (for report examples): `field: „a” → „b”` — the pattern says what the sides mean.
fn diff_plain(keys: &[String], a: &Fields, b: &Fields, sep: &str) -> String {
    keys.iter()
        .map(|k| format!("{k}: „{}” {sep} „{}”", a.get(k).map(String::as_str).unwrap_or(""), b.get(k).map(String::as_str).unwrap_or("")))
        .collect::<Vec<_>>()
        .join("; ")
}
impl Bucket {
    fn add(&mut self, s: impl Into<String>) {
        self.n += 1;
        if self.ex.len() < 12 {
            self.ex.push(s.into());
        }
    }
}

/// Report of a run — in the window the UI translates the bucket titles (key = field name); examples are QSO data.
#[derive(Default, serde::Serialize)]
pub struct Report {
    pub dry_run: bool,
    pub stations_linked: Bucket,
    pub stations_new: Bucket,
    /// logger locations for which a Wavelog station was created (or found)
    pub stations_created: Bucket,
    /// locations changed in the window — name / QTH sent to the Wavelog station
    pub stations_updated: Bucket,
    pub stations_notes: Bucket,
    /// skipped account stations (station selection of the account / default for a club token)
    pub stations_skipped: Bucket,
    pub remote_total: usize,
    pub unchanged: usize,
    pub linked_now: Bucket,
    pub link_diffs: BTreeMap<String, usize>,
    pub link_diff_ex: Bucket,
    pub inserted: Bucket,
    pub remote_edits: Bucket,
    pub remote_deleted: Bucket,
    pub conflicts: Bucket,
    pub sent_but_missing: Bucket,
    pub never_sent_imported: Bucket,
    pub foreign_station: Bucket,
    pub no_station: Bucket,
    pub no_station_total: usize,
    pub posted: Bucket,
    pub post_dup_linked: Bucket,
    pub patched: Bucket,
    pub stored_differently: Bucket,
    pub deleted_remote: Bucket,
    pub errors: Bucket,
    pub merged: Bucket,
    pub not_sent_off: usize,
    pub plan_post: usize,
    pub plan_patch: usize,
    pub plan_delete: usize,
    pub seconds: f64,
    /// "sync" (full run) or "push" (upload only, after a save)
    pub mode: String,
    /// upload interrupted by a connection error (no network) — the rest waits, the window retries
    pub interrupted: bool,
    /// after an upload-only run: upload state of the QSOs involved (uuid, state for the window) — no log reload
    pub states: Vec<(String, String)>,
    /// the upload-only run brought fields from Wavelog (merge) — the window must reload the log
    pub fields_changed: bool,
    /// all differences at the first link (for analysis: `logger --sync --diffs <file>`), not for the window
    #[serde(skip)]
    pub link_diff_all: Vec<Value>,
}

impl Report {
    pub fn print(&self, dry_run: bool) {
        let b = |title: &str, x: &Bucket| {
            if x.n > 0 {
                println!("{title}: {}", x.n);
                for s in &x.ex {
                    println!("    {}", ex_text(s));
                }
                if x.n > x.ex.len() {
                    println!("    … and {} more", x.n - x.ex.len());
                }
            }
        };
        b("stations linked to locations", &self.stations_linked);
        b("new locations from Wavelog stations", &self.stations_new);
        b("stations created in Wavelog for logger locations", &self.stations_created);
        b("stations changed in Wavelog (name, QTH from the logger)", &self.stations_updated);
        b("notes about stations", &self.stations_notes);
        b("skipped stations (account station selection)", &self.stations_skipped);
        println!("QSOs in Wavelog: {}", self.remote_total);
        println!("unchanged: {}", self.unchanged);
        b("now linked to existing local QSOs", &self.linked_now);
        if !self.link_diffs.is_empty() {
            let s: Vec<String> = self.link_diffs.iter().map(|(k, n)| format!("{k} {n}")).collect();
            println!("  field differences at linking (nothing overwritten): {}", s.join(", "));
            b("  examples of differences", &self.link_diff_ex);
        }
        b("added from Wavelog", &self.inserted);
        b("changed in Wavelog — brought here", &self.remote_edits);
        b("deleted in Wavelog — deleted here (marker, reversible)", &self.remote_deleted);
        b("changed on both sides — merged (different fields)", &self.merged);
        b("CONFLICTS (to decide)", &self.conflicts);
        b("marked as sent, but missing in Wavelog (to decide)", &self.sent_but_missing);
        b("imported, never sent — not sent without a decision", &self.never_sent_imported);
        b("linked to a station the account no longer sees", &self.foreign_station);
        if self.no_station_total > 0 {
            println!("QSOs of this account's callsigns from locations without a Wavelog station (skipped): {}", self.no_station_total);
            for x in &self.no_station.ex {
                println!("    {x}");
            }
        }
        if self.not_sent_off > 0 {
            println!("not sent (switched off when saved, or a decision): {}", self.not_sent_off);
        }
        if dry_run {
            println!("DRY RUN (--dry-run): nothing saved; to send: {} new, {} changes, {} deletions", self.plan_post, self.plan_patch, self.plan_delete);
        } else {
            b("sent new", &self.posted);
            b("sent, but Wavelog already had them — linked", &self.post_dup_linked);
            b("sent changes", &self.patched);
            b("Wavelog stored differently than sent", &self.stored_differently);
            b("deleted in Wavelog", &self.deleted_remote);
        }
        b("ERRORS", &self.errors);
    }
}

// ---------------------------------------------------------------- fields and keys

fn s(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(x) => x.trim().to_string(),
        other => other.to_string(),
    }
}

fn num(v: &Value) -> Option<i64> {
    v.as_i64().or_else(|| v.as_str().and_then(|x| x.trim().parse().ok()))
}

fn hz_str(x: &str) -> String {
    match x.trim().parse::<f64>() {
        Ok(f) if f > 0.0 => format!("{}", f.round() as i64),
        _ => String::new(),
    }
}

fn mhz_to_hz(m: Option<f64>) -> String {
    match m {
        Some(f) if f > 0.0 => format!("{}", (f * 1e6).round() as i64),
        _ => String::new(),
    }
}

/// „2026-11-19T12:30:15.318Z” / „2026-11-19 12:30:15” / „2026-11-19 12:30” → „2026-11-19 12:30:15”.
fn time_key(t: &str) -> String {
    let mut k: String = t.trim().replace('T', " ").chars().take(19).collect();
    if k.len() == 16 {
        k.push_str(":00");
    }
    k
}

fn iso_from_key(k: &str) -> Option<String> {
    (k.len() == 19).then(|| format!("{}T{}.000Z", &k[..10], &k[11..19]))
}

fn minute(k: &str) -> Option<i64> {
    let t = chrono::NaiveDateTime::parse_from_str(k.get(..16)?, "%Y-%m-%d %H:%M").ok()?;
    Some(t.and_utc().timestamp() / 60)
}

fn secs(k: &str) -> Option<i64> {
    let t = chrono::NaiveDateTime::parse_from_str(k.get(..19)?, "%Y-%m-%d %H:%M:%S").ok()?;
    Some(t.and_utc().timestamp())
}


const TEXT_FIELDS: [&str; 14] =
    ["rst_sent", "rst_rcvd", "name", "qth", "comment", "notes", "sota_ref", "pota_ref", "wwff_ref", "iota", "sig", "sig_info", "submode", "mode"];

fn remote_fields(r: &Value) -> Fields {
    let mut f = Fields::new();
    f.insert("call".into(), s(&r["call"]).to_uppercase());
    f.insert("start".into(), time_key(&s(&r["qso_date"])));
    f.insert("band".into(), s(&r["band"]).to_lowercase());
    f.insert("freq_hz".into(), hz_str(&s(&r["freq"])));
    f.insert("gridsquare".into(), s(&r["gridsquare"]).to_uppercase());
    for k in TEXT_FIELDS {
        f.insert(k.into(), s(&r[k]));
    }
    for k in ["mode", "submode"] {
        let v = f[k].to_uppercase();
        f.insert(k.into(), v);
    }
    f
}

struct Local {
    id: i64,
    call: String,
    station: String,
    start: String,
    end: Option<String>,
    freq: Option<f64>,
    t: HashMap<&'static str, String>, // text fields as in TEXT_FIELDS + band, grid
    my_grid: String,
    my_pota: String,
    my_wwff: String,
    my_sota: String,
    tx_pwr: Option<f64>,
    operator: String,
    wl_id: Option<i64>,
    wl_acc: Option<i64>,
    wl_station: Option<i64>,
    state: String,
    source: String,
    deleted: bool,
    snapshot: Option<String>,
    version: i64,
    /// ASCII versions of text fields (`*_ascii` columns, schema 5) — for QSOs from QLog these are what QLog sent to
    /// Wavelog; now the version with Polish letters goes to Wavelog (Wavelog shows the plain fields), and ASCII in Wavelog
    /// (QLog QSOs not yet realigned) counts as equal — see `local_same`
    ascii: HashMap<&'static str, String>,
    uuid: String,
    /// fields to send despite the ASCII version in Wavelog (Polish letters realignment, `wavelog_force` column)
    force: HashSet<String>,
}

/// Text fields QLog keeps in two versions (ASCII / international).
const INTL_FIELDS: [&str; 4] = ["name", "qth", "comment", "notes"];

/// Field equality in comparisons: an empty frequency here means "unknown", and Wavelog then stores the band's default
/// (a trial: 1320 QSOs with 3 700 000 / 7 100 000 Hz) — that is not a difference.
fn same_field(k: &str, local: &str, other: &str) -> bool {
    local == other || (k == "freq_hz" && local.is_empty())
}

/// ASCII version of a QSO text field (from the column or computed).
fn ascii_of(l: &Local, k: &str) -> Option<String> {
    l.ascii.get(k).cloned().or_else(|| l.t.get(k).and_then(|v| to_ascii(v)))
}

/// Equality of the value HERE (`local`, from `local_fields`) with the Wavelog value (`other`): like `same_field`, and in
/// text fields also the QSO's ASCII version — Wavelog has it in QSOs sent by QLog (without Polish letters), and that is
/// neither a change to send nor a conflict. Realignment (Polish letters to Wavelog) — separately, explicitly.
fn local_same(l: &Local, k: &str, local: &str, other: &str) -> bool {
    same_field(k, local, other)
        || (INTL_FIELDS.contains(&k) && !l.force.contains(k) && ascii_of(l, k).is_some_and(|a| a.trim() == other))
}

fn local_differs(l: &Local, k: &str, lf: &Fields, other: &Fields) -> bool {
    let e = String::new();
    !local_same(l, k, lf.get(k).unwrap_or(&e), other.get(k).unwrap_or(&e))
}

fn local_fields(l: &Local) -> Fields {
    let mut f = Fields::new();
    f.insert("call".into(), l.call.trim().to_uppercase());
    f.insert("start".into(), time_key(&l.start));
    f.insert("band".into(), l.t["band"].to_lowercase());
    f.insert("freq_hz".into(), mhz_to_hz(l.freq));
    f.insert("gridsquare".into(), l.t["grid"].to_uppercase());
    for k in TEXT_FIELDS {
        // the version with Polish letters — this one goes to Wavelog (ASCII in Wavelog: `local_same`)
        f.insert(k.into(), l.t[k].trim().to_string());
    }
    // ADIF-compliant pair, as Wavelog stores it (QLog: MODE=FT2 → MFSK/FT2)
    let (m, s) = adif_pair(&l.t["mode"], &l.t["submode"]);
    f.insert("mode".into(), m);
    f.insert("submode".into(), s);
    f
}

fn desc(l: &Local) -> String {
    format!("{} {} {} {} [{}]", time_key(&l.start), l.call, l.t["band"], l.t["mode"], l.station)
}

fn local_loc_key(l: &Local) -> LocKey {
    (
        l.station.trim().to_uppercase(),
        l.my_grid.trim().to_uppercase().chars().take(6).collect(),
        l.my_pota.trim().to_uppercase(),
        l.my_wwff.trim().to_uppercase(),
        l.my_sota.trim().to_uppercase(),
    )
}

/// Stations for a location with a 4-character locator (e.g. "KO11" from WSJT-X) without its own station: stations of
/// that callsign with the same references whose locator starts with it (otherwise FT4/FT2 QSOs logged at "KO11" were
/// added from Wavelog a second time — Wavelog keeps them at "Dom" KO11BB). There may be several (e.g. "Dom" KO11BB and
/// "LLOTA" KO11GE) — then Wavelog decides: the QSO is a candidate on each and links to the one it is on.
fn prefix_stations(lk: &LocKey, loc_station: &HashMap<LocKey, i64>) -> Vec<i64> {
    if lk.1.len() != 4 {
        return Vec::new();
    }
    let mut hits: Vec<i64> = loc_station
        .iter()
        .filter(|(k, _)| k.0 == lk.0 && k.2 == lk.2 && k.3 == lk.3 && k.4 == lk.4 && k.1.starts_with(&lk.1))
        .map(|(_, sid)| *sid)
        .collect();
    hits.sort();
    hits.dedup();
    hits
}

fn no_station_label(lk: &LocKey) -> String {
    let refs: Vec<&str> = [lk.2.as_str(), lk.3.as_str(), lk.4.as_str()].into_iter().filter(|x| !x.is_empty()).collect();
    let grid = if lk.1.is_empty() { tr!("no locator", "bez lokatora") } else { lk.1.clone() };
    format!("{} {} {}", lk.0, grid, refs.join(" ")).trim_end().to_string()
}

fn match_key(sid: i64, f: &Fields) -> Option<MatchKey> {
    Some((sid, f["call"].clone(), minute(&f["start"])?, f["band"].clone(), main_mode(&f["mode"], &f["submode"])))
}

fn load_locals(tx: &Connection) -> Result<Vec<Local>, String> {
    read_locals(tx, None)
}

/// One QSO as `Local` (by uuid) — for a move, which sends a single QSO.
fn load_local(tx: &Connection, uuid: &str) -> Result<Option<Local>, String> {
    Ok(read_locals(tx, Some(uuid))?.pop())
}

fn read_locals(tx: &Connection, uuid: Option<&str>) -> Result<Vec<Local>, String> {
    let sql = format!(
        "SELECT id, call, station_callsign, start_utc, end_utc, freq_mhz,
                    coalesce(band,''), coalesce(grid,''), coalesce(rst_sent,''), coalesce(rst_rcvd,''), coalesce(name,''), coalesce(qth,''),
                    coalesce(comment,''), coalesce(notes,''), coalesce(sota_ref,''), coalesce(pota_ref,''), coalesce(wwff_ref,''),
                    coalesce(iota,''), coalesce(sig,''), coalesce(sig_info,''), coalesce(submode,''), coalesce(mode,''),
                    coalesce(my_grid,''), coalesce(my_pota_ref,''), coalesce(my_wwff_ref,''), coalesce(my_sota_ref,''), tx_pwr,
                    coalesce(operator,''), wavelog_id, wavelog_account_id, wavelog_station_id, sync_state, source,
                    deleted_at IS NOT NULL, wavelog_snapshot, sync_version,
                    name_ascii, qth_ascii, comment_ascii, notes_ascii, uuid, wavelog_force
             FROM qso{}",
        if uuid.is_some() { " WHERE uuid = ?1" } else { "" }
    );
    let mut st = tx.prepare_cached(&sql).map_err(e)?;
    let args: Vec<&str> = uuid.into_iter().collect();
    let names: [&'static str; 16] = ["band", "grid", "rst_sent", "rst_rcvd", "name", "qth", "comment", "notes", "sota_ref", "pota_ref", "wwff_ref", "iota", "sig", "sig_info", "submode", "mode"];
    let rows = st
        .query_map(rusqlite::params_from_iter(args), |r| {
            let mut t = HashMap::new();
            for (i, k) in names.iter().enumerate() {
                t.insert(*k, r.get::<_, String>(6 + i)?);
            }
            Ok(Local {
                id: r.get(0)?,
                call: r.get(1)?,
                station: r.get(2)?,
                start: r.get(3)?,
                end: r.get(4)?,
                freq: r.get(5)?,
                t,
                my_grid: r.get(22)?,
                my_pota: r.get(23)?,
                my_wwff: r.get(24)?,
                my_sota: r.get(25)?,
                tx_pwr: r.get(26)?,
                operator: r.get(27)?,
                wl_id: r.get(28)?,
                wl_acc: r.get(29)?,
                wl_station: r.get(30)?,
                state: r.get(31)?,
                source: r.get(32)?,
                deleted: r.get(33)?,
                snapshot: r.get(34)?,
                version: r.get(35)?,
                ascii: {
                    let mut a = HashMap::new();
                    for (i, k) in INTL_FIELDS.iter().enumerate() {
                        // text only (QLog may have stored a number — then the plain column is compared)
                        if let Some(rusqlite::types::Value::Text(t)) = r.get::<_, Option<rusqlite::types::Value>>(36 + i)? {
                            a.insert(*k, t);
                        }
                    }
                    a
                },
                uuid: r.get(40)?,
                force: r.get::<_, Option<String>>(41)?.and_then(|x| serde_json::from_str(&x).ok()).unwrap_or_default(),
            })
        })
        .map_err(e)?;
    rows.collect::<Result<_, _>>().map_err(e)
}

fn snap_of(l: &Local) -> Fields {
    l.snapshot.as_deref().and_then(|x| serde_json::from_str(x).ok()).unwrap_or_default()
}

fn text_or_null(v: &str) -> Sql {
    if v.is_empty() { Sql::Null } else { Sql::Text(v.to_string()) }
}

// ---------------------------------------------------------------- stations ↔ locations

struct StInfo {
    sid: i64,
    call: String,
    grid: String,
    name: String,
    p: String,
    w: String,
    so: String,
    sig: String,
    info: String,
}

fn station_info(st: &Value) -> StInfo {
    let sid = num(&st["id"]).unwrap_or(0);
    let name = { let n = s(&st["name"]); if n.is_empty() { tr!("station {sid}", "stacja {sid}") } else { n } };
    let (p, w, so) = (s(&st["pota"]).to_uppercase(), s(&st["wwff"]).to_uppercase(), s(&st["sota"]).to_uppercase());
    let (mut sig, mut info) = (s(&st["sig"]).to_uppercase(), s(&st["sig_info"]).to_uppercase());
    if (sig == "POTA" && info == p) || (sig == "WWFF" && info == w) || (sig == "SOTA" && info == so) {
        sig.clear();
        info.clear();
    }
    StInfo { sid, call: s(&st["callsign"]).to_uppercase(), grid: s(&st["gridsquare"]).to_uppercase(), name, p, w, so, sig, info }
}

/// How a Wavelog station maps to a logger location (no writes).
enum LocMatch {
    /// already linked to this station
    Linked,
    /// a free location with the same data — will be linked
    Free,
    /// the same data as a location linked to another station (name) — QSOs go there
    Taken(String),
}

fn find_location(c: &Connection, acc: i64, si: &StInfo) -> Result<Option<(i64, LocMatch)>, String> {
    // linked to this account or to another token of the same owner (club) on this server — station ids belong to the
    // owner, so it is the same station (schema 12: two members' tokens of one club station → one location)
    if let Some(lid) = c
        .query_row(
            "SELECT l.id FROM location l JOIN location_account la ON la.location_id = l.id JOIN account a ON a.id = la.account_id
                                         JOIN account me ON me.id = ?1
             WHERE l.wavelog_station_id = ?2 AND a.base_url = me.base_url AND a.user_id IS me.user_id
             ORDER BY la.account_id <> ?1, l.id LIMIT 1",
            params![acc, si.sid],
            |r| r.get::<_, i64>(0),
        )
        .optional()
        .map_err(e)?
    {
        return Ok(Some((lid, LocMatch::Linked)));
    }
    let same = "callsign = ?1 AND substr(grid,1,6) = substr(?2,1,6) AND my_pota_ref = ?3 AND my_wwff_ref = ?4 AND my_sota_ref = ?5
                AND (?6 = '' OR (my_sig = ?6 AND my_sig_info = ?7))";
    let ps = params![si.call, si.grid, si.p, si.w, si.so, si.sig, si.info];
    let free: Option<i64> = c
        .query_row(&format!("SELECT id FROM location WHERE {same} AND wavelog_station_id IS NULL ORDER BY active DESC, id LIMIT 1"), ps, |r| r.get(0))
        .optional()
        .map_err(e)?;
    if let Some(lid) = free {
        return Ok(Some((lid, LocMatch::Free)));
    }
    let taken: Option<(i64, String)> = c
        .query_row(&format!("SELECT id, name FROM location WHERE {same} ORDER BY id LIMIT 1"), ps, |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()
        .map_err(e)?;
    Ok(taken.map(|(lid, n)| (lid, LocMatch::Taken(n))))
}

fn link_stations(tx: &Transaction, acc: i64, stations: &[Value], rep: &mut Report) -> Result<HashMap<i64, i64>, String> {
    let now = db::now_iso();
    let mut map = HashMap::new();
    for st in stations {
        let Some(sid) = num(&st["id"]) else { continue };
        let si = station_info(st);
        let StInfo { call, grid, name, p, w, so, sig, info, .. } = &si;
        let label = format!("„{name}” #{sid} ({call} {grid})");
        match find_location(tx, acc, &si)? {
            Some((lid, LocMatch::Linked)) => {
                // a rename in the window not yet sent (no network) — do not revert it with the Wavelog name
                tx.execute("UPDATE location SET name = ?2, updated_at = ?3 WHERE id = ?1 AND name <> ?2 AND wavelog_patch = 0", params![lid, name, now]).map_err(e)?;
                // the station was so far only with another token of this club — now also with this one
                if tx.execute("INSERT OR IGNORE INTO location_account (location_id, account_id) VALUES (?1, ?2)", params![lid, acc]).map_err(e)? == 1 {
                    rep.stations_linked.add(ex("linked_shared", &[&label, &lid]));
                }
                map.insert(sid, lid);
                continue;
            }
            Some((lid, LocMatch::Free)) => {
                tx.execute(
                    "UPDATE location SET account_id = ?2, wavelog_station_id = ?3, name = ?4, updated_at = ?5 WHERE id = ?1",
                    params![lid, acc, sid, name, now],
                )
                .map_err(e)?;
                tx.execute("INSERT OR IGNORE INTO location_account (location_id, account_id) VALUES (?1, ?2)", params![lid, acc]).map_err(e)?;
                rep.stations_linked.add(ex("linked", &[&label, &lid]));
                map.insert(sid, lid);
                continue;
            }
            Some((lid, LocMatch::Taken(lname))) => {
                rep.stations_notes.add(ex("same_data", &[&label, &lname, &lid]));
                map.insert(sid, lid);
                continue;
            }
            None => {}
        }
        let has_any: i64 = tx.query_row("SELECT count(*) FROM location WHERE callsign = ?1", [&call], |r| r.get(0)).map_err(e)?;
        tx.execute(
            "INSERT INTO location (callsign, name, grid, qth, my_pota_ref, my_wwff_ref, my_sota_ref, my_sig, my_sig_info, active,
                                   wavelog_station_id, account_id, source, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, 'wavelog', ?13, ?13)",
            params![call, name, grid, s(&st["city"]), p, w, so, sig, info, (has_any == 0) as i64, sid, acc, now],
        )
        .map_err(|x| tr!("location from station {label}: {x}", "lokalizacja ze stacji {label}: {x}"))?;
        let lid = tx.last_insert_rowid();
        tx.execute("INSERT OR IGNORE INTO location_account (location_id, account_id) VALUES (?1, ?2)", params![lid, acc]).map_err(e)?;
        rep.stations_new.add(ex("new_loc", &[&label, &lid]));
        map.insert(sid, lid);
    }
    Ok(map)
}

// ---------------------------------------------------------------- new locations → Wavelog stations

fn has_pending_stations(conn: &Connection, acc_id: i64) -> Result<bool, String> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM location WHERE account_id = ?1 AND ((wavelog_pending = 1 AND wavelog_station_id IS NULL)
                                                                       OR (wavelog_patch = 1 AND wavelog_station_id IS NOT NULL)))",
        [acc_id],
        |r| r.get(0),
    )
    .map_err(e)
}

fn has_scope(acc: &Account, scope: &str) -> bool {
    acc.scopes.split(|c: char| c == ',' || c.is_whitespace()).any(|x| x == scope)
}

/// Locations created in the window, waiting for a Wavelog station (account with `station:write`). A station with the
/// same data already exists — only linked (no duplicate). Otherwise `POST /station` (country and zones from another
/// station of this callsign; without one — from cty.csv, given when saved), then attached to the active logbook
/// (`PATCH /logbook/{id}` with the full station list; scope `logbook:write`) — Wavelog does not do that itself when a
/// station is created via the API. No connection: waits for the next run. Refusal (club token below officer, missing
/// scope, bad data): the location stays local with a note, and sync links it once someone creates a station with the
/// same data in Wavelog.
fn create_pending_stations(conn: &Connection, acc: &Account, cl: &Client, rep: &mut Report) -> Result<(), String> {
    patch_changed_stations(conn, acc, cl, rep)?;
    type Row = (i64, String, String, String, String, String, String, String, String, String, Option<i64>, Option<i64>, Option<i64>);
    let rows: Vec<Row> = {
        let mut st = conn
            .prepare(
                "SELECT id, callsign, name, grid, qth, my_pota_ref, my_wwff_ref, my_sota_ref, my_sig, my_sig_info, dxcc, cqz, ituz
                 FROM location WHERE account_id = ?1 AND wavelog_pending = 1 AND wavelog_station_id IS NULL ORDER BY id",
            )
            .map_err(e)?;
        let v = st
            .query_map([acc.id], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?, r.get(11)?, r.get(12)?))
            })
            .map_err(e)?
            .collect::<Result<_, _>>()
            .map_err(e)?;
        v
    };
    if rows.is_empty() {
        return Ok(());
    }
    let now = db::now_iso();
    let refuse = |lid: i64, label: &str, why: String, rep: &mut Report| -> Result<(), String> {
        conn.execute("UPDATE location SET wavelog_pending = 0, wavelog_note = ?2, updated_at = ?3 WHERE id = ?1", params![lid, why, now]).map_err(e)?;
        rep.errors.add(ex("station_not_created", &[&label, &why]));
        Ok(())
    };
    let list_stations = || -> Result<Option<Vec<Value>>, String> {
        let r = cl.request("GET", "station", None)?;
        Ok(r.ok().then(|| r.body["data"].as_array().cloned().unwrap_or_default()))
    };
    let mut stations = match list_stations() {
        Ok(Some(v)) => v,
        Ok(None) | Err(_) => {
            eprintln!("account \"{}\": station list unavailable — new locations wait", acc.name);
            return Ok(());
        }
    };
    let same = |st: &Value, l: &Row| {
        let si = station_info(st);
        let g6 = |g: &str| g.chars().take(6).collect::<String>();
        si.call == l.1 && g6(&si.grid) == g6(&l.3) && si.p == l.5 && si.w == l.6 && si.so == l.7 && si.sig == l.8 && si.info == l.9
    };
    for l in &rows {
        let (lid, call, name) = (l.0, &l.1, &l.2);
        let label = format!("„{name}” ({call} {})", l.3);
        let found = stations.iter().find(|st| same(st, l)).and_then(|st| num(&st["id"]));
        let (sid, existed) = match found {
            Some(sid) => (sid, true),
            None => {
                let sib = stations.iter().find(|st| s(&st["callsign"]).eq_ignore_ascii_case(call));
                let pick = |k: &str, own: Option<i64>| sib.and_then(|x| num(&x[k])).or(own);
                let (Some(dxcc), Some(cq), Some(itu)) = (pick("dxcc", l.10), pick("cq", l.11), pick("itu", l.12)) else {
                    let why = tr!(
                        "unknown DXCC country or CQ/ITU zones of the callsign — create the station in Wavelog manually",
                        "nieznany kraj DXCC albo strefy CQ/ITU znaku — załóż stację w Wavelogu ręcznie"
                    );
                    refuse(lid, &label, why, rep)?;
                    continue;
                };
                let mut body = json!({"name": name, "callsign": call, "gridsquare": l.3, "city": l.4, "dxcc": dxcc, "cq": cq, "itu": itu});
                for (k, v) in [("pota", &l.5), ("wwff", &l.6), ("sota", &l.7), ("sig", &l.8), ("sig_info", &l.9)] {
                    if !v.is_empty() {
                        body[k] = json!(v);
                    }
                }
                let r = match cl.request("POST", "station", Some(&body)) {
                    Ok(r) => r,
                    Err(x) => {
                        eprintln!("location {label}: {x} — will retry on the next run");
                        rep.interrupted = true;
                        return Ok(());
                    }
                };
                if r.status == 409 {
                    // "an identical one already exists" — someone just created it: reload the list and link
                    stations = list_stations()?.unwrap_or_default();
                    match stations.iter().find(|st| same(st, l)).and_then(|st| num(&st["id"])) {
                        Some(sid) => (sid, true),
                        None => {
                            let why = tr!(
                                "Wavelog: such a station already exists, but I cannot find it ({})",
                                "Wavelog: taka stacja już jest, ale nie umiem jej znaleźć ({})",
                                r.error_text()
                            );
                            refuse(lid, &label, why, rep)?;
                            continue;
                        }
                    }
                } else if r.ok() && num(&r.body["data"]["id"]).is_some() {
                    stations.push(r.body["data"].clone());
                    (num(&r.body["data"]["id"]).unwrap_or(0), false)
                } else {
                    let code = r.body["error"]["code"].as_str().unwrap_or("");
                    let why = match code {
                        "insufficient_club_permission" => tr!(
                            "club token without officer rights — the club officer creates the station; sync will link it to this location",
                            "token klubowy bez uprawnień oficera — stację zakłada oficer klubu; synchronizacja powiąże ją z tą lokalizacją"
                        ),
                        "insufficient_scope" => tr!(
                            "token without the station:write scope — a new token with this scope, or create the station manually",
                            "token bez zakresu station:write — nowy token z tym zakresem albo stacja założona ręcznie"
                        ),
                        _ => r.error_text(),
                    };
                    refuse(lid, &label, why, rep)?;
                    continue;
                }
            }
        };
        // this station already has a location in the logger — not linked twice (find_location recognizes by station)
        let other: Option<String> = conn
            .query_row("SELECT name FROM location WHERE account_id = ?1 AND wavelog_station_id = ?2", params![acc.id, sid], |r| r.get(0))
            .optional()
            .map_err(e)?;
        if let Some(o) = other {
            let why = tr!("station #{sid} is already linked to location \"{o}\"", "stacja #{sid} jest już powiązana z lokalizacją „{o}”");
            refuse(lid, &label, why, rep)?;
            continue;
        }
        let note = if existed { None } else { link_logbook(cl, acc, sid) };
        conn.execute(
            "UPDATE location SET wavelog_station_id = ?2, wavelog_pending = 0, wavelog_note = ?3, updated_at = ?4 WHERE id = ?1",
            params![lid, sid, note, now],
        )
        .map_err(e)?;
        // explicit station selection of the account — the new station is added to it (otherwise its QSOs would not go out)
        if let Some(mut c) = acc.chosen() {
            c.insert(sid);
            let mut v: Vec<i64> = c.into_iter().collect();
            v.sort();
            set_stations(conn, acc.id, Some(&v))?;
        }
        let ex_msg = ex(if existed { "created_existing" } else { "created" }, &[&label, &sid, &note.as_deref().map(|n| format!(" — {n}")).unwrap_or_default()]);
        eprintln!("account \"{}\": {}", acc.name, ex_text(&ex_msg));
        rep.stations_created.add(ex_msg);
    }
    Ok(())
}

/// Name and QTH changed in the window → `PATCH /station/{id}` (name, city). No network — waits; refusal — a note on the
/// location, and the next sync restores the name from Wavelog (so both sides agree).
fn patch_changed_stations(conn: &Connection, acc: &Account, cl: &Client, rep: &mut Report) -> Result<(), String> {
    let rows: Vec<(i64, i64, String, String)> = {
        let mut st = conn
            .prepare("SELECT id, wavelog_station_id, name, qth FROM location WHERE account_id = ?1 AND wavelog_patch = 1 AND wavelog_station_id IS NOT NULL ORDER BY id")
            .map_err(e)?;
        let v = st.query_map([acc.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).map_err(e)?.collect::<Result<_, _>>().map_err(e)?;
        v
    };
    let now = db::now_iso();
    for (lid, sid, name, qth) in rows {
        let r = match cl.request("PATCH", &format!("station/{sid}"), Some(&json!({"name": name, "city": qth}))) {
            Ok(r) => r,
            Err(x) => {
                eprintln!("location \"{name}\": {x} — station change on the next run");
                rep.interrupted = true;
                return Ok(());
            }
        };
        let note = if r.ok() {
            rep.stations_updated.add(ex("station_updated", &[&name, &sid]));
            None
        } else {
            let why = match r.body["error"]["code"].as_str().unwrap_or("") {
                "insufficient_club_permission" => tr!(
                    "club token without officer rights — the club officer changes the station name",
                    "token klubowy bez uprawnień oficera — nazwę stacji zmienia oficer klubu"
                ),
                "insufficient_scope" => tr!("token without the station:write scope", "token bez zakresu station:write"),
                _ => r.error_text(),
            };
            rep.errors.add(ex("station_update_refused", &[&name, &sid, &why]));
            Some(tr!("the name/QTH change did not reach Wavelog: {why}", "zmiana nazwy/QTH nie poszła do Waveloga: {why}"))
        };
        conn.execute("UPDATE location SET wavelog_patch = 0, wavelog_note = ?2, updated_at = ?3 WHERE id = ?1", params![lid, note, now]).map_err(e)?;
    }
    Ok(())
}

/// Attaches the station to the active logbook. Returns a note when that failed (the station works anyway — the QSOs are
/// in Wavelog, they are just not visible in the logbook view until someone attaches it).
fn link_logbook(cl: &Client, acc: &Account, sid: i64) -> Option<String> {
    if !has_scope(acc, "logbook:write") {
        return Some(tr!(
            "token without the logbook:write scope — attach the station to the logbook in Wavelog",
            "token bez zakresu logbook:write — dopnij stację do logbooka w Wavelogu"
        ));
    }
    let r = match cl.request("GET", "logbook", None) {
        Ok(r) if r.ok() => r,
        Ok(r) => return Some(format!("logbook: {}", r.error_text())),
        Err(x) => return Some(format!("logbook: {x}")),
    };
    let Some(lb) = r.body["data"].as_array().and_then(|a| a.iter().find(|x| x["active"].as_bool() == Some(true))).cloned() else {
        return Some(tr!(
            "the account has no active logbook — attach the station in Wavelog",
            "konto nie ma aktywnego logbooka — dopnij stację w Wavelogu"
        ));
    };
    let mut ids: Vec<i64> = lb["station_ids"].as_array().map(|a| a.iter().filter_map(num).collect()).unwrap_or_default();
    if ids.contains(&sid) {
        return None;
    }
    ids.push(sid);
    let lname = s(&lb["name"]);
    match cl.request("PATCH", &format!("logbook/{}", num(&lb["id"]).unwrap_or(0)), Some(&json!({"station_ids": ids}))) {
        Ok(r) if r.ok() => {
            eprintln!("  station #{sid} attached to logbook \"{lname}\"");
            None
        }
        Ok(r) => Some(tr!("not attached to logbook \"{lname}\": {}", "nie dopięta do logbooka „{lname}”: {}", r.error_text())),
        Err(x) => Some(tr!("not attached to logbook \"{lname}\": {x}", "nie dopięta do logbooka „{lname}”: {x}")),
    }
}

fn loc_key_of(tx: &Connection, lid: i64) -> Result<LocKey, String> {
    tx.query_row(
        "SELECT callsign, upper(substr(grid,1,6)), my_pota_ref, my_wwff_ref, my_sota_ref FROM location WHERE id = ?1",
        [lid],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
    )
    .map_err(e)
}

// ---------------------------------------------------------------- moving QSOs to another location

/// Result of a move (dry run or real). Label = "date time CALL band".
#[derive(Default, serde::Serialize)]
pub struct MoveReport {
    /// only in the logger (not yet in Wavelog) — moved locally, the upload goes to the new location's station
    pub local: Vec<String>,
    /// in Wavelog, without any uploads or confirmations — moved there too ("label: how"; see `move_qsos`)
    pub wavelog: Vec<String>,
    /// already in this location
    pub same: Vec<String>,
    /// left untouched: (uuid, label, reason)
    pub blocked: Vec<(String, String, String)>,
    /// actually moved
    pub done: usize,
    /// moved, with something left to finish (an old copy in Wavelog to delete on the next upload)
    pub notes: Vec<String>,
}

/// ADIF fields with uploads and confirmations (Wavelog, AdifHelper): value Y/M/Q/R/V = something already went out or
/// came in. (field, English label, Polish label)
const QSL_FIELDS: [(&str, &str, &str); 14] = [
    ("qsl_sent", "QSL card sent", "karta QSL wysłana"), ("qsl_rcvd", "QSL card received", "karta QSL otrzymana"),
    ("lotw_qsl_sent", "LoTW sent", "LoTW wysłana"), ("lotw_qsl_rcvd", "LoTW confirmed", "LoTW potwierdzona"),
    ("eqsl_qsl_sent", "eQSL sent", "eQSL wysłana"), ("eqsl_qsl_rcvd", "eQSL confirmed", "eQSL potwierdzona"),
    ("qrzcom_qso_upload_status", "QRZ.com sent", "QRZ.com wysłana"),
    ("qrzcom_qso_download_status", "QRZ.com confirmed", "QRZ.com potwierdzona"),
    ("clublog_qso_upload_status", "Club Log sent", "Club Log wysłana"), ("hrdlog_qso_upload_status", "HRDLog sent", "HRDLog wysłana"),
    ("dcl_qsl_sent", "DCL sent", "DCL wysłana"), ("dcl_qsl_rcvd", "DCL confirmed", "DCL potwierdzona"),
    ("hamqth_qso_upload_status", "HamQTH sent", "HamQTH wysłana"), ("hamlogeu_qso_upload_status", "HAMLOG.EU sent", "HAMLOG.EU wysłana"),
];

/// Upload and confirmation state of one QSO in Wavelog: the list of the ones set ("LoTW sent", …). Read via the ADIF list
/// (`format=adif`, ascending by id; `since_id = id − 1`, one QSO) — the JSON API does not return these fields.
fn qsl_state(cl: &Client, wl_id: i64, sid: i64) -> Result<Vec<String>, String> {
    let r = cl.request("GET", &format!("qso?format=adif&station_id={sid}&since_id={}&per_page=1", wl_id - 1), None)?;
    if !r.ok() {
        return Err(tr!("cannot read the confirmation state: {}", "nie umiem odczytać stanu potwierdzeń: {}", r.error_text()));
    }
    let d = &r.body["data"];
    if num(&d["lastfetchedid"]) != Some(wl_id) {
        return Err(tr!("QSO #{wl_id} is not in Wavelog on station #{sid}", "łączności #{wl_id} nie ma w Wavelogu na stacji #{sid}"));
    }
    let recs = crate::wsjtx::parse_adif(d["adif"].as_str().unwrap_or(""));
    let rec = recs.first().ok_or_else(|| tr!("empty ADIF record of QSO #{wl_id}", "pusty zapis ADIF łączności #{wl_id}"))?;
    Ok(QSL_FIELDS
        .iter()
        .filter(|(f, _, _)| rec.get(*f).is_some_and(|v| matches!(v.trim().to_uppercase().as_str(), "Y" | "M" | "Q" | "R" | "V")))
        .map(|(_, en, pl)| (if crate::tr::pl() { pl } else { en }).to_string())
        .collect())
}

/// Moves QSOs to location `loc_id` — of the same or another callsign — and, optionally, to another operator (`operator`;
/// on a callsign with a personal Wavelog account the operator is always its owner; None — each QSO keeps its own).
/// Unsent — locally only (the upload goes to the new location's station with its operator's token, `route`).
/// Sent to Wavelog: first the upload and confirmation state is read; with anything sent/confirmed — left untouched (the
/// LoTW/eQSL/QRZ state in Wavelog must not be lost). Without — moved in Wavelog too:
/// - to another station (another location or another account): first sent to the new station, and only once Wavelog has
///   accepted it deleted from the old one — nothing is lost when the new account refuses; when the deletion fails, the
///   old copy waits as a deletion marker for the next upload of its account;
/// - on the same station (only the operator changes): Wavelog would refuse the new copy as a duplicate (same station) and
///   the API does not change the operator — deleted there and sent again (the QSO stays here "to send").
///
/// `dry_run` — classification only (with a Wavelog read), no changes.
pub fn move_qsos(conn: &mut Connection, uuids: &[String], loc_id: i64, operator: Option<&str>, dry_run: bool) -> Result<MoveReport, String> {
    type L = (String, String, String, String, String, String, String, Option<i64>, Option<i64>, String);
    let loc: L = conn
        .query_row(
            "SELECT callsign, coalesce(grid,''), coalesce(my_pota_ref,''), coalesce(my_wwff_ref,''), coalesce(my_sota_ref,''),
                    coalesce(my_sig,''), coalesce(my_sig_info,''), account_id, wavelog_station_id, name FROM location WHERE id = ?1",
            [loc_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?)),
        )
        .optional()
        .map_err(e)?
        .ok_or_else(|| tr!("no location {loc_id}", "nie ma lokalizacji {loc_id}"))?;
    let up = |x: &str| x.trim().to_uppercase();
    let call = up(&loc.0);
    // someone's personal callsign — the operator is always its owner (as when saving a QSO, db::add_qso)
    let personal = db::personal_call(conn, &call)?;
    let want_op = operator.map(up).filter(|o| !o.is_empty());
    let g6 = |g: &str| g.chars().take(6).collect::<String>().to_uppercase();
    let accounts = list_accounts(conn)?;
    let acc_name = |id: i64| accounts.iter().find(|a| a.id == id).map(|a| a.name.clone()).unwrap_or_else(|| format!("#{id}"));
    // accounts of the new location's station: (station, [(account, its operator, main account)]) — like `station_routes`
    let routes: HashMap<i64, Vec<(i64, String, bool)>> = match loc.8 {
        Some(sid) => {
            let mut st = conn
                .prepare(
                    "SELECT a.id, upper(coalesce(nullif(trim(a.operator), ''), a.owner)), l.account_id IS a.id
                     FROM location l JOIN location_account la ON la.location_id = l.id JOIN account a ON a.id = la.account_id
                     WHERE l.id = ?1 AND a.removed_at IS NULL ORDER BY a.id",
                )
                .map_err(e)?;
            let v = st.query_map([loc_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
            HashMap::from([(sid, v)])
        }
        None => HashMap::new(),
    };
    struct Remote {
        uuid: String,
        label: String,
        id: i64,
        acc: i64,
        sid: i64,
        op: String,
        old_st: String,
        old_op: String,
        to_acc: i64,
        to_sid: i64,
    }
    let mut rep = MoveReport::default();
    let mut remote: Vec<Remote> = Vec::new();
    let mut local_u: Vec<(String, String)> = Vec::new();
    for u in uuids {
        type Q = (String, String, String, String, String, String, String, String, String, String, Option<i64>, Option<i64>, Option<i64>, String, bool, String);
        let q: Option<Q> = conn
            .query_row(
                "SELECT upper(station_callsign), call, substr(start_utc,1,16), coalesce(band,''), upper(coalesce(my_grid,'')), upper(coalesce(my_pota_ref,'')),
                        upper(coalesce(my_wwff_ref,'')), upper(coalesce(my_sota_ref,'')), upper(coalesce(my_sig,'')), upper(coalesce(my_sig_info,'')),
                        wavelog_id, wavelog_account_id, wavelog_station_id, sync_state, deleted_at IS NOT NULL, upper(coalesce(operator,''))
                 FROM qso WHERE uuid = ?1",
                [u],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?, r.get(11)?, r.get(12)?, r.get(13)?, r.get(14)?, r.get(15)?)),
            )
            .optional()
            .map_err(e)?;
        let Some(q) = q else { continue };
        if q.14 {
            continue;
        }
        let label = format!("{} {} {}", q.2.replace('T', " "), q.1, q.3);
        let op = if personal { call.clone() } else { want_op.clone().unwrap_or_else(|| q.15.clone()) };
        let same_loc = g6(&q.4) == g6(&loc.1) && q.5 == up(&loc.2) && q.6 == up(&loc.3) && q.7 == up(&loc.4) && q.9 == up(&loc.6)
            && (q.8 == up(&loc.5) || loc.5.is_empty());
        if same_loc && q.0 == call && q.15 == op {
            rep.same.push(label);
            continue;
        }
        match (q.10, q.11, q.12) {
            (Some(id), Some(acc), Some(sid)) => {
                if q.13 == "conflict" {
                    rep.blocked.push((u.clone(), label, tr!("resolve the conflict with Wavelog first", "najpierw rozstrzygnij konflikt z Wavelogiem")));
                    continue;
                }
                let to = loc.8.and_then(|to_sid| route(&routes, to_sid, &op).map(|a| (a, to_sid)));
                let Some((to_acc, to_sid)) = to else {
                    let why = tr!(
                        "the new location has no Wavelog station — deleted there, the QSO would have nowhere to go back to",
                        "nowa lokalizacja nie ma stacji w Wavelogu — usunięta tam, łączność nie miałaby dokąd wrócić"
                    );
                    rep.blocked.push((u.clone(), label, why));
                    continue;
                };
                remote.push(Remote { uuid: u.clone(), label, id, acc, sid, op, old_st: q.0, old_op: q.15, to_acc, to_sid });
            }
            _ => {
                local_u.push((u.clone(), op));
                rep.local.push(label);
            }
        }
    }
    // Wavelog clients by account (the old one reads the confirmation state and deletes, the new one receives)
    let mut clients: HashMap<i64, Client> = HashMap::new();
    for id in remote.iter().flat_map(|r| [r.acc, r.to_acc]) {
        if clients.contains_key(&id) {
            continue;
        }
        if let Some(a) = accounts.iter().find(|a| a.id == id) {
            if let Ok(t) = a.token() {
                clients.insert(id, Client::new(&a.base_url, &t));
            }
        }
    }
    let client = |acc: i64| clients.get(&acc);
    let same_server = |a: i64, b: i64| {
        let url = |id: i64| accounts.iter().find(|x| x.id == id).map(|x| x.base_url.trim_end_matches('/').to_lowercase());
        url(a).is_some() && url(a) == url(b)
    };
    let mut ok_remote: Vec<Remote> = Vec::new();
    for r in remote {
        let (Some(cl), Some(_)) = (client(r.acc), client(r.to_acc)) else {
            let why = tr!("a Wavelog account of this move is removed or has no token", "konto Waveloga tego przeniesienia jest usunięte albo bez tokenu");
            rep.blocked.push((r.uuid, r.label, why));
            continue;
        };
        match qsl_state(cl, r.id, r.sid) {
            Ok(v) if v.is_empty() => ok_remote.push(r),
            Ok(v) => rep.blocked.push((r.uuid, r.label, tr!("in Wavelog: {}", "w Wavelogu: {}", v.join(", ")))),
            Err(x) => rep.blocked.push((r.uuid, r.label, x)),
        }
    }
    let in_place = |r: &Remote| r.to_sid == r.sid && same_server(r.acc, r.to_acc);
    rep.wavelog = ok_remote
        .iter()
        .map(|r| {
            if in_place(r) {
                tr!("{}: deleted in Wavelog and sent again (\"{}\")", "{}: usunięta w Wavelogu i wysłana ponownie („{}”)", r.label, acc_name(r.to_acc))
            } else if r.to_acc == r.acc {
                tr!(
                    "{}: sent to the station of \"{}\", then deleted from the old one",
                    "{}: wysłana na stację lokalizacji „{}”, potem usunięta ze starej",
                    r.label,
                    loc.9
                )
            } else {
                tr!(
                    "{}: sent to \"{}\", then deleted from \"{}\"",
                    "{}: wysłana na „{}”, potem usunięta z „{}”",
                    r.label,
                    acc_name(r.to_acc),
                    acc_name(r.acc)
                )
            }
        })
        .collect();
    if dry_run {
        return Ok(rep);
    }
    let nz = |x: &str| (!x.is_empty()).then(|| x.to_string());
    let now = db::now_iso();
    // the QSO's new callsign, location fields and operator; `unlink` — no longer in Wavelog, "to send"
    let set_loc = |c: &Connection, u: &str, op: &str, unlink: bool| -> Result<usize, String> {
        c.execute(
            &format!(
                "UPDATE qso SET station_callsign = ?9, operator = ?10, my_grid = ?2, my_pota_ref = ?3, my_wwff_ref = ?4, my_sota_ref = ?5,
                        my_sig = ?6, my_sig_info = ?7, updated_at = ?8, sync_version = sync_version + 1{}
                 WHERE uuid = ?1 AND deleted_at IS NULL",
                if unlink {
                    ", wavelog_id = NULL, wavelog_account_id = NULL, wavelog_station_id = NULL, wavelog_snapshot = NULL,
                       sync_state = 'send', sync_error = NULL, sync_conflict = NULL"
                } else {
                    ""
                }
            ),
            params![u, nz(&loc.1), nz(&loc.2), nz(&loc.3), nz(&loc.4), nz(&loc.5), nz(&loc.6), now, call, nz(op)],
        )
        .map_err(e)
    };
    {
        let tx = conn.transaction().map_err(e)?;
        for (u, op) in &local_u {
            rep.done += set_loc(&tx, u, op, false)?;
        }
        tx.commit().map_err(e)?;
    }
    for r in ok_remote {
        let (Some(old_cl), Some(new_cl)) = (client(r.acc), client(r.to_acc)) else { continue };
        if in_place(&r) {
            match old_cl.request("DELETE", &format!("qso/{}", r.id), None) {
                Ok(x) if x.ok() || x.status == 404 => {
                    rep.done += set_loc(conn, &r.uuid, &r.op, true)?;
                    eprintln!("move: {} — deleted in Wavelog (#{}), to be sent again to station #{}", r.label, r.id, r.to_sid);
                }
                Ok(x) => rep.blocked.push((r.uuid, r.label, tr!("deletion in Wavelog refused: {}", "usunięcie w Wavelogu odrzucone: {}", x.error_text()))),
                Err(x) => rep.blocked.push((r.uuid, r.label, x)),
            }
            continue;
        }
        // first to the new station — the QSO as it will be after the move
        let Some(mut l) = load_local(conn, &r.uuid)? else { continue };
        if l.deleted || l.wl_id != Some(r.id) {
            rep.blocked.push((r.uuid, r.label, tr!("the QSO changed meanwhile — try again", "łączność zmieniła się w międzyczasie — spróbuj ponownie")));
            continue;
        }
        l.station = call.clone();
        l.operator = r.op.clone();
        l.my_grid = loc.1.clone();
        l.my_pota = loc.2.clone();
        l.my_wwff = loc.3.clone();
        l.my_sota = loc.4.clone();
        let lf = local_fields(&l);
        let body = post_body(&l, &lf, r.to_sid);
        let res = match new_cl.request("POST", "qso", Some(&Value::Object(body))) {
            Ok(x) if x.ok() => num(&x.body["data"]["id"]).map(|id| (id, remote_fields(&x.body["data"]))).ok_or_else(|| {
                tr!("Wavelog accepted it but returned no id", "Wavelog przyjął, ale nie podał numeru")
            }),
            // already on the new station (an earlier, interrupted move) — link to it
            Ok(x) if x.status == 400 => match find_remote(new_cl, r.to_sid, &l)? {
                Some(f) => Ok((num(&f["id"]).unwrap_or(0), remote_fields(&f))),
                None => Err(x.error_text()),
            },
            Ok(x) => Err(x.error_text()),
            Err(x) => Err(x),
        };
        let (rid, rf) = match res {
            Ok(v) => v,
            Err(x) => {
                let why = tr!("refused by \"{}\": {} — left unchanged", "odrzucona przez „{}”: {} — bez zmian", acc_name(r.to_acc), x);
                rep.blocked.push((r.uuid, r.label, why));
                continue;
            }
        };
        let snap = serde_json::to_string(&rf).map_err(e)?;
        conn.execute(
            "UPDATE qso SET station_callsign = ?2, operator = ?3, my_grid = ?4, my_pota_ref = ?5, my_wwff_ref = ?6, my_sota_ref = ?7,
                    my_sig = ?8, my_sig_info = ?9, updated_at = ?10, sync_version = sync_version + 1,
                    wavelog_id = ?11, wavelog_account_id = ?12, wavelog_station_id = ?13, wavelog_snapshot = ?14,
                    sync_state = 'synced', sync_error = NULL, sync_conflict = NULL
             WHERE uuid = ?1 AND deleted_at IS NULL",
            params![r.uuid, call, nz(&r.op), nz(&loc.1), nz(&loc.2), nz(&loc.3), nz(&loc.4), nz(&loc.5), nz(&loc.6), now, rid, r.to_acc, r.to_sid, snap],
        )
        .map_err(e)?;
        rep.done += 1;
        eprintln!("move: {} — sent to station #{} (#{rid}, account {}), deleting #{} from account {}", r.label, r.to_sid, r.to_acc, r.id, r.acc);
        let deleted = match old_cl.request("DELETE", &format!("qso/{}", r.id), None) {
            Ok(x) if x.ok() || x.status == 404 => Ok(()),
            Ok(x) => Err(x.error_text()),
            Err(x) => Err(x),
        };
        if let Err(x) = deleted {
            // the old copy waits as a deletion marker — the next upload of the old account deletes it (`push`)
            conn.execute(
                "INSERT INTO qso (uuid, station_callsign, operator, call, start_utc, end_utc, freq_mhz, band, mode, submode,
                                  wavelog_id, wavelog_account_id, wavelog_station_id, sync_state, source, created_at, updated_at, deleted_at)
                 SELECT ?2, ?3, ?4, call, start_utc, end_utc, freq_mhz, band, mode, submode, ?5, ?6, ?7, 'queued', 'move', ?8, ?8, ?8
                 FROM qso WHERE uuid = ?1",
                params![r.uuid, uuid::Uuid::new_v4().to_string(), r.old_st, nz(&r.old_op), r.id, r.acc, r.sid, now],
            )
            .map_err(e)?;
            eprintln!("move: {} — deleting the old copy #{} failed ({x}), waits for the next upload", r.label, r.id);
            rep.notes.push(tr!(
                "{}: the old copy (#{}) in \"{}\" was not deleted ({}) — it will be deleted on the next upload",
                "{}: starej kopii (#{}) w „{}” nie udało się usunąć ({}) — zostanie usunięta przy następnej wysyłce",
                r.label,
                r.id,
                acc_name(r.acc),
                x
            ));
        }
    }
    Ok(rep)
}

// ---------------------------------------------------------------- reconciliation (in a transaction)

/// Link to a QSO in Wavelog. The state is saved only when the QSO has not changed in the window since the start of the
/// run (same `sync_version`); otherwise "queued" — the newer change goes out on the next run.
fn save_link(c: &Connection, l: &mut Local, acc: i64, rid: i64, sid: i64, rf: &Fields, state: &str) -> Result<(), String> {
    let snap = serde_json::to_string(rf).map_err(e)?;
    c.execute(
        "UPDATE qso SET wavelog_id = ?2, wavelog_account_id = ?3, wavelog_station_id = ?4, wavelog_snapshot = ?5,
                        sync_state = CASE WHEN sync_version = ?7 THEN ?6 ELSE 'queued' END,
                        sync_error = NULL, sync_conflict = NULL WHERE id = ?1",
        params![l.id, rid, acc, sid, snap, state, l.version],
    )
    .map_err(e)?;
    l.wl_id = Some(rid);
    l.wl_acc = Some(acc);
    l.wl_station = Some(sid);
    l.snapshot = Some(snap);
    l.state = state.into();
    Ok(())
}

/// Upload state — only when the QSO has not changed in the window since the start of the run (see `save_link`).
fn set_state(c: &Connection, l: &mut Local, state: &str, err: Option<&str>) -> Result<(), String> {
    c.execute("UPDATE qso SET sync_state = ?2, sync_error = ?3 WHERE id = ?1 AND sync_version = ?4", params![l.id, state, err, l.version])
        .map_err(e)?;
    l.state = state.into();
    Ok(())
}

/// Before upload: whether the QSO is still as it was at reconciliation (the window may have changed or deleted it
/// meanwhile — then it waits for the next run, which sees the new state).
fn unchanged_since_start(c: &Connection, l: &Local) -> Result<bool, String> {
    let r: Option<(i64, bool)> = c
        .query_row("SELECT sync_version, deleted_at IS NOT NULL FROM qso WHERE id = ?1", [l.id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()
        .map_err(e)?;
    Ok(r == Some((l.version, l.deleted)))
}

fn diff_text(keys: &[String], a: &Fields, b: &Fields, la: &str, lb: &str) -> String {
    keys.iter()
        .map(|k| format!("{k}: {la} „{}” / {lb} „{}”", a.get(k).map(String::as_str).unwrap_or(""), b.get(k).map(String::as_str).unwrap_or("")))
        .collect::<Vec<_>>()
        .join("; ")
}

/// Database column for a comparison field (Fields) and the value to store; None = field not stored locally.
fn column_value(k: &str, v: &str) -> Result<Option<(&'static str, Sql)>, String> {
    Ok(Some(match k {
        "start" => ("start_utc", iso_from_key(v).map(Sql::Text).ok_or_else(|| tr!("bad time from Wavelog: {v}", "zły czas z Waveloga: {v}"))?),
        "freq_hz" => ("freq_mhz", if v.is_empty() { Sql::Null } else { Sql::Real(v.parse::<f64>().unwrap_or(0.0) / 1e6) }),
        "gridsquare" => ("grid", text_or_null(v)),
        "call" => ("call", text_or_null(v)),
        "band" => ("band", text_or_null(v)),
        "mode" => ("mode", text_or_null(v)),
        "submode" => ("submode", text_or_null(v)),
        "rst_sent" => ("rst_sent", text_or_null(v)),
        "rst_rcvd" => ("rst_rcvd", text_or_null(v)),
        "name" => ("name", text_or_null(v)),
        "qth" => ("qth", text_or_null(v)),
        "comment" => ("comment", text_or_null(v)),
        "notes" => ("notes", text_or_null(v)),
        "sota_ref" => ("sota_ref", text_or_null(v)),
        "pota_ref" => ("pota_ref", text_or_null(v)),
        "wwff_ref" => ("wwff_ref", text_or_null(v)),
        "iota" => ("iota", text_or_null(v)),
        "sig" => ("sig", text_or_null(v)),
        "sig_info" => ("sig_info", text_or_null(v)),
        _ => return Ok(None),
    }))
}

/// Values from Wavelog into the local QSO (only the given fields) — in the database and in memory (a PATCH in the same
/// run computes differences from memory; without this it would revert the Wavelog change).
fn apply_remote(c: &Connection, l: &mut Local, keys: &[String], rf: &Fields) -> Result<(), String> {
    for k in keys {
        let v = &rf[k];
        if let Some((col, val)) = column_value(k, v)? {
            c.execute(&format!("UPDATE qso SET {col} = ?2 WHERE id = ?1"), params![l.id, val]).map_err(e)?;
        }
        if let Some(&kk) = INTL_FIELDS.iter().find(|f| **f == k.as_str()) {
            // new value from Wavelog — ASCII version recomputed (the old one must not mask it in comparisons)
            let a = to_ascii(v);
            c.execute(&format!("UPDATE qso SET {k}_ascii = ?2 WHERE id = ?1"), params![l.id, a]).map_err(e)?;
            match a {
                Some(a) => l.ascii.insert(kk, a),
                None => l.ascii.remove(kk),
            };
        }
        match k.as_str() {
            "start" => l.start = iso_from_key(v).unwrap_or_else(|| l.start.clone()),
            "freq_hz" => l.freq = v.parse::<f64>().ok().map(|h| h / 1e6),
            "call" => l.call = v.clone(),
            "gridsquare" => {
                l.t.insert("grid", v.clone());
            }
            other => {
                if let Some(x) = l.t.get_mut(other) {
                    *x = v.clone();
                }
            }
        }
    }
    Ok(())
}

/// Conflict to decide (`sync_conflict` column): kind, fields (base / here / Wavelog) and the Wavelog state it was
/// compared with — resolving it needs no new download.
fn conflict_json(kind: &str, fields: &[(String, String, String, String)], rf: Option<&Fields>) -> String {
    json!({
        "kind": kind,
        "fields": fields.iter().map(|(k, b, l, r)| json!({"field": k, "base": b, "local": l, "remote": r})).collect::<Vec<_>>(),
        "remote": rf,
    })
    .to_string()
}

fn set_conflict(c: &Connection, l: &mut Local, msg: &str, cj: &str) -> Result<(), String> {
    c.execute("UPDATE qso SET sync_state = 'conflict', sync_error = ?2, sync_conflict = ?3 WHERE id = ?1", params![l.id, msg, cj]).map_err(e)?;
    l.state = "conflict".into();
    Ok(())
}

/// Changes from Wavelog in an already linked QSO.
fn reconcile_linked(tx: &Transaction, l: &mut Local, rf: &Fields, rep: &mut Report) -> Result<(), String> {
    if l.deleted {
        // deleted here: the deletion goes to Wavelog (queued / error); otherwise — keep it and report
        if !matches!(l.state.as_str(), "queued" | "error") {
            rep.conflicts.add(ex("deleted_here_kept", &[&desc(l)]));
        }
        return Ok(());
    }
    let snap = snap_of(l);
    if &snap == rf && l.state != "conflict" {
        rep.unchanged += 1;
        return Ok(());
    }
    let changed: Vec<String> = rf.keys().filter(|k| snap.get(*k) != rf.get(*k)).cloned().collect();
    let snap_json = serde_json::to_string(rf).map_err(e)?;
    if l.state == "synced" {
        apply_remote(tx, l, &changed, rf)?;
        tx.execute("UPDATE qso SET wavelog_snapshot = ?2, updated_at = ?3 WHERE id = ?1", params![l.id, snap_json, db::now_iso()]).map_err(e)?;
        rep.remote_edits.add(ex("remote_edit", &[&desc(l), &diff_plain(&changed, &snap, rf, "→")]));
        l.snapshot = Some(snap_json);
        return Ok(());
    }
    // changed here too (queued / error / unresolved conflict): three-way merge against the base
    let lf = local_fields(l);
    let empty = String::new();
    let mut theirs: Vec<String> = Vec::new(); // changed only in Wavelog → here
    let mut clash: Vec<(String, String, String, String)> = Vec::new();
    for k in &changed {
        let (b, lv, rv) = (snap.get(k).unwrap_or(&empty), lf.get(k).unwrap_or(&empty), &rf[k]);
        if local_same(l, k, lv, rv) {
            continue;
        }
        if local_same(l, k, lv, b) {
            theirs.push(k.clone());
        } else {
            clash.push((k.clone(), b.clone(), lv.clone(), rv.clone()));
        }
    }
    apply_remote(tx, l, &theirs, rf)?;
    if !clash.is_empty() {
        // the base stays (the next run recomputes); fields changed only in Wavelog are already brought here
        let keys: Vec<String> = clash.iter().map(|x| x.0.clone()).collect();
        let msg = if crate::tr::pl() {
            format!("zmieniona w obu miejscach — {}", diff_text(&keys, &lf, rf, "tu", "Wavelog"))
        } else {
            format!("changed in both places — {}", diff_text(&keys, &lf, rf, "here", "Wavelog"))
        };
        let ex_both = ex("conflict_both", &[&desc(l), &diff_plain(&keys, &lf, rf, "/")]);
        set_conflict(tx, l, &msg, &conflict_json("fields", &clash, Some(rf)))?;
        rep.conflicts.add(ex_both);
        return Ok(());
    }
    // no clash: new base = Wavelog state; whatever changed only here goes out in a PATCH
    let mut merged = lf.clone();
    for k in &theirs {
        merged.insert(k.clone(), rf[k].clone());
    }
    let state = if rf.keys().all(|k| theirs.contains(k) || local_same(l, k, &merged[k], &rf[k])) { "synced" } else { "queued" };
    tx.execute(
        "UPDATE qso SET wavelog_snapshot = ?2, sync_state = ?3, sync_error = NULL, sync_conflict = NULL WHERE id = ?1",
        params![l.id, snap_json, state],
    )
    .map_err(e)?;
    if !theirs.is_empty() {
        rep.merged.add(ex("merged", &[&desc(l), &theirs.join(", ")]));
    }
    l.snapshot = Some(snap_json);
    l.state = state.into();
    Ok(())
}

fn insert_remote(tx: &Transaction, acc: i64, sid: i64, lid: i64, station_call: &str, r: &Value, rf: &Fields, rep: &mut Report) -> Result<(), String> {
    let rid = num(&r["id"]).unwrap_or(0);
    let Some(start) = iso_from_key(&rf["start"]) else {
        rep.errors.add(ex("bad_time", &[&rid, &rf["start"]]));
        return Ok(());
    };
    let (g, p, w, so, sig, info): (String, String, String, String, String, String) = tx
        .query_row("SELECT grid, my_pota_ref, my_wwff_ref, my_sota_ref, my_sig, my_sig_info FROM location WHERE id = ?1", [lid], |x| {
            Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?, x.get(4)?, x.get(5)?))
        })
        .map_err(e)?;
    // remaining Wavelog fields (zones, satellites, DOK, …) to adif_extra; freq_rx from Hz to MHz as in ADIF
    let mapped = ["id", "station_id", "qso_date", "freq", "call", "band", "gridsquare"];
    let mut extra = Map::new();
    if let Some(o) = r.as_object() {
        for (k, v) in o {
            if mapped.contains(&k.as_str()) || TEXT_FIELDS.contains(&k.as_str()) || v.is_null() || s(v).is_empty() {
                continue;
            }
            if k == "freq_rx" {
                let hz = hz_str(&s(v));
                if !hz.is_empty() {
                    extra.insert(k.clone(), json!(format!("{:.6}", hz.parse::<f64>().unwrap_or(0.0) / 1e6)));
                }
                continue;
            }
            extra.insert(k.clone(), json!(s(v)));
        }
    }
    let now = db::now_iso();
    let nz = |x: &str| text_or_null(x);
    tx.execute(
        "INSERT INTO qso (uuid, station_callsign, call, start_utc, freq_mhz, band, mode, submode, rst_sent, rst_rcvd, name, qth, grid,
                          pota_ref, wwff_ref, sota_ref, iota, sig, sig_info, comment, notes,
                          my_grid, my_pota_ref, my_wwff_ref, my_sota_ref, my_sig, my_sig_info, adif_extra,
                          wavelog_id, wavelog_account_id, wavelog_station_id, wavelog_snapshot, sync_state, source, source_ref,
                          created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21,
                 ?22, ?23, ?24, ?25, ?26, ?27, ?28, ?29, ?30, ?31, ?32, 'synced', 'wavelog', ?33, ?34, ?34)",
        params![
            uuid::Uuid::new_v4().to_string(), station_call, rf["call"], start,
            rf["freq_hz"].parse::<f64>().ok().map(|h| h / 1e6), nz(&rf["band"]), nz(&rf["mode"]), nz(&rf["submode"]),
            nz(&rf["rst_sent"]), nz(&rf["rst_rcvd"]), nz(&rf["name"]), nz(&rf["qth"]), nz(&rf["gridsquare"]),
            nz(&rf["pota_ref"]), nz(&rf["wwff_ref"]), nz(&rf["sota_ref"]), nz(&rf["iota"]), nz(&rf["sig"]), nz(&rf["sig_info"]),
            nz(&rf["comment"]), nz(&rf["notes"]),
            nz(&g), nz(&p), nz(&w), nz(&so), nz(&sig), nz(&info), Value::Object(extra).to_string(),
            rid, acc, sid, serde_json::to_string(rf).map_err(e)?, format!("{acc}:{rid}"), now
        ],
    )
    .map_err(|x| tr!("adding Wavelog QSO #{rid}: {x}", "dopisanie łączności Wavelog #{rid}: {x}"))?;
    let qid = tx.last_insert_rowid();
    for k in INTL_FIELDS {
        if let Some(a) = to_ascii(&rf[k]) {
            tx.execute(&format!("UPDATE qso SET {k}_ascii = ?2 WHERE id = ?1"), params![qid, a]).map_err(e)?;
        }
    }
    rep.inserted.add(format!("{} {} {} {} [{station_call}]", rf["start"], rf["call"], rf["band"], rf["mode"]));
    Ok(())
}

// ---------------------------------------------------------------- upload

fn api_body(l: &Local, lf: &Fields, only: Option<&HashSet<String>>) -> Map<String, Value> {
    let want = |k: &str| only.map_or(true, |o| o.contains(k));
    let mut m = Map::new();
    for (k, v) in lf {
        match k.as_str() {
            "start" if want("start") && v.len() == 19 => {
                let end = l.end.as_deref().map(time_key).filter(|x| x.len() == 19 && x.as_str() >= v.as_str()).unwrap_or_else(|| v.clone());
                m.insert("qso_date".into(), json!(&v[..10]));
                m.insert("time_on".into(), json!(&v[11..]));
                m.insert("qso_date_off".into(), json!(&end[..10]));
                m.insert("time_off".into(), json!(&end[11..]));
            }
            // integer hertz only: Wavelog reads "14.074" as 14 Hz, and 14.074 in a PATCH as 0
            "freq_hz" if want(k) && !v.is_empty() => {
                m.insert("freq".into(), json!(v.parse::<i64>().unwrap_or(0)));
            }
            "start" | "freq_hz" | "mode" | "submode" => {}
            _ if want(k) && (only.is_some() || !v.is_empty()) => {
                m.insert(k.clone(), json!(v));
            }
            _ => {}
        }
    }
    if want("mode") || want("submode") {
        m.insert("mode".into(), json!(lf["mode"]));
        if only.is_some() || !lf["submode"].is_empty() {
            m.insert("submode".into(), json!(lf["submode"]));
        }
    }
    m
}

fn check_stored(l: &Local, sent: &Fields, keys: &[String], rf: &Fields, rep: &mut Report) {
    let bad: Vec<String> = keys.iter().filter(|k| !sent[k.as_str()].is_empty() && sent.get(*k) != rf.get(*k)).cloned().collect();
    if !bad.is_empty() {
        rep.stored_differently.add(ex("stored_diff", &[&desc(l), &diff_plain(&bad, sent, rf, "→")]));
    }
}

fn find_remote(cl: &Client, sid: i64, l: &Local) -> Result<Option<Value>, String> {
    let lf = local_fields(l);
    let date = &lf["start"][..10];
    let call = lf["call"].replace('/', "%2F");
    let r = cl.request("GET", &format!("qso?station_id={sid}&callsign={call}&qso_since={date}&qso_until={date}&per_page=500"), None)?;
    if !r.ok() {
        return Ok(None);
    }
    let want = match_key(sid, &lf);
    Ok(r.body["data"].as_array().and_then(|a| {
        a.iter()
            .find(|x| {
                let k = match_key(sid, &remote_fields(x));
                match (&k, &want) {
                    (Some(a), Some(b)) => a.1 == b.1 && (a.2 - b.2).abs() <= 1 && a.3 == b.3 && a.4 == b.4,
                    _ => false,
                }
            })
            .cloned()
    }))
}

/// Locator → (latitude, longitude) like Wavelog's `qra2latlong` (application/libraries/Qra.php): padded to 10 characters
/// ("55AA00AA" / "MM00AA" / "55AA" / "MM") and the lower-left corner of the padded square. Bad locator — None.
fn wavelog_latlon(grid: &str) -> Option<(f64, f64)> {
    let g = grid.trim().to_uppercase();
    let pad = match g.len() {
        2 => "55AA00AA",
        4 => "MM00AA",
        6 => "55AA",
        8 => "MM",
        10 => "",
        _ => return None,
    };
    let full: Vec<u8> = format!("{g}{pad}").into_bytes();
    let ok = |i: usize, lo: u8, hi: u8| (lo..=hi).contains(&full[i]);
    if !(ok(0, b'A', b'R') && ok(1, b'A', b'R') && ok(2, b'0', b'9') && ok(3, b'0', b'9') && ok(4, b'A', b'X') && ok(5, b'A', b'X')
        && ok(6, b'0', b'9') && ok(7, b'0', b'9') && ok(8, b'A', b'X') && ok(9, b'A', b'X'))
    {
        return None;
    }
    let v = |i: usize, base: u8| (full[i] - base) as f64;
    let lon = v(0, b'A') * 20.0 + v(2, b'0') * 2.0 + v(4, b'A') / 12.0 + v(6, b'0') / 120.0 + v(8, b'A') / 2880.0 - 180.0;
    let lat = v(1, b'A') * 10.0 + v(3, b'0') + v(5, b'A') / 24.0 + v(7, b'0') / 240.0 + v(9, b'A') / 5760.0 - 90.0;
    Some((lat, lon))
}

/// Short-path distance in km like Wavelog's `calc_distance` (spherical law of cosines, miles × 1.609344, rounded to 0.1;
/// the same locator — 0). Either locator empty or bad — None (Wavelog does not compute it either).
pub fn wavelog_distance_km(my: &str, dx: &str) -> Option<f64> {
    let (a, b) = (wavelog_latlon(my)?, wavelog_latlon(dx)?);
    let r = f64::to_radians;
    let c = r(a.0).sin() * r(b.0).sin() + r(a.0).cos() * r(b.0).cos() * r(a.1 - b.1).cos();
    let miles = c.acos().to_degrees() * 60.0 * 1.1515;
    let km = miles * 1.609344;
    Some(if km.is_finite() { (km * 10.0).round() / 10.0 } else { 0.0 })
}

/// Body of a new QSO for Wavelog (POST qso): fields, station, power, operator, distance.
fn post_body(l: &Local, lf: &Fields, sid: i64) -> Map<String, Value> {
    let mut body = api_body(l, lf, None);
    body.insert("station_profile_id".into(), json!(sid));
    if let Some(p) = l.tx_pwr {
        body.insert("tx_pwr".into(), json!(p));
    }
    if !l.operator.trim().is_empty() {
        body.insert("operator".into(), json!(l.operator.trim().to_uppercase()));
    }
    // distance (km) — the JSON API does not compute it, while the ADIF import does; computed as in Wavelog. Only on
    // insert: PATCH does not change it, GET does not return it (not part of comparisons)
    if let Some(d) = wavelog_distance_km(&l.my_grid, l.t.get("grid").map(String::as_str).unwrap_or("")) {
        body.insert("distance".into(), json!(d));
    }
    body
}

fn push_post(c: &Connection, cl: &Client, acc: i64, l: &mut Local, sid: i64, rep: &mut Report) -> Result<(), String> {
    let lf = local_fields(l);
    let body = post_body(l, &lf, sid);
    let r = cl.request("POST", "qso", Some(&Value::Object(body)))?;
    if r.ok() {
        let d = &r.body["data"];
        let rid = num(&d["id"]).ok_or_else(|| tr!("{}: Wavelog accepted it but returned no id", "{}: Wavelog przyjął, ale nie podał numeru", desc(l)))?;
        let rf = remote_fields(d);
        save_link(c, l, acc, rid, sid, &rf, "synced")?;
        let keys: Vec<String> = lf.keys().cloned().collect();
        check_stored(l, &lf, &keys, &rf, rep);
        rep.posted.add(desc(l));
        return Ok(());
    }
    if r.status == 400 {
        if let Some(found) = find_remote(cl, sid, l)? {
            let rid = num(&found["id"]).unwrap_or(0);
            save_link(c, l, acc, rid, sid, &remote_fields(&found), "synced")?;
            rep.post_dup_linked.add(format!("{} → Wavelog #{rid}", desc(l)));
            return Ok(());
        }
    }
    let msg = r.error_text();
    set_state(c, l, "error", Some(&msg))?;
    rep.errors.add(format!("{}: {msg}", desc(l)));
    Ok(())
}

fn push_patch(c: &Connection, cl: &Client, l: &mut Local, rep: &mut Report) -> Result<(), String> {
    let lf = local_fields(l);
    let snap = snap_of(l);
    let diff: HashSet<String> = lf.keys().filter(|k| local_differs(l, k, &lf, &snap)).cloned().collect();
    if diff.is_empty() {
        return set_state(c, l, "synced", None);
    }
    let body = api_body(l, &lf, Some(&diff));
    let id = l.wl_id.unwrap_or(0);
    let r = cl.request("PATCH", &format!("qso/{id}"), Some(&Value::Object(body)))?;
    if r.ok() {
        let rf = remote_fields(&r.body["data"]);
        let sid = l.wl_station.unwrap_or(0);
        let acc = l.wl_acc.unwrap_or(0);
        save_link(c, l, acc, id, sid, &rf, "synced")?;
        if !l.force.is_empty() {
            // realignment sent — the marker is no longer needed
            c.execute("UPDATE qso SET wavelog_force = NULL WHERE id = ?1", [l.id]).map_err(e)?;
            l.force.clear();
        }
        let mut keys: Vec<String> = diff.into_iter().collect();
        keys.sort();
        check_stored(l, &lf, &keys, &rf, rep);
        rep.patched.add(format!("{}: {}", desc(l), keys.join(", ")));
    } else if r.status == 404 {
        let msg = tr!("changed here, but deleted in Wavelog", "zmieniona tutaj, a w Wavelogu usunięta");
        set_conflict(c, l, &msg, &conflict_json("deleted_remote", &[], None))?;
        rep.conflicts.add(ex("changed_here_deleted_remote", &[&desc(l)]));
    } else {
        let msg = r.error_text();
        set_state(c, l, "error", Some(&msg))?;
        rep.errors.add(format!("{}: {msg}", desc(l)));
    }
    Ok(())
}

fn push_delete(c: &Connection, cl: &Client, l: &mut Local, rep: &mut Report) -> Result<(), String> {
    let r = cl.request("DELETE", &format!("qso/{}", l.wl_id.unwrap_or(0)), None)?;
    if r.ok() || r.status == 404 {
        set_state(c, l, "synced", None)?;
        rep.deleted_remote.add(desc(l));
    } else {
        let msg = r.error_text();
        set_state(c, l, "error", Some(&msg))?;
        rep.errors.add(format!("{}: {msg}", desc(l)));
    }
    Ok(())
}

// ---------------------------------------------------------------- run

/// Progress of a run for the window: stage ("stations", "download", "reconcile", "push") and counter (done, total).
pub type Progress<'a> = &'a dyn Fn(&str, usize, usize);

pub fn sync(conn: &mut Connection, acc_id: i64, dry_run: bool, progress: Progress) -> Result<Report, String> {
    let t0 = std::time::Instant::now();
    let acc = list_accounts(conn)?.into_iter().find(|a| a.id == acc_id).ok_or_else(|| tr!("no account {acc_id}", "nie ma konta {acc_id}"))?;
    let token = acc.token()?;
    let cl = Client::new(&acc.base_url, &token);
    let mut rep = Report { dry_run, mode: "sync".into(), ..Default::default() };

    eprintln!("account \"{}\" ({}): stations", acc.name, acc.base_url);
    progress("stations", 0, 0);
    if !dry_run {
        create_pending_stations(conn, &acc, &cl, &mut rep)?;
    }
    let acc = list_accounts(conn)?.into_iter().find(|a| a.id == acc_id).ok_or_else(|| tr!("no account {acc_id}", "nie ma konta {acc_id}"))?;
    let r = cl.request("GET", "station", None)?;
    if !r.ok() {
        return Err(tr!("station list: {}", "lista stacji: {}", r.error_text()));
    }
    let all_stations: Vec<Value> = r.body["data"].as_array().cloned().unwrap_or_default();
    if all_stations.is_empty() {
        return Err(tr!("the account has no station in Wavelog", "konto nie ma w Wavelogu żadnej stacji"));
    }
    // station deleted in Wavelog — the location is unlinked with a note and no longer sends to it
    if !dry_run {
        let ids: HashSet<i64> = all_stations.iter().filter_map(|x| num(&x["id"])).collect();
        let linked: Vec<(i64, i64, String)> = {
            let mut st = conn
                .prepare(
                    "SELECT l.id, l.wavelog_station_id, l.name FROM location l JOIN location_account la ON la.location_id = l.id
                     WHERE la.account_id = ?1 AND l.wavelog_station_id IS NOT NULL",
                )
                .map_err(e)?;
            let v = st.query_map([acc.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(e)?.collect::<Result<_, _>>().map_err(e)?;
            v
        };
        for (lid, sid, name) in linked.into_iter().filter(|x| !ids.contains(&x.1)) {
            // several tokens for this station: this one does not see it (e.g. a member left the club) — only this token is
            // unlinked; the last one — the station is unlinked from the location
            conn.execute("DELETE FROM location_account WHERE location_id = ?1 AND account_id = ?2", params![lid, acc.id]).map_err(e)?;
            let others: Option<i64> = conn
                .query_row(
                    "SELECT la.account_id FROM location_account la JOIN account a ON a.id = la.account_id
                     WHERE la.location_id = ?1 AND a.removed_at IS NULL ORDER BY la.account_id LIMIT 1",
                    [lid],
                    |r| r.get(0),
                )
                .optional()
                .map_err(e)?;
            if let Some(other) = others {
                conn.execute("UPDATE location SET account_id = ?2 WHERE id = ?1 AND account_id = ?3", params![lid, other, acc.id]).map_err(e)?;
                rep.stations_notes.add(ex("token_unlinked", &[&name, &acc.name, &sid]));
                eprintln!("location \"{name}\" ({lid}): token \"{}\" does not see station #{sid} — unlinked", acc.name);
                continue;
            }
            conn.execute(
                "UPDATE location SET wavelog_station_id = NULL, wavelog_patch = 0, wavelog_note = ?2, updated_at = ?3 WHERE id = ?1",
                params![lid, tr!("station #{sid} deleted in Wavelog", "stacja #{sid} usunięta w Wavelogu"), db::now_iso()],
            )
            .map_err(e)?;
            rep.stations_notes.add(ex("station_gone", &[&name, &sid]));
            eprintln!("location \"{name}\" ({lid}): station #{sid} no longer in Wavelog — unlinked");
        }
    }
    let (stations, skipped) = select_stations(conn, &acc, &all_stations)?;
    for st in &skipped {
        let si = station_info(st);
        rep.stations_skipped.add(format!("„{}” #{} ({} {})", si.name, si.sid, si.call, si.grid));
    }
    let station_ids: Vec<i64> = stations.iter().filter_map(|x| num(&x["id"])).collect();
    if station_ids.is_empty() {
        return Err(tr!(
            "none of the account's {} stations is selected — ⚙ → Wavelog → \"Stations…\" at the account (club token: by default only stations matching the logger's locations)",
            "żadna z {} stacji konta nie jest wybrana — ⚙ → Wavelog → „Stacje…” przy koncie (token klubowy: domyślnie tylko stacje odpowiadające lokalizacjom loggera)",
            all_stations.len()
        ));
    }
    let skipped_ids: HashSet<i64> = skipped.iter().filter_map(|x| num(&x["id"])).collect();
    let station_call: HashMap<i64, String> = stations.iter().filter_map(|x| Some((num(&x["id"])?, s(&x["callsign"]).to_uppercase()))).collect();
    eprintln!("QSOs ({} stations)", station_ids.len());
    progress("download", 0, 0);
    let remote = cl.all_qsos(&station_ids, &|n, total| progress("download", n, total))?;
    rep.remote_total = remote.len();

    // IMMEDIATE: write lock from the start — a write from the window waits (busy_timeout) instead of invalidating the
    // transaction
    progress("reconcile", 0, remote.len());
    let t_tx = std::time::Instant::now();
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(e)?;
    let st_loc = link_stations(&tx, acc_id, &stations, &mut rep)?;
    let mut loc_station: HashMap<LocKey, i64> = HashMap::new();
    let mut sids: Vec<&i64> = st_loc.keys().collect();
    sids.sort();
    for sid in sids {
        loc_station.entry(loc_key_of(&tx, st_loc[sid])?).or_insert(*sid);
    }

    let mut locals = load_locals(&tx)?;
    let routes = station_routes(&tx, &acc)?;
    // other accounts on this server (including removed ones): the Wavelog QSO id is shared by the server — a QSO linked by
    // another token (e.g. a second club token) is the same one, not a new one to add (schema 12)
    let server_accs: HashSet<i64> = {
        let mut st = tx.prepare("SELECT id FROM account WHERE base_url = ?1 AND id <> ?2").map_err(e)?;
        let v = st.query_map(params![acc.base_url, acc_id], |r| r.get(0)).map_err(e)?.collect::<Result<_, _>>().map_err(e)?;
        v
    };
    // only for reconciling changes; deletion in Wavelog is decided by the account that linked the QSO (a club member's
    // token does not see other people's QSOs)
    let mut shared: HashMap<i64, usize> = HashMap::new();
    let mut by_wl: HashMap<i64, usize> = HashMap::new();
    let mut cand: HashMap<MatchKey, Vec<usize>> = HashMap::new();
    let mut local_sid: Vec<(usize, i64)> = Vec::new();
    let acc_calls: HashSet<String> = station_call.values().cloned().collect();
    let mut no_station: BTreeMap<String, usize> = BTreeMap::new();
    let mut ambiguous: Vec<(usize, LocKey)> = Vec::new();
    for (i, l) in locals.iter().enumerate() {
        match (l.wl_acc, l.wl_id) {
            // linked to a skipped station — outside this run (not "deleted in Wavelog")
            (Some(a), Some(_)) if a == acc_id && l.wl_station.is_some_and(|s| skipped_ids.contains(&s)) => {}
            (Some(a), Some(id)) if a == acc_id => {
                by_wl.insert(id, i);
            }
            (Some(a), Some(id)) if server_accs.contains(&a) => {
                shared.insert(id, i);
            }
            (_, None) if !l.deleted => {
                let lk = local_loc_key(l);
                let sids = match loc_station.get(&lk) {
                    Some(&sid) => vec![sid],
                    None => prefix_stations(&lk, &loc_station),
                };
                for &sid in &sids {
                    if let Some(k) = match_key(sid, &local_fields(l)) {
                        cand.entry(k).or_default().push(i);
                    }
                }
                match sids.len() {
                    1 => local_sid.push((i, sids[0])),
                    0 if acc_calls.contains(&lk.0) => *no_station.entry(no_station_label(&lk)).or_default() += 1,
                    0 => {}
                    // several possible stations: matched below; unmatched — "no station" (no guessing where to send)
                    _ => ambiguous.push((i, lk)),
                }
            }
            _ => {}
        }
    }

    let mut claimed: HashSet<usize> = HashSet::new();
    let mut seen: HashSet<i64> = HashSet::new();
    for r in &remote {
        let Some(rid) = num(&r["id"]) else { continue };
        let sid = num(&r["station_id"]).unwrap_or(0);
        seen.insert(rid);
        let rf = remote_fields(r);
        if let Some(&i) = by_wl.get(&rid).or_else(|| shared.get(&rid)) {
            reconcile_linked(&tx, &mut locals[i], &rf, &mut rep)?;
            continue;
        }
        // the closest to the second among free ones within minute ±1 — QLog has pairs in the same minute (FT8), a greedy
        // "first free" matched them crosswise
        let rsec = secs(&rf["start"]);
        let found = match_key(sid, &rf).and_then(|k| {
            let mut best: Option<(i64, usize)> = None;
            for dm in [-1i64, 0, 1] {
                let kk = (k.0, k.1.clone(), k.2 + dm, k.3.clone(), k.4.clone());
                for &i in cand.get(&kk).map(|v| v.as_slice()).unwrap_or(&[]) {
                    if claimed.contains(&i) {
                        continue;
                    }
                    let d = match (secs(&time_key(&locals[i].start)), rsec) {
                        (Some(a), Some(b)) => (a - b).abs(),
                        _ => 3600,
                    };
                    if best.map_or(true, |b| d < b.0) {
                        best = Some((d, i));
                    }
                }
            }
            best.map(|b| b.1)
        });
        if let Some(i) = found {
            claimed.insert(i);
            let l = &mut locals[i];
            let lf = local_fields(l);
            let diffs: Vec<String> = lf.keys().filter(|k| local_differs(l, k, &lf, &rf)).cloned().collect();
            for k in &diffs {
                *rep.link_diffs.entry(k.clone()).or_default() += 1;
            }
            if !diffs.is_empty() {
                rep.link_diff_ex.add(ex("link_diff", &[&desc(l), &diff_plain(&diffs, &lf, &rf, "/")]));
                rep.link_diff_all.push(json!({
                    "qso": desc(l), "source": l.source, "wavelog_id": rid,
                    "diffs": diffs.iter().map(|k| (k.clone(), json!([lf.get(k), rf.get(k)]))).collect::<Map<String, Value>>(),
                }));
            }
            let state = if l.state == "queued" { "queued" } else { "synced" };
            save_link(&tx, l, acc_id, rid, sid, &rf, state)?;
            rep.linked_now.add(desc(l));
            continue;
        }
        match st_loc.get(&sid) {
            Some(&lid) => insert_remote(&tx, acc_id, sid, lid, station_call.get(&sid).map(String::as_str).unwrap_or(""), r, &rf, &mut rep)?,
            None => rep.foreign_station.add(ex("foreign", &[&rid, &sid])),
        }
    }

    for (i, lk) in &ambiguous {
        if !claimed.contains(i) {
            *no_station.entry(no_station_label(lk)).or_default() += 1;
        }
    }
    for (k, n) in &no_station {
        rep.no_station.add(format!("{k}: {n}"));
    }
    rep.no_station_total = no_station.values().sum();

    // linked ones that Wavelog no longer has
    let station_set: HashSet<i64> = station_ids.iter().copied().collect();
    let now = db::now_iso();
    for &i in by_wl.values() {
        let l = &mut locals[i];
        if seen.contains(&l.wl_id.unwrap_or(0)) {
            continue;
        }
        if l.deleted && l.state == "synced" {
            // deletion already confirmed by Wavelog — nothing to report, also when the station is gone (a QSO on a station
            // deleted later used to count as "on stations outside the account")
        } else if !station_set.contains(&l.wl_station.unwrap_or(-1)) {
            // the account does not see the station — a pending deletion also lands here (it cannot be confirmed)
            rep.foreign_station.add(desc(l));
        } else if l.deleted {
            set_state(&tx, l, "synced", None)?;
        } else if l.state == "synced" {
            tx.execute("UPDATE qso SET deleted_at = ?2, updated_at = ?2 WHERE id = ?1", params![l.id, now]).map_err(e)?;
            l.deleted = true;
            rep.remote_deleted.add(desc(l));
        } else {
            let msg = tr!("deleted in Wavelog, but changed here", "usunięta w Wavelogu, a zmieniona tutaj");
            set_conflict(&tx, l, &msg, &conflict_json("deleted_remote", &[], None))?;
            rep.conflicts.add(ex("deleted_remote_changed_here", &[&desc(l)]));
        }
    }

    // unlinked local QSOs on the account's stations: to send, to decide (state saved — list in the window) or switched off
    let mut posts: Vec<(usize, i64)> = Vec::new();
    for &(i, sid) in &local_sid {
        if claimed.contains(&i) {
            continue;
        }
        // a station with several tokens: another operator's QSO is sent (and judged) by their token
        if route(&routes, sid, &locals[i].operator).is_some_and(|a| a != acc_id) {
            continue;
        }
        let l = &mut locals[i];
        let (state, source) = (l.state.clone(), l.source.clone());
        match (state.as_str(), source.as_str()) {
            ("send" | "error", _) => posts.push((i, sid)),
            ("local", s) if db::sendable_source(s) => posts.push((i, sid)),
            ("off", _) => rep.not_sent_off += 1,
            ("synced" | "queued" | "conflict" | "missing", _) => {
                rep.sent_but_missing.add(desc(l));
                if l.state != "missing" {
                    let msg = tr!("marked as sent, but missing in Wavelog", "oznaczona jako wysłana, a w Wavelogu jej nie ma");
                    tx.execute("UPDATE qso SET sync_state = 'missing', sync_error = ?2 WHERE id = ?1", params![l.id, msg]).map_err(e)?;
                    l.state = "missing".into();
                }
            }
            _ => {
                rep.never_sent_imported.add(desc(l));
                if l.state != "hold" {
                    tx.execute("UPDATE qso SET sync_state = 'hold', sync_error = NULL WHERE id = ?1", [l.id]).map_err(e)?;
                    l.state = "hold".into();
                }
            }
        }
    }
    posts.sort_by(|a, b| locals[a.0].start.cmp(&locals[b.0].start));
    // changes and deletions of linked ones; earlier failures ("error") — again
    let mine = |l: &Local| {
        l.wl_acc == Some(acc_id) && l.wl_id.is_some() && matches!(l.state.as_str(), "queued" | "error")
            && !l.wl_station.is_some_and(|s| skipped_ids.contains(&s))
    };
    let patches: Vec<usize> = (0..locals.len()).filter(|&i| mine(&locals[i]) && !locals[i].deleted).collect();
    let deletes: Vec<usize> = (0..locals.len()).filter(|&i| mine(&locals[i]) && locals[i].deleted).collect();
    rep.plan_post = posts.len();
    rep.plan_patch = patches.len();
    rep.plan_delete = deletes.len();

    eprintln!("reconciliation in the transaction: {:.2} s", t_tx.elapsed().as_secs_f64());
    if dry_run {
        tx.rollback().map_err(e)?;
        rep.seconds = t0.elapsed().as_secs_f64();
        return Ok(rep);
    }
    tx.commit().map_err(e)?;

    // upload — each QSO saved separately; a connection error stops it (the rest waits for next time);
    // a QSO changed in the window after reconciliation — skipped in this run
    let n = posts.len() + patches.len() + deletes.len();
    if n > 0 {
        eprintln!("upload: {} new, {} changes, {} deletions", posts.len(), patches.len(), deletes.len());
    }
    let mut done = 0;
    let res: Result<(), String> = (|| {
        for (i, sid) in posts {
            progress("push", done, n);
            done += 1;
            if unchanged_since_start(conn, &locals[i])? {
                push_post(conn, &cl, acc_id, &mut locals[i], sid, &mut rep)?;
            }
        }
        for i in patches {
            progress("push", done, n);
            done += 1;
            if unchanged_since_start(conn, &locals[i])? {
                push_patch(conn, &cl, &mut locals[i], &mut rep)?;
            }
        }
        for i in deletes {
            progress("push", done, n);
            done += 1;
            if unchanged_since_start(conn, &locals[i])? {
                push_delete(conn, &cl, &mut locals[i], &mut rep)?;
            }
        }
        Ok(())
    })();
    if let Err(x) = res {
        rep.errors.add(ex("push_interrupted", &[&x]));
    }
    rep.seconds = t0.elapsed().as_secs_f64();
    let summary = json!({
        "remote_total": rep.remote_total, "inserted": rep.inserted.n, "remote_edits": rep.remote_edits.n,
        "remote_deleted": rep.remote_deleted.n, "posted": rep.posted.n + rep.post_dup_linked.n, "patched": rep.patched.n,
        "deleted_remote": rep.deleted_remote.n, "errors": rep.errors.n, "pending": count_pending(conn)?,
    });
    conn.execute("UPDATE account SET last_sync = ?2, last_result = ?3 WHERE id = ?1", params![acc_id, db::now_iso(), summary.to_string()])
        .map_err(e)?;
    Ok(rep)
}

// ---------------------------------------------------------------- upload only (after a save in the window)

/// Account stations ↔ locations from the last full sync (without asking Wavelog).
fn account_loc_station(conn: &Connection, acc_id: i64) -> Result<HashMap<LocKey, i64>, String> {
    let mut st = conn
        .prepare(
            "SELECT l.id, l.wavelog_station_id FROM location l JOIN location_account la ON la.location_id = l.id
             WHERE la.account_id = ?1 AND l.wavelog_station_id IS NOT NULL ORDER BY l.wavelog_station_id, l.id",
        )
        .map_err(e)?;
    let pairs: Vec<(i64, i64)> = st.query_map([acc_id], |r| Ok((r.get(0)?, r.get(1)?))).map_err(e)?.collect::<Result<_, _>>().map_err(e)?;
    let mut map = HashMap::new();
    for (lid, sid) in pairs {
        map.entry(loc_key_of(conn, lid)?).or_insert(sid);
    }
    Ok(map)
}

/// Stations with several tokens (schema 12): station id → (account, account operator, whether the location's main
/// account). Only tokens of the same owner on the same server as `acc` (station ids belong to the owner), no removed ones.
fn station_routes(conn: &Connection, acc: &Account) -> Result<HashMap<i64, Vec<(i64, String, bool)>>, String> {
    let mut st = conn
        .prepare(
            "SELECT l.wavelog_station_id, a.id, upper(coalesce(nullif(trim(a.operator), ''), a.owner)), l.account_id IS a.id
             FROM location l JOIN location_account la ON la.location_id = l.id JOIN account a ON a.id = la.account_id
             WHERE a.removed_at IS NULL AND l.wavelog_station_id IS NOT NULL AND a.base_url = ?1 AND a.user_id IS ?2",
        )
        .map_err(e)?;
    let rows: Vec<(i64, i64, String, bool)> =
        st.query_map(params![acc.base_url, acc.user_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).map_err(e)?.collect::<Result<_, _>>().map_err(e)?;
    let mut map: HashMap<i64, Vec<(i64, String, bool)>> = HashMap::new();
    for (sid, a, op, primary) in rows {
        let v = map.entry(sid).or_default();
        if !v.iter().any(|x| x.0 == a) {
            v.push((a, op, primary));
        }
    }
    Ok(map)
}

/// Which token sends a new QSO to the station: its operator's token (a club member — Wavelog enters their callsign
/// anyway), otherwise the location's main account (usually the officer — keeps the operator from the program), otherwise
/// the first one. None — station without links (then the old rule decides: the account that sees it).
fn route(routes: &HashMap<i64, Vec<(i64, String, bool)>>, sid: i64, operator: &str) -> Option<i64> {
    let v = routes.get(&sid)?;
    let op = operator.trim().to_uppercase();
    if !op.is_empty() {
        if let Some(x) = v.iter().find(|x| x.1 == op) {
            return Some(x.0);
        }
    }
    v.iter().find(|x| x.2).or_else(|| v.iter().min_by_key(|x| x.0)).map(|x| x.0)
}

/// Upload only: new, changed and deleted QSOs of the account — without downloading the whole log (that is `sync`).
/// Requires a first full sync (locations linked to stations). Before sending a change it reads that one QSO from
/// Wavelog: changed there — three-way merge as in `sync` (a conflict instead of overwriting), deleted there — a conflict.
/// No connection: no state changes, `interrupted` — the window retries later.
/// Does not set "hold" / "missing" (that needs a full comparison with Wavelog).
pub fn push(conn: &mut Connection, acc_id: i64, progress: Progress) -> Result<Report, String> {
    let t0 = std::time::Instant::now();
    let acc = list_accounts(conn)?.into_iter().find(|a| a.id == acc_id).ok_or_else(|| tr!("no account {acc_id}", "nie ma konta {acc_id}"))?;
    let mut rep = Report { mode: "push".into(), ..Default::default() };
    // new locations from the window: Wavelog station right after the save (no network — on the next run)
    if has_pending_stations(conn, acc_id)? {
        let token = acc.token()?;
        create_pending_stations(conn, &acc, &Client::new(&acc.base_url, &token), &mut rep)?;
    }
    let acc = list_accounts(conn)?.into_iter().find(|a| a.id == acc_id).ok_or_else(|| tr!("no account {acc_id}", "nie ma konta {acc_id}"))?;
    if acc.last_sync.is_none() {
        return Ok(rep); // no first sync yet — unknown which location is which station
    }
    let mut loc_station = account_loc_station(conn, acc_id)?;
    // explicit station selection: unselected ones get no upload (a club token's default follows the location links)
    let chosen = acc.chosen();
    if let Some(c) = &chosen {
        loc_station.retain(|_, sid| c.contains(sid));
    }
    let off_station = |l: &Local| matches!((&chosen, l.wl_station), (Some(c), Some(s)) if !c.contains(&s));
    let routes = station_routes(conn, &acc)?;
    let mut locals = load_locals(conn)?;
    let mut posts: Vec<(usize, i64)> = Vec::new();
    let mut patches: Vec<usize> = Vec::new();
    let mut deletes: Vec<usize> = Vec::new();
    for (i, l) in locals.iter().enumerate() {
        let mine = l.wl_acc == Some(acc_id) && l.wl_id.is_some() && !off_station(l);
        let pending = matches!(l.state.as_str(), "queued" | "error");
        if mine && pending {
            if l.deleted { deletes.push(i) } else { patches.push(i) }
            continue;
        }
        if l.wl_id.is_some() || l.deleted || !(matches!(l.state.as_str(), "send" | "error") || (l.state == "local" && db::sendable_source(&l.source))) {
            continue;
        }
        let lk = local_loc_key(l);
        let sids = match loc_station.get(&lk) {
            Some(&sid) => vec![sid],
            None => prefix_stations(&lk, &loc_station),
        };
        if sids.len() == 1 && !route(&routes, sids[0], &l.operator).is_some_and(|a| a != acc_id) {
            posts.push((i, sids[0]));
        }
    }
    posts.sort_by(|a, b| locals[a.0].start.cmp(&locals[b.0].start));
    rep.plan_post = posts.len();
    rep.plan_patch = patches.len();
    rep.plan_delete = deletes.len();
    let n = posts.len() + patches.len() + deletes.len();
    if n == 0 {
        rep.seconds = t0.elapsed().as_secs_f64();
        return Ok(rep); // nothing to send — no error even without network
    }
    let token = acc.token()?;
    let cl = Client::new(&acc.base_url, &token);
    eprintln!("account \"{}\": upload only — {} new, {} changes, {} deletions", acc.name, posts.len(), patches.len(), deletes.len());
    let mut touched: Vec<usize> = Vec::new();
    let mut done = 0;
    let res: Result<(), String> = (|| {
        for &(i, sid) in &posts {
            progress("push", done, n);
            done += 1;
            if unchanged_since_start(conn, &locals[i])? {
                touched.push(i);
                push_post(conn, &cl, acc_id, &mut locals[i], sid, &mut rep)?;
            }
        }
        for &i in &patches {
            progress("push", done, n);
            done += 1;
            if !unchanged_since_start(conn, &locals[i])? {
                continue;
            }
            touched.push(i);
            let id = locals[i].wl_id.unwrap_or(0);
            let r = cl.request("GET", &format!("qso/{id}"), None)?;
            if r.status == 404 {
                let l = &mut locals[i];
                let msg = tr!("changed here, but deleted in Wavelog", "zmieniona tutaj, a w Wavelogu usunięta");
                set_conflict(conn, l, &msg, &conflict_json("deleted_remote", &[], None))?;
                rep.conflicts.add(ex("changed_here_deleted_remote", &[&desc(l)]));
                continue;
            }
            if !r.ok() {
                let msg = r.error_text();
                set_state(conn, &mut locals[i], "error", Some(&msg))?;
                rep.errors.add(format!("{}: {msg}", desc(&locals[i])));
                continue;
            }
            let rf = remote_fields(&r.body["data"]);
            if snap_of(&locals[i]) != rf {
                // also changed in Wavelog since the last sync — merge or conflict, as in a full run
                let before = rep.merged.n;
                let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(e)?;
                reconcile_linked(&tx, &mut locals[i], &rf, &mut rep)?;
                tx.commit().map_err(e)?;
                rep.fields_changed |= rep.merged.n > before;
            }
            if matches!(locals[i].state.as_str(), "queued" | "error") {
                push_patch(conn, &cl, &mut locals[i], &mut rep)?;
            }
        }
        for &i in &deletes {
            progress("push", done, n);
            done += 1;
            if unchanged_since_start(conn, &locals[i])? {
                touched.push(i);
                push_delete(conn, &cl, &mut locals[i], &mut rep)?;
            }
        }
        Ok(())
    })();
    if let Err(x) = res {
        rep.interrupted = true;
        rep.errors.add(ex("push_interrupted", &[&x]));
    }
    for i in touched {
        let (st, src): (String, String) = conn
            .query_row("SELECT sync_state, source FROM qso WHERE id = ?1", [locals[i].id], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(e)?;
        rep.states.push((locals[i].uuid.clone(), db::ui_sync_state(&st, &src, true).to_string()));
    }
    rep.seconds = t0.elapsed().as_secs_f64();
    Ok(rep)
}

// ---------------------------------------------------------------- decisions

/// QSOs to decide (conflicts, "sent according to QLog" but missing in Wavelog, never sent from an import) and errors.
pub fn count_pending(conn: &Connection) -> Result<i64, String> {
    conn.query_row(
        "SELECT count(*) FROM qso WHERE deleted_at IS NULL AND sync_state IN ('conflict', 'missing', 'hold', 'error')",
        [],
        |r| r.get(0),
    )
    .map_err(e)
}

#[derive(serde::Serialize)]
pub struct Pending {
    pub uuid: String,
    pub state: String,
    pub start: String,
    pub call: String,
    pub band: String,
    pub mode: String,
    pub station: String,
    pub source: String,
    pub error: Option<String>,
    pub conflict: Option<Value>,
    /// linked to a QSO in Wavelog (a change / deletion error — "do not send" is not possible)
    pub linked: bool,
}

pub fn list_pending(conn: &Connection) -> Result<Vec<Pending>, String> {
    let mut st = conn
        .prepare(
            "SELECT uuid, sync_state, start_utc, call, coalesce(band,''), coalesce(nullif(submode,''), mode, ''), station_callsign, source,
                    sync_error, sync_conflict, wavelog_id IS NOT NULL
             FROM qso WHERE deleted_at IS NULL AND sync_state IN ('conflict', 'missing', 'hold', 'error')
             ORDER BY CASE sync_state WHEN 'conflict' THEN 0 WHEN 'error' THEN 1 WHEN 'missing' THEN 2 ELSE 3 END, start_utc DESC",
        )
        .map_err(e)?;
    let rows = st
        .query_map([], |r| {
            Ok(Pending {
                uuid: r.get(0)?, state: r.get(1)?, start: r.get(2)?, call: r.get(3)?, band: r.get(4)?, mode: r.get(5)?,
                station: r.get(6)?, source: r.get(7)?, error: r.get(8)?,
                conflict: r.get::<_, Option<String>>(9)?.and_then(|x| serde_json::from_str(&x).ok()),
                linked: r.get(10)?,
            })
        })
        .map_err(e)?;
    rows.collect::<Result<_, _>>().map_err(e)
}

/// Decision for the selected QSOs — all or none (a QSO in a state other than the decision requires = error):
///   send        — send (missing / hold / off / error without a link; also from an import)
///   off         — do not send (missing / hold / local / send / error without a link)
///   keep_mine   — field conflict: the version from here stays and goes to Wavelog
///   take_remote — field conflict: the Wavelog version
///   send_again  — deleted in Wavelog, but changed here: send as new
///   delete_here — deleted in Wavelog, but changed here: delete here too
/// Every decision bumps `sync_version` (a run in progress will not overwrite it).
pub fn resolve(conn: &mut Connection, uuids: &[String], action: &str) -> Result<usize, String> {
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(e)?;
    let now = db::now_iso();
    for u in uuids {
        let row: Option<(i64, String, Option<i64>, Option<String>)> = tx
            .query_row(
                "SELECT id, sync_state, wavelog_id, sync_conflict FROM qso WHERE uuid = ?1 AND deleted_at IS NULL",
                [u],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()
            .map_err(e)?;
        let Some((id, state, wl_id, cj)) = row else { return Err(tr!("no QSO {u} (or it is deleted)", "nie ma łączności {u} (albo jest usunięta)")) };
        let cj: Value = cj.as_deref().and_then(|x| serde_json::from_str(x).ok()).unwrap_or(Value::Null);
        let kind = cj["kind"].as_str().unwrap_or("");
        let bad = || {
            let k = if kind.is_empty() { String::new() } else { format!(" ({kind})") };
            tr!(
                "QSO {u}: decision \"{action}\" does not match state \"{state}\"{k}",
                "łączność {u}: decyzja „{action}” nie pasuje do stanu „{state}”{k}"
            )
        };
        let set = |st: &str| -> Result<(), String> {
            tx.execute(
                "UPDATE qso SET sync_state = ?2, sync_error = NULL, sync_conflict = NULL, sync_version = sync_version + 1, updated_at = ?3 WHERE id = ?1",
                params![id, st, now],
            )
            .map(|_| ())
            .map_err(e)
        };
        match action {
            "send" if wl_id.is_none() && matches!(state.as_str(), "missing" | "hold" | "off" | "error" | "local") => set("send")?,
            "off" if wl_id.is_none() && matches!(state.as_str(), "missing" | "hold" | "local" | "send" | "error") => set("off")?,
            "keep_mine" | "take_remote" if state == "conflict" && kind == "fields" => {
                let remote: Fields = serde_json::from_value(cj["remote"].clone()).map_err(|x| tr!("QSO {u}: conflict record: {x}", "łączność {u}: zapis konfliktu: {x}"))?;
                if action == "take_remote" {
                    let keys: Vec<String> = cj["fields"].as_array().into_iter().flatten().filter_map(|f| f["field"].as_str().map(String::from)).collect();
                    for k in keys.iter().filter(|k| remote.contains_key(*k)) {
                        if let Some((col, val)) = column_value(k, &remote[k])? {
                            tx.execute(&format!("UPDATE qso SET {col} = ?2 WHERE id = ?1"), params![id, val]).map_err(e)?;
                        }
                        if INTL_FIELDS.contains(&k.as_str()) {
                            tx.execute(&format!("UPDATE qso SET {k}_ascii = ?2 WHERE id = ?1"), params![id, to_ascii(&remote[k])]).map_err(e)?;
                        }
                    }
                }
                // new base = the Wavelog state at the time of the conflict; differences (my fields) go out in a PATCH, and
                // if Wavelog changed again since then — the next run merges or reports again
                tx.execute("UPDATE qso SET wavelog_snapshot = ?2 WHERE id = ?1", params![id, serde_json::to_string(&remote).map_err(e)?]).map_err(e)?;
                set("queued")?;
            }
            "send_again" if state == "conflict" && kind == "deleted_remote" => {
                tx.execute(
                    "UPDATE qso SET wavelog_id = NULL, wavelog_account_id = NULL, wavelog_station_id = NULL, wavelog_snapshot = NULL WHERE id = ?1",
                    [id],
                )
                .map_err(e)?;
                set("send")?;
            }
            "delete_here" if state == "conflict" && kind == "deleted_remote" => {
                tx.execute("UPDATE qso SET deleted_at = ?2 WHERE id = ?1", params![id, now]).map_err(e)?;
                set("synced")?;
            }
            "send" | "off" | "keep_mine" | "take_remote" | "send_again" | "delete_here" => return Err(bad()),
            _ => return Err(tr!("unknown decision: {action}", "nieznana decyzja: {action}")),
        }
    }
    tx.commit().map_err(e)?;
    Ok(uuids.len())
}

#[cfg(test)]
mod tests {
    #[test]
    fn distance_like_wavelog() {
        use super::wavelog_distance_km as d;
        // reference: calc_distance(qra2latlong(…), "K") from Wavelog (dev, PHP 8.5 in a container)
        for (a, b, km) in [("KO11BB44", "JN99LQ", 271.3), ("KO11BB", "FN31", 6865.7), ("KO11BB", "KO11BB", 0.0), ("KO11", "PM95", 8513.5),
                           ("KO01XH", "KN19EV", 160.2), ("KO11BB44", "JO90US", 172.1), ("KO11BB", "RF80", 17683.5), ("JN99LQ", "KO11BB44", 271.3)] {
            assert_eq!(d(a, b), Some(km), "{a} → {b}");
        }
        assert_eq!(d("ko11bb", "fn31"), Some(6865.7));
        assert_eq!(d("KO11BB44", ""), None);
        assert_eq!(d("", "KO11"), None);
        assert_eq!(d("KO1", "KO11"), None);
        assert_eq!(d("KO11", "ZZ99"), None);
    }
}

#[cfg(test)]
mod ex_tests {
    use super::*;

    #[test]
    fn examples_key_and_text() {
        let s = ex("linked", &[&"„Dom” #5 (SQ8BWM KO11EG)", &16]);
        assert!(s.starts_with('\u{1f}'));
        assert_eq!(ex_text(&s), "„Dom” #5 (SQ8BWM KO11EG) → location 16");
        assert_eq!(ex_text("plain text"), "plain text");
        assert_eq!(ex_text(&ex("unknown", &[&1, &"a"])), "unknown 1 a", "key not on the list — not lost");
    }

    /// Patterns in Rust (command line) and in en.js (window) are the same; every EX_EN key has a Polish version.
    #[test]
    fn patterns_match_window() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../frontend/i18n");
        let pl = std::fs::read_to_string(dir.join("pl.js")).unwrap();
        let en = std::fs::read_to_string(dir.join("en.js")).unwrap();
        for (k, v) in EX_EN {
            assert!(en.contains(&format!("\"sync.ex.{k}\": \"{v}\",")), "en.js: sync.ex.{k} differs from EX_EN");
            assert!(pl.contains(&format!("\"sync.ex.{k}\": \"")), "pl.js: missing sync.ex.{k}");
        }
        let in_en = en.matches("\"sync.ex.").count();
        assert_eq!(in_en, EX_EN.len(), "en.js has sync.ex.* keys missing from EX_EN");
    }
}
