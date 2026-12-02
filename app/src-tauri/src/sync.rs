//! Synchronizacja z Wavelogiem (krok 3). Wavelog jest źródłem prawdy, ale nie podaje, co się zmieniło: zmiany
//! i usunięcia po jego stronie wykrywa porównanie pełnej listy z ostatnio widzianym stanem (`wavelog_snapshot`).
//!
//! Kolejność jednego przebiegu dla konta:
//! 1. stacje Waveloga ↔ lokalizacje (znak, 6 znaków lokatora, referencje); nazwy z Waveloga („Dom”),
//! 2. pobranie wszystkich łączności stacji konta (po 5000, z obsługą 429),
//! 3. w jednej transakcji (IMMEDIATE — zapisy z okna czekają, nie psują jej): powiązane — zmiany z Waveloga;
//!    zmienione po obu stronach — scalanie trójstronne (ostatnio widziany stan = wspólna podstawa: pole zmienione
//!    tylko w Wavelogu przychodzi tutaj, tylko tutaj — idzie do Waveloga, w obu różnie — konflikt na tym polu);
//!    niepowiązane — dopasowanie po (stacja, znak, minuta ±1, pasmo, emisja główna) albo dopisanie lokalnie;
//!    powiązane, których w Wavelogu już nie ma — usunięcie lokalne (znacznik, do odwrócenia),
//! 4. wysyłka: nowe łączności (POST po jednej — tylko pojedyncze dodanie zwraca numer), zmiany (PATCH tylko
//!    zmienionych pól), usunięcia (DELETE); nieudane („error”) są ponawiane przy następnym przebiegu. Łączność
//!    zmieniona w oknie w trakcie wysyłki (inna `sync_version`) czeka do następnego przebiegu — nic nie ginie.
//!
//! Czego NIE robi sama: nie wysyła łączności z QLoga, których QLog nie wysłał (mogły być pominięte celowo — stan
//! „hold”), nie nadpisuje niczego przy pierwszym powiązaniu (różnice tylko liczy), nie rozstrzyga konfliktów
//! („conflict”), nie decyduje o łącznościach „wysłanych według QLoga”, których w Wavelogu nie ma („missing”).
//! Decyzje: `resolve`. Stany opisane przy schemacie (db.rs, v4).
//! `dry_run`: wszystko w transakcji, która zostaje wycofana; do Waveloga idą wyłącznie odczyty.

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

/// Klucz w sejfie: użytkownik i serwer, nie numer konta — numery w różnych bazach (testowej i prawdziwej) się
/// powtarzają. Token klubowy — także operator: tokeny SN0LPU Marka i Agnieszki mają tego samego właściciela (klub),
/// 26.11 (schemat 12). Konto osobiste — klucz jak dotąd.
pub fn token_key(base_url: &str, user_id: Option<i64>, operator: Option<&str>) -> String {
    match operator {
        Some(op) => format!("wavelog:{}/{}@{}", user_id.unwrap_or(0), op.to_uppercase(), base_url),
        None => format!("wavelog:{}@{}", user_id.unwrap_or(0), base_url),
    }
}

fn e(x: impl std::fmt::Display) -> String {
    x.to_string()
}

// ---------------------------------------------------------------- konta

#[derive(serde::Serialize, Clone)]
pub struct Account {
    pub id: i64,
    pub name: String,
    pub base_url: String,
    pub owner: String,
    pub user_id: Option<i64>,
    pub scopes: String,
    pub last_sync: Option<String>,
    /// liczby z ostatniego przebiegu (JSON) — stan konta w oknie
    pub last_result: Option<String>,
    /// operator łączności na stacjach konta (token klubowy); None — konto osobiste
    pub operator: Option<String>,
    /// wybrane stacje Waveloga (JSON: [id, …]); None — domyślnie (zob. `select_stations`)
    pub stations: Option<String>,
    /// liczba kont (także usuniętych) z tym samym serwerem i właścicielem — >1: kilka tokenów jednego klubu
    #[serde(skip)]
    pub siblings: i64,
}

impl Account {
    /// Jawny wybór stacji (None — reguła domyślna).
    pub fn chosen(&self) -> Option<HashSet<i64>> {
        self.stations.as_deref().and_then(|s| serde_json::from_str::<Vec<i64>>(s).ok()).map(|v| v.into_iter().collect())
    }

    pub fn token_key(&self) -> String {
        token_key(&self.base_url, self.user_id, self.operator.as_deref())
    }

    /// Operator łączności wysyłanych tym tokenem: klubowy — pole „Operator”, osobisty — właściciel.
    pub fn op(&self) -> String {
        self.operator.clone().unwrap_or_else(|| self.owner.clone()).to_uppercase()
    }

    /// Token z sejfu. Token klubowy zapisany przed schematem 12 (klucz bez operatora) przenoszony pod klucz z operatorem —
    /// tylko gdy to jedyne konto tego właściciela na serwerze (inaczej nie wiadomo, czyj to token).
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
                    eprintln!("konto „{}”: token przeniesiony pod klucz z operatorem {}", self.name, self.op());
                }
                return Ok(t);
            }
        }
        Err(format!("brak tokenu konta „{}” w sejfie haseł — dodaj konto ponownie", self.name))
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

/// Sprawdza token (GET /token), zapisuje konto w bazie, a token w sejfie haseł. Zwraca konto, brakujące zakresy i czy
/// to było konto już znane (wtedy wymieniony sam token — nazwa i operator bez zmian).
///
/// 23.11: Marek wkleił jako „token klubowy SN0LPU” osobisty token SQ8BWA (właściciel = konto Agnieszki, już na liście);
/// dawny UPSERT po cichu przemianował konto SQ8BWA na „SN0LPU op SQ8BWM” i dał mu operatora SQ8BWM — jej nowe łączności
/// poszłyby z cudzym operatorem. Teraz: token konta już znanego z podanym operatorem albo właściciel równy operatorowi →
/// błąd z wyjaśnieniem (token osobisty, nie klubowy); bez operatora — wymiana tokenu (np. stary wygasł).
fn token_shape(token: &str) -> Result<(), String> {
    if !token.starts_with("wl2_") {
        // klucz v1 („wl…”) jest na tej samej stronie Waveloga, wyżej — łatwo skopiować nie ten (20.11, Marek)
        return Err(if token.starts_with("wl") {
            "to klucz starego API (v1) — potrzebny token z sekcji „API Tokens (API v2)” na stronie API w Wavelogu (zaczyna się od „wl2_”, pokazywany tylko raz, przy tworzeniu)".into()
        } else {
            "token API v2 Waveloga zaczyna się od „wl2_” (Wavelog → konto → API → „API Tokens (API v2)”)".into()
        });
    }
    Ok(())
}

/// Wymiana tokenu konta z karty w ustawieniach (30.11, Marek: „mogłaby być prostsza wymiana tokenu… jako edytuj” — dotąd
/// przez „Dodaj konto”). Token musi należeć do tego samego użytkownika Waveloga (user_id) na tym samym serwerze — inaczej
/// odmowa (`acc.err.token_other|<właściciel tokenu>|<właściciel konta>`, okno tłumaczy). Nazwa, operator, lokalizacje,
/// wybór stacji i powiązania łączności zostają; zmienia się token w sejfie, zakresy i znak właściciela (gdyby zmieniony w Wavelogu).
pub fn replace_token(conn: &Connection, id: i64, token: &str) -> Result<(Account, Vec<String>), String> {
    let token = token.trim();
    token_shape(token)?;
    let acc = list_accounts(conn)?.into_iter().find(|a| a.id == id).ok_or_else(|| format!("nie ma konta {id}"))?;
    let (_, info) = Client::probe(&acc.base_url, token)?;
    let owner = info["owner"].as_str().unwrap_or("").to_string();
    if num(&info["user_id"]) != acc.user_id {
        return Err(format!("acc.err.token_other|{owner}|{}", acc.owner));
    }
    let scopes: Vec<String> = info["scopes"].as_array().map(|a| a.iter().filter_map(|s| s.as_str().map(String::from)).collect()).unwrap_or_default();
    conn.execute("UPDATE account SET owner = ?2, scopes = ?3, updated_at = ?4 WHERE id = ?1", params![id, owner, scopes.join(" "), db::now_iso()])
        .map_err(|x| format!("zapis konta: {x}"))?;
    secrets::set(&acc.token_key(), token)?;
    let acc = list_accounts(conn)?.into_iter().find(|a| a.id == id).ok_or("konto zniknęło")?;
    let missing = NEEDED_SCOPES.iter().filter(|s| !scopes.iter().any(|x| x == *s)).map(|s| s.to_string()).collect();
    Ok((acc, missing))
}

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
    // konta tego właściciela na serwerze (także usunięte — wraca z powiązaniami): (id, nazwa, operator). Token klubowy
    // bywa kilka (schemat 12, 26.11: SN0LPU — token Marka i token Agnieszki) — konto to właściciel + operator.
    let same_owner: Vec<(i64, String, Option<String>)> = {
        let mut st = conn.prepare("SELECT id, name, operator FROM account WHERE base_url = ?1 AND user_id IS ?2 ORDER BY id").map_err(e)?;
        let v = st.query_map(params![cl.base(), user_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(e)?.collect::<Result<_, _>>().map_err(e)?;
        v
    };
    let club_hint = "Token klubowy tworzy się w Wavelogu po przełączeniu na stację klubową (menu stacji → API Keys) — jego właścicielem jest wtedy klub (np. SN0LPU), nie osoba.";
    if let Some(op) = &operator {
        // znane konto OSOBISTE (bez operatora) + operator → to nie token klubowy
        if let Some((_, ename, _)) = same_owner.iter().find(|x| x.2.is_none()) {
            return Err(format!("ten token należy do konta „{ename}” (właściciel {owner}), które już jest na liście — to token osobisty, nie klubowy; nic nie zmieniłam. {club_hint}"));
        }
        if owner.eq_ignore_ascii_case(op) {
            return Err(format!("właścicielem tokenu jest {owner} — to token osobisty, nie klubowy (pole „Operator” zostaw wtedy puste). {club_hint}"));
        }
        // nowy właściciel z operatorem: Wavelog nie mówi, czy konto jest klubowe (GET /token — tylko znak właściciela), a po znaku
        // nie da się tego rozstrzygnąć (kluby mają też SP/SQ). Token osobisty SQ8BWA z operatorem SQ8BWM przeszedłby jako klubowy —
        // 30.11, pytanie Marka przy dodawaniu konta na Windows. Okno pyta i ponawia z potwierdzeniem; drugi token znanego klubu
        // i odnowienie — bez pytania. Błąd jako klucz napisu z argumentami (okno tłumaczy).
        if !club_confirmed && !same_owner.iter().any(|x| x.2.is_some()) {
            return Err(format!("acc.err.club_confirm|{owner}|{op}"));
        }
    }
    // to samo konto: z operatorem — ten operator (odnowienie); bez operatora — jedyne konto tego właściciela (wymiana tokenu)
    let existing = match &operator {
        Some(op) => same_owner.iter().find(|x| x.2.as_deref() == Some(op.as_str())).cloned(),
        None if same_owner.len() > 1 => {
            let names: Vec<&str> = same_owner.iter().map(|x| x.1.as_str()).collect();
            return Err(format!(
                "właściciel tokenu ({owner}) ma na liście kilka kont: {} — podaj operatora, którego to token; nic nie zmieniłam",
                names.join(", ")
            ));
        }
        None => same_owner.first().cloned(),
    };
    if existing.is_none() && operator.is_some() {
        // drugi token tego samego klubu: token już zapisanego konta (klucz bez operatora sprzed schematu 12) najpierw pod
        // klucz z jego operatorem — potem nie byłoby wiadomo, czyj jest
        for a in list_accounts(conn)?.iter().filter(|a| a.base_url == cl.base() && a.user_id == user_id && a.operator.is_some()) {
            let _ = a.token();
        }
    }
    let now = db::now_iso();
    let id = match &existing {
        Some((id, _, _)) => {
            // znane konto (także usunięte — wraca): nowy token i zakresy; nazwa, powiązania i wybór stacji bez zmian,
            // operator — jeśli podany (odnowienie tokenu klubowego)
            conn.execute(
                "UPDATE account SET owner = ?2, scopes = ?3, updated_at = ?4, removed_at = NULL, operator = coalesce(?5, operator) WHERE id = ?1",
                params![id, owner, scopes.join(" "), now, operator],
            )
            .map_err(|x| format!("zapis konta: {x}"))?;
            *id
        }
        None => {
            let name = name.map(String::from).unwrap_or_else(|| if owner.is_empty() { cl.base().to_string() } else { owner.clone() });
            conn.execute(
                "INSERT INTO account (name, base_url, owner, user_id, scopes, operator, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
                params![name, cl.base(), owner, user_id, scopes.join(" "), operator, now],
            )
            .map_err(|x| format!("zapis konta: {x}"))?;
            conn.last_insert_rowid()
        }
    };
    let acc = list_accounts(conn)?.into_iter().find(|a| a.id == id).ok_or("konto zniknęło")?;
    secrets::set(&acc.token_key(), token)?;
    let missing = NEEDED_SCOPES.iter().filter(|s| !scopes.iter().any(|x| x == *s)).map(|s| s.to_string()).collect();
    Ok((acc, missing, existing.is_some()))
}

/// Operator łączności na stacjach konta (token klubowy); pusty — konto osobiste.
/// Token w sejfie przechodzi pod klucz z nowym operatorem (klucz zależy od operatora — schemat 12).
pub fn set_operator(conn: &Connection, id: i64, operator: Option<&str>) -> Result<(), String> {
    let op = operator.map(|o| o.trim().to_uppercase()).filter(|o| !o.is_empty());
    let acc = list_accounts(conn)?.into_iter().find(|a| a.id == id).ok_or_else(|| format!("nie ma konta {id}"))?;
    if acc.operator == op {
        return Ok(());
    }
    let token = acc.token()?;
    conn.execute("UPDATE account SET operator = ?2 WHERE id = ?1", params![id, op]).map_err(|x| {
        if x.to_string().contains("UNIQUE") { format!("konto z operatorem {} już jest na liście", op.clone().unwrap_or_default()) } else { x.to_string() }
    })?;
    let new_key = token_key(&acc.base_url, acc.user_id, op.as_deref());
    secrets::set(&new_key, &token)?;
    if secrets::get(&new_key)?.as_deref() != Some(token.as_str()) {
        return Err("zapis tokenu pod nowym operatorem się nie udał".into());
    }
    if new_key != acc.token_key() {
        secrets::delete(&acc.token_key())?;
    }
    Ok(())
}

/// Nazwa konta na liście (27.11 — dotąd tylko przy dodawaniu; konto Agnieszki „SN0LPU” → „SN0LPU op SQ8BWA”). Tylko w loggerze.
pub fn rename_account(conn: &Connection, id: i64, name: &str) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("nazwa konta nie może być pusta".into());
    }
    let n = conn
        .execute("UPDATE account SET name = ?2, updated_at = ?3 WHERE id = ?1 AND removed_at IS NULL", params![id, name, db::now_iso()])
        .map_err(e)?;
    if n != 1 {
        return Err(format!("nie ma konta {id}"));
    }
    Ok(())
}

/// Wybór stacji Waveloga konta; None — z powrotem reguła domyślna.
pub fn set_stations(conn: &Connection, id: i64, stations: Option<&[i64]>) -> Result<(), String> {
    let v = stations.map(|s| serde_json::to_string(s).unwrap_or_default());
    conn.execute("UPDATE account SET stations = ?2 WHERE id = ?1", params![id, v]).map_err(e)?;
    Ok(())
}

/// Stacje do synchronizacji i pominięte. Jawny wybór — według niego. Domyślnie: konto osobiste — wszystkie; token klubowy
/// (operator ustawiony) — tylko stacje, które odpowiadają lokalizacjom loggera (już powiązane albo o tych samych danych),
/// żeby nie wciągnąć całego logu klubu z cudzymi łącznościami.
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

/// Stacje konta dla okna wyboru: dane stacji, czy wybrana (teraz i domyślnie), lokalizacja loggera, która jej odpowiada.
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

/// Usuwa konto: token z sejfu, konto ukryte; powiązania lokalizacji i łączności zostają (wracają z ponownym dodaniem).
pub fn remove_account(conn: &mut Connection, id: i64) -> Result<(), String> {
    let acc = list_accounts(conn)?.into_iter().find(|a| a.id == id).ok_or_else(|| format!("nie ma konta {id}"))?;
    let tx = conn.transaction().map_err(e)?;
    // konto tylko ukryte (schemat 9): powiązania łączności i lokalizacji zostają — ponowne dodanie tego samego konta
    // (adres + user_id) je przywraca; dopóki go nie ma, nic nie jest wysyłane ani pobierane (list_accounts go nie widzi)
    let n = tx.execute("UPDATE account SET removed_at = ?2 WHERE id = ?1 AND removed_at IS NULL", params![id, db::now_iso()]).map_err(e)?;
    if n != 1 {
        return Err(format!("nie ma konta {id}"));
    }
    tx.commit().map_err(e)?;
    secrets::delete(&acc.token_key())
}

// ---------------------------------------------------------------- raport

#[derive(Default, serde::Serialize)]
pub struct Bucket {
    pub n: usize,
    pub ex: Vec<String>,
}

/// Przykład w raporcie jako klucz napisu z argumentami (30.11: przy angielskim interfejsie raport był po polsku). Okno tłumaczy
/// `sync.ex.<klucz>` z {0}, {1}…; wiersz poleceń i dziennik — po polsku z `EX_PL`. Argumenty to dane (znaki, nazwy, numery);
/// teksty błędów Waveloga i sieci zostają, jak przyszły. Separator U+001F — nie występuje w danych łączności.
const EX_SEP: char = '\u{1f}';
fn ex(key: &str, args: &[&dyn std::fmt::Display]) -> String {
    let mut s = format!("{EX_SEP}{key}");
    for a in args {
        s.push(EX_SEP);
        s.push_str(&a.to_string().replace(EX_SEP, " "));
    }
    s
}
/// Wzorce polskie (te same co `sync.ex.*` w frontend/i18n/pl.js — test sprawdza zgodność).
pub const EX_PL: &[(&str, &str)] = &[
    ("linked_shared", "{0} → lokalizacja {1} (wspólna z innym tokenem tej stacji)"),
    ("linked", "{0} → lokalizacja {1}"),
    ("same_data", "{0} ma te same dane co lokalizacja „{1}” ({2}) — jej łączności trafią tam"),
    ("new_loc", "{0} → nowa lokalizacja {1}"),
    ("station_not_created", "lokalizacja {0}: stacja w Wavelogu nie założona — {1}"),
    ("created", "{0} → stacja #{1}{2}"),
    ("created_existing", "{0} → stacja #{1} (już była w Wavelogu — powiązana){2}"),
    ("station_updated", "„{0}” → stacja #{1}"),
    ("station_update_refused", "lokalizacja „{0}”: zmiana stacji #{1} w Wavelogu odrzucona — {2}"),
    ("deleted_here_kept", "{0}: usunięta tutaj, a w Wavelogu jest — zostawiam"),
    ("remote_edit", "{0}: było → jest: {1}"),
    ("conflict_both", "{0}: zmieniona w obu miejscach (tu / Wavelog): {1}"),
    ("merged", "{0}: z Waveloga {1}"),
    ("bad_time", "Wavelog #{0}: zły czas „{1}” — pominięta"),
    ("stored_diff", "{0}: wysłane → zapisane: {1}"),
    ("changed_here_deleted_remote", "{0}: zmieniona tutaj, a w Wavelogu usunięta"),
    ("deleted_remote_changed_here", "{0}: usunięta w Wavelogu, a zmieniona tutaj"),
    ("token_unlinked", "lokalizacja „{0}”: token „{1}” nie widzi już stacji #{2} — odpięty od niej (inne tokeny zostają)"),
    ("station_gone", "lokalizacja „{0}”: stacji #{1} nie ma już w Wavelogu — odpięta"),
    ("link_diff", "{0} (tu / Wavelog): {1}"),
    ("foreign", "Wavelog #{0}: stacja {1} spoza listy stacji konta"),
    ("push_interrupted", "wysyłka przerwana: {0}"),
];
/// Przykład po polsku (wiersz poleceń, dziennik); zwykły tekst bez zmian.
pub fn ex_text(s: &str) -> String {
    let Some(rest) = s.strip_prefix(EX_SEP) else { return s.to_string() };
    let mut it = rest.split(EX_SEP);
    let key = it.next().unwrap_or("");
    let args: Vec<&str> = it.collect();
    let mut out = EX_PL.iter().find(|x| x.0 == key).map(|x| x.1.to_string()).unwrap_or_else(|| format!("{key} {}", args.join(" ")));
    for (i, a) in args.iter().enumerate() {
        out = out.replace(&format!("{{{i}}}"), a);
    }
    out
}
/// Różnice pól bez słów (do przykładów raportu): „pole: „a” → „b”” — znaczenie stron mówi wzorzec.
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

/// Raport przebiegu — w oknie tytuły kubełków tłumaczy interfejs (klucz = nazwa pola), przykłady to dane łączności.
#[derive(Default, serde::Serialize)]
pub struct Report {
    pub dry_run: bool,
    pub stations_linked: Bucket,
    pub stations_new: Bucket,
    /// lokalizacje z loggera, dla których powstała (albo została znaleziona) stacja w Wavelogu
    pub stations_created: Bucket,
    /// lokalizacje zmienione w oknie — nazwa / QTH wysłane do stacji Waveloga
    pub stations_updated: Bucket,
    pub stations_notes: Bucket,
    /// stacje konta pominięte (wybór stacji przy koncie / domyślnie dla tokenu klubowego)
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
    /// „sync” (pełny przebieg) albo „push” (sama wysyłka po zapisie)
    pub mode: String,
    /// wysyłka przerwana błędem połączenia (brak sieci) — reszta czeka, okno ponowi
    pub interrupted: bool,
    /// po samej wysyłce: stan wysyłki łączności, których dotyczyła (uuid, stan dla okna) — bez przeładowania logu
    pub states: Vec<(String, String)>,
    /// sama wysyłka przeniosła pola z Waveloga (scalenie) — okno musi wczytać log na nowo
    pub fields_changed: bool,
    /// wszystkie różnice przy pierwszym powiązaniu (do analizy: `logger --sync --diffs <plik>`), nie do okna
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
                    println!("    … i {} więcej", x.n - x.ex.len());
                }
            }
        };
        b("stacje powiązane z lokalizacjami", &self.stations_linked);
        b("nowe lokalizacje ze stacji Waveloga", &self.stations_new);
        b("stacje założone w Wavelogu dla lokalizacji z loggera", &self.stations_created);
        b("stacje zmienione w Wavelogu (nazwa, QTH z loggera)", &self.stations_updated);
        b("uwagi o stacjach", &self.stations_notes);
        b("stacje pominięte (wybór stacji konta)", &self.stations_skipped);
        println!("łączności w Wavelogu: {}", self.remote_total);
        println!("bez zmian: {}", self.unchanged);
        b("powiązane teraz z istniejącymi lokalnie", &self.linked_now);
        if !self.link_diffs.is_empty() {
            let s: Vec<String> = self.link_diffs.iter().map(|(k, n)| format!("{k} {n}")).collect();
            println!("  różnice pól przy powiązaniu (nic nie nadpisano): {}", s.join(", "));
            b("  przykłady różnic", &self.link_diff_ex);
        }
        b("dopisane z Waveloga", &self.inserted);
        b("zmienione w Wavelogu — przeniesione tutaj", &self.remote_edits);
        b("usunięte w Wavelogu — usunięte tutaj (znacznik, do odwrócenia)", &self.remote_deleted);
        b("zmienione po obu stronach — scalone (różne pola)", &self.merged);
        b("KONFLIKTY (do decyzji)", &self.conflicts);
        b("oznaczone jako wysłane, a w Wavelogu ich nie ma (do decyzji)", &self.sent_but_missing);
        b("zaimportowane, nigdy niewysłane — nie wysyłam bez decyzji", &self.never_sent_imported);
        b("powiązane ze stacją, której konto już nie widzi", &self.foreign_station);
        if self.no_station_total > 0 {
            println!("łączności znaków tego konta z lokalizacji bez stacji w Wavelogu (pominięte): {}", self.no_station_total);
            for x in &self.no_station.ex {
                println!("    {x}");
            }
        }
        if self.not_sent_off > 0 {
            println!("nie wysyłane (wyłączone przy zapisie albo decyzja): {}", self.not_sent_off);
        }
        if dry_run {
            println!("PRÓBA (--dry-run): nic nie zapisano; do wysłania: {} nowych, {} zmian, {} usunięć", self.plan_post, self.plan_patch, self.plan_delete);
        } else {
            b("wysłane nowe", &self.posted);
            b("wysłane, a Wavelog już je miał — powiązane", &self.post_dup_linked);
            b("wysłane zmiany", &self.patched);
            b("Wavelog zapisał inaczej, niż wysłałam", &self.stored_differently);
            b("usunięte w Wavelogu", &self.deleted_remote);
        }
        b("BŁĘDY", &self.errors);
    }
}

// ---------------------------------------------------------------- pola i klucze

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
    t: HashMap<&'static str, String>, // pola tekstowe jak w TEXT_FIELDS + band, grid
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
    /// wersje ASCII pól tekstowych (kolumny `*_ascii`, schemat 5) — z QLoga to je QLog wysłał do Waveloga; do Waveloga
    /// idzie teraz wersja z polskimi literami (Wavelog pokazuje zwykłe pola), a ASCII w Wavelogu (łączności z QLoga
    /// jeszcze niewyrównane) liczy się jako zgodna — patrz `local_same`
    ascii: HashMap<&'static str, String>,
    uuid: String,
    /// pola do wysłania mimo wersji ASCII w Wavelogu (wyrównanie polskich liter, kolumna `wavelog_force`)
    force: HashSet<String>,
}

/// Pola tekstowe, które QLog trzyma w dwóch wersjach (ASCII / międzynarodowa).
const INTL_FIELDS: [&str; 4] = ["name", "qth", "comment", "notes"];

/// Równość pola z porównania: pusta częstotliwość tutaj to „nie wiadomo”, a Wavelog wpisuje wtedy domyślną dla pasma
/// (próba 20.11: 1320 łączności z maja 2026, 3 700 000 / 7 100 000 Hz) — to nie różnica.
fn same_field(k: &str, local: &str, other: &str) -> bool {
    local == other || (k == "freq_hz" && local.is_empty())
}

/// Wersja ASCII pola tekstowego łączności (z kolumny albo wyliczona).
fn ascii_of(l: &Local, k: &str) -> Option<String> {
    l.ascii.get(k).cloned().or_else(|| l.t.get(k).and_then(|v| to_ascii(v)))
}

/// Równość wartości TUTAJ (`local`, z `local_fields`) z wartością z Waveloga (`other`): jak `same_field`, a w polach
/// tekstowych także wersja ASCII tej łączności — Wavelog ma ją w łącznościach wysłanych przez QLog (bez polskich liter),
/// a to nie jest zmiana do wysłania ani konflikt. Wyrównanie (polskie litery do Waveloga) — osobno, jawnie.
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
        // wersja z polskimi literami — ta idzie do Waveloga (ASCII w Wavelogu: `local_same`)
        f.insert(k.into(), l.t[k].trim().to_string());
    }
    // para zgodna z ADIF, jak zapisuje Wavelog (QLog: MODE=FT2 → MFSK/FT2)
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

/// Stacje dla lokalizacji z 4-znakowym lokatorem (np. „KO11” z WSJT-X) bez własnej stacji: stacje tego znaku z tymi
/// samymi referencjami, których lokator się od niego zaczyna (próba 20.11: 13 łączności FT4/FT2 „KO11” byłoby
/// dopisanych z Waveloga drugi raz — Wavelog trzyma je przy „Dom” KO11BB). Bywa ich kilka (u Marka „Dom” KO11BB
/// i „LLOTA” KO11GE) — wtedy rozstrzyga Wavelog: łączność jest kandydatem na każdej, wiąże się z tą, na której jest.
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
    format!("{} {} {}", lk.0, if lk.1.is_empty() { "bez lokatora" } else { lk.1.as_str() }, refs.join(" ")).trim_end().to_string()
}

fn match_key(sid: i64, f: &Fields) -> Option<MatchKey> {
    Some((sid, f["call"].clone(), minute(&f["start"])?, f["band"].clone(), main_mode(&f["mode"], &f["submode"])))
}

fn load_locals(tx: &Connection) -> Result<Vec<Local>, String> {
    let mut st = tx
        .prepare_cached(
            "SELECT id, call, station_callsign, start_utc, end_utc, freq_mhz,
                    coalesce(band,''), coalesce(grid,''), coalesce(rst_sent,''), coalesce(rst_rcvd,''), coalesce(name,''), coalesce(qth,''),
                    coalesce(comment,''), coalesce(notes,''), coalesce(sota_ref,''), coalesce(pota_ref,''), coalesce(wwff_ref,''),
                    coalesce(iota,''), coalesce(sig,''), coalesce(sig_info,''), coalesce(submode,''), coalesce(mode,''),
                    coalesce(my_grid,''), coalesce(my_pota_ref,''), coalesce(my_wwff_ref,''), coalesce(my_sota_ref,''), tx_pwr,
                    coalesce(operator,''), wavelog_id, wavelog_account_id, wavelog_station_id, sync_state, source,
                    deleted_at IS NOT NULL, wavelog_snapshot, sync_version,
                    name_ascii, qth_ascii, comment_ascii, notes_ascii, uuid, wavelog_force
             FROM qso",
        )
        .map_err(e)?;
    let names: [&'static str; 16] = ["band", "grid", "rst_sent", "rst_rcvd", "name", "qth", "comment", "notes", "sota_ref", "pota_ref", "wwff_ref", "iota", "sig", "sig_info", "submode", "mode"];
    let rows = st
        .query_map([], |r| {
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
                        // tylko tekst (QLog mógł zapisać liczbę — wtedy porównanie zwykłą kolumną)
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

// ---------------------------------------------------------------- stacje ↔ lokalizacje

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
    let name = { let n = s(&st["name"]); if n.is_empty() { format!("stacja {sid}") } else { n } };
    let (p, w, so) = (s(&st["pota"]).to_uppercase(), s(&st["wwff"]).to_uppercase(), s(&st["sota"]).to_uppercase());
    let (mut sig, mut info) = (s(&st["sig"]).to_uppercase(), s(&st["sig_info"]).to_uppercase());
    if (sig == "POTA" && info == p) || (sig == "WWFF" && info == w) || (sig == "SOTA" && info == so) {
        sig.clear();
        info.clear();
    }
    StInfo { sid, call: s(&st["callsign"]).to_uppercase(), grid: s(&st["gridsquare"]).to_uppercase(), name, p, w, so, sig, info }
}

/// Jak stacja Waveloga trafia do lokalizacji loggera (bez zapisu).
enum LocMatch {
    /// już powiązana z tą stacją
    Linked,
    /// wolna lokalizacja o tych samych danych — zostanie powiązana
    Free,
    /// te same dane co lokalizacja powiązana z inną stacją (nazwa) — łączności trafią tam
    Taken(String),
}

fn find_location(c: &Connection, acc: i64, si: &StInfo) -> Result<Option<(i64, LocMatch)>, String> {
    // powiązana z tym kontem albo z innym tokenem tego samego właściciela (klubu) na tym serwerze — numery stacji są
    // właściciela, więc to ta sama stacja (schemat 12: tokeny SN0LPU Marka i Agnieszki → jedna lokalizacja)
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
                // zmiana nazwy w oknie jeszcze niewysłana (bez sieci) — nie cofać jej nazwą z Waveloga
                tx.execute("UPDATE location SET name = ?2, updated_at = ?3 WHERE id = ?1 AND name <> ?2 AND wavelog_patch = 0", params![lid, name, now]).map_err(e)?;
                // stacja dotąd tylko przy innym tokenie tego klubu — teraz także przy tym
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
        .map_err(|x| format!("lokalizacja ze stacji {label}: {x}"))?;
        let lid = tx.last_insert_rowid();
        tx.execute("INSERT OR IGNORE INTO location_account (location_id, account_id) VALUES (?1, ?2)", params![lid, acc]).map_err(e)?;
        rep.stations_new.add(ex("new_loc", &[&label, &lid]));
        map.insert(sid, lid);
    }
    Ok(map)
}

// ---------------------------------------------------------------- nowe lokalizacje → stacje Waveloga (24.11)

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

/// Lokalizacje założone w oknie, czekające na stację w Wavelogu (konto z `station:write`). Stacja o tych samych danych już
/// jest — tylko powiązanie (bez duplikatu). Inaczej `POST /station` (kraj i strefy z innej stacji tego znaku, bez niej —
/// z tabeli cty.csv, podane przy zapisie), potem dopięcie do aktywnego logbooka (`PATCH /logbook/{id}` z pełną listą
/// stacji; zakres `logbook:write`) — Wavelog sam tego nie robi przy zakładaniu przez API. Bez połączenia: czeka do
/// następnego przebiegu. Odmowa (token klubowy poniżej oficera, brak zakresu, błąd danych): lokalizacja zostaje lokalna
/// z uwagą, a synchronizacja powiąże ją, gdy ktoś założy w Wavelogu stację o tych samych danych.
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
            eprintln!("konto „{}”: lista stacji niedostępna — nowe lokalizacje czekają", acc.name);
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
                    refuse(lid, &label, "nieznany kraj DXCC albo strefy CQ/ITU znaku — załóż stację w Wavelogu ręcznie".into(), rep)?;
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
                        eprintln!("lokalizacja {label}: {x} — spróbuję w następnym przebiegu");
                        rep.interrupted = true;
                        return Ok(());
                    }
                };
                if r.status == 409 {
                    // „identyczna już jest” — ktoś założył ją przed chwilą: lista od nowa i powiązanie
                    stations = list_stations()?.unwrap_or_default();
                    match stations.iter().find(|st| same(st, l)).and_then(|st| num(&st["id"])) {
                        Some(sid) => (sid, true),
                        None => {
                            refuse(lid, &label, format!("Wavelog: taka stacja już jest, ale nie umiem jej znaleźć ({})", r.error_text()), rep)?;
                            continue;
                        }
                    }
                } else if r.ok() && num(&r.body["data"]["id"]).is_some() {
                    stations.push(r.body["data"].clone());
                    (num(&r.body["data"]["id"]).unwrap_or(0), false)
                } else {
                    let code = r.body["error"]["code"].as_str().unwrap_or("");
                    let why = match code {
                        "insufficient_club_permission" => "token klubowy bez uprawnień oficera — stację zakłada oficer klubu; synchronizacja powiąże ją z tą lokalizacją".to_string(),
                        "insufficient_scope" => "token bez zakresu station:write — nowy token z tym zakresem albo stacja założona ręcznie".to_string(),
                        _ => r.error_text(),
                    };
                    refuse(lid, &label, why, rep)?;
                    continue;
                }
            }
        };
        // ta stacja już ma lokalizację w loggerze — nie wiążę drugi raz (find_location rozpoznaje po stacji)
        let other: Option<String> = conn
            .query_row("SELECT name FROM location WHERE account_id = ?1 AND wavelog_station_id = ?2", params![acc.id, sid], |r| r.get(0))
            .optional()
            .map_err(e)?;
        if let Some(o) = other {
            refuse(lid, &label, format!("stacja #{sid} jest już powiązana z lokalizacją „{o}”"), rep)?;
            continue;
        }
        let note = if existed { None } else { link_logbook(cl, acc, sid) };
        conn.execute(
            "UPDATE location SET wavelog_station_id = ?2, wavelog_pending = 0, wavelog_note = ?3, updated_at = ?4 WHERE id = ?1",
            params![lid, sid, note, now],
        )
        .map_err(e)?;
        // jawny wybór stacji konta — nowa stacja do niego dochodzi (inaczej jej łączności by nie wyszły)
        if let Some(mut c) = acc.chosen() {
            c.insert(sid);
            let mut v: Vec<i64> = c.into_iter().collect();
            v.sort();
            set_stations(conn, acc.id, Some(&v))?;
        }
        let ex_msg = ex(if existed { "created_existing" } else { "created" }, &[&label, &sid, &note.as_deref().map(|n| format!(" — {n}")).unwrap_or_default()]);
        eprintln!("konto „{}”: {}", acc.name, ex_text(&ex_msg));
        rep.stations_created.add(ex_msg);
    }
    Ok(())
}

/// Nazwa i QTH zmienione w oknie → `PATCH /station/{id}` (name, city). Bez sieci — czeka; odmowa — uwaga przy lokalizacji,
/// a następna synchronizacja przywróci nazwę z Waveloga (żeby obie strony się zgadzały).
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
                eprintln!("lokalizacja „{name}”: {x} — zmiana stacji w następnym przebiegu");
                rep.interrupted = true;
                return Ok(());
            }
        };
        let note = if r.ok() {
            rep.stations_updated.add(ex("station_updated", &[&name, &sid]));
            None
        } else {
            let why = match r.body["error"]["code"].as_str().unwrap_or("") {
                "insufficient_club_permission" => "token klubowy bez uprawnień oficera — nazwę stacji zmienia oficer klubu".to_string(),
                "insufficient_scope" => "token bez zakresu station:write".to_string(),
                _ => r.error_text(),
            };
            rep.errors.add(ex("station_update_refused", &[&name, &sid, &why]));
            Some(format!("zmiana nazwy/QTH nie poszła do Waveloga: {why}"))
        };
        conn.execute("UPDATE location SET wavelog_patch = 0, wavelog_note = ?2, updated_at = ?3 WHERE id = ?1", params![lid, note, now]).map_err(e)?;
    }
    Ok(())
}

/// Dopina stację do aktywnego logbooka. Zwraca uwagę, gdy się nie udało (stacja i tak działa — łączności są w Wavelogu,
/// tylko nie widać ich w widoku logbooka, dopóki ktoś jej nie dopnie).
fn link_logbook(cl: &Client, acc: &Account, sid: i64) -> Option<String> {
    if !has_scope(acc, "logbook:write") {
        return Some("token bez zakresu logbook:write — dopnij stację do logbooka w Wavelogu".into());
    }
    let r = match cl.request("GET", "logbook", None) {
        Ok(r) if r.ok() => r,
        Ok(r) => return Some(format!("logbook: {}", r.error_text())),
        Err(x) => return Some(format!("logbook: {x}")),
    };
    let Some(lb) = r.body["data"].as_array().and_then(|a| a.iter().find(|x| x["active"].as_bool() == Some(true))).cloned() else {
        return Some("konto nie ma aktywnego logbooka — dopnij stację w Wavelogu".into());
    };
    let mut ids: Vec<i64> = lb["station_ids"].as_array().map(|a| a.iter().filter_map(num).collect()).unwrap_or_default();
    if ids.contains(&sid) {
        return None;
    }
    ids.push(sid);
    let lname = s(&lb["name"]);
    match cl.request("PATCH", &format!("logbook/{}", num(&lb["id"]).unwrap_or(0)), Some(&json!({"station_ids": ids}))) {
        Ok(r) if r.ok() => {
            eprintln!("  stacja #{sid} dopięta do logbooka „{lname}”");
            None
        }
        Ok(r) => Some(format!("nie dopięta do logbooka „{lname}”: {}", r.error_text())),
        Err(x) => Some(format!("nie dopięta do logbooka „{lname}”: {x}")),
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

// ---------------------------------------------------------------- przenoszenie łączności do innej lokalizacji (24.11)

/// Wynik przenoszenia (próba albo naprawdę). Etykieta = „data czas ZNAK pasmo”.
#[derive(Default, serde::Serialize)]
pub struct MoveReport {
    /// tylko w loggerze (jeszcze nie w Wavelogu) — przeniesione lokalnie, wysyłka pójdzie na stację nowej lokalizacji
    pub local: Vec<String>,
    /// w Wavelogu, bez żadnych wysyłek i potwierdzeń — usuwane tam i wysyłane na nowo na stację nowej lokalizacji
    pub wavelog: Vec<String>,
    /// już w tej lokalizacji
    pub same: Vec<String>,
    /// nieruszane: (uuid, etykieta, powód)
    pub blocked: Vec<(String, String, String)>,
    /// przeniesione naprawdę
    pub done: usize,
}

/// Pola ADIF z wysyłkami i potwierdzeniami (Wavelog, AdifHelper): wartość Y/M/Q/R/V = coś już poszło albo przyszło.
const QSL_FIELDS: [(&str, &str); 14] = [
    ("qsl_sent", "karta QSL wysłana"), ("qsl_rcvd", "karta QSL otrzymana"), ("lotw_qsl_sent", "LoTW wysłana"),
    ("lotw_qsl_rcvd", "LoTW potwierdzona"), ("eqsl_qsl_sent", "eQSL wysłana"), ("eqsl_qsl_rcvd", "eQSL potwierdzona"),
    ("qrzcom_qso_upload_status", "QRZ.com wysłana"), ("qrzcom_qso_download_status", "QRZ.com potwierdzona"),
    ("clublog_qso_upload_status", "Club Log wysłana"), ("hrdlog_qso_upload_status", "HRDLog wysłana"),
    ("dcl_qsl_sent", "DCL wysłana"), ("dcl_qsl_rcvd", "DCL potwierdzona"), ("hamqth_qso_upload_status", "HamQTH wysłana"),
    ("hamlogeu_qso_upload_status", "HAMLOG.EU wysłana"),
];

/// Stan wysyłek i potwierdzeń jednej łączności w Wavelogu: lista ustawionych („LoTW wysłana”, …). Odczyt przez listę ADIF
/// (`format=adif`, rosnąco po numerze; `since_id = numer − 1`, jedna łączność) — JSON API tych pól nie podaje.
fn qsl_state(cl: &Client, wl_id: i64, sid: i64) -> Result<Vec<String>, String> {
    let r = cl.request("GET", &format!("qso?format=adif&station_id={sid}&since_id={}&per_page=1", wl_id - 1), None)?;
    if !r.ok() {
        return Err(format!("nie umiem odczytać stanu potwierdzeń: {}", r.error_text()));
    }
    let d = &r.body["data"];
    if num(&d["lastfetchedid"]) != Some(wl_id) {
        return Err(format!("łączności #{wl_id} nie ma w Wavelogu na stacji #{sid}"));
    }
    let recs = crate::wsjtx::parse_adif(d["adif"].as_str().unwrap_or(""));
    let rec = recs.first().ok_or_else(|| format!("pusty zapis ADIF łączności #{wl_id}"))?;
    Ok(QSL_FIELDS
        .iter()
        .filter(|(f, _)| rec.get(*f).is_some_and(|v| matches!(v.trim().to_uppercase().as_str(), "Y" | "M" | "Q" | "R" | "V")))
        .map(|(_, l)| l.to_string())
        .collect())
}

/// Przenosi łączności do lokalizacji `loc_id` (ten sam znak). Niewysłane — tylko lokalnie. Wysłane do Waveloga: najpierw
/// odczyt stanu wysyłek i potwierdzeń; bez żadnych — usunięcie w Wavelogu i lokalnie „do wysłania” (wysyłka postawi je na
/// stacji nowej lokalizacji z jej lokatorem i referencjami; API PATCH zmienia tylko stację, zostawia stare MY_*).
/// Z czymkolwiek wysłanym/potwierdzonym — nieruszane (decyzja Marka 24.11: stanu LoTW/eQSL/QRZ w Wavelogu nie tracimy).
/// `dry_run` — tylko klasyfikacja (z odczytem Waveloga), bez zmian.
pub fn move_qsos(conn: &mut Connection, uuids: &[String], loc_id: i64, dry_run: bool) -> Result<MoveReport, String> {
    type L = (String, String, String, String, String, String, String, Option<i64>, Option<i64>);
    let loc: L = conn
        .query_row(
            "SELECT callsign, grid, my_pota_ref, my_wwff_ref, my_sota_ref, my_sig, my_sig_info, account_id, wavelog_station_id FROM location WHERE id = ?1",
            [loc_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?)),
        )
        .optional()
        .map_err(e)?
        .ok_or_else(|| format!("nie ma lokalizacji {loc_id}"))?;
    let g6 = |g: &str| g.chars().take(6).collect::<String>().to_uppercase();
    let mut rep = MoveReport::default();
    // (uuid, etykieta, wl_id, wl_acc, wl_station)
    let mut remote: Vec<(String, String, i64, i64, i64)> = Vec::new();
    let mut local_u: Vec<String> = Vec::new();
    for u in uuids {
        type Q = (String, String, String, String, String, String, String, String, String, String, Option<i64>, Option<i64>, Option<i64>, String, bool);
        let q: Option<Q> = conn
            .query_row(
                "SELECT station_callsign, call, substr(start_utc,1,16), coalesce(band,''), upper(coalesce(my_grid,'')), upper(coalesce(my_pota_ref,'')),
                        upper(coalesce(my_wwff_ref,'')), upper(coalesce(my_sota_ref,'')), upper(coalesce(my_sig,'')), upper(coalesce(my_sig_info,'')),
                        wavelog_id, wavelog_account_id, wavelog_station_id, sync_state, deleted_at IS NOT NULL
                 FROM qso WHERE uuid = ?1",
                [u],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?, r.get(11)?, r.get(12)?, r.get(13)?, r.get(14)?)),
            )
            .optional()
            .map_err(e)?;
        let Some(q) = q else { continue };
        if q.14 {
            continue;
        }
        let label = format!("{} {} {}", q.2.replace('T', " "), q.1, q.3);
        if q.0 != loc.0 {
            rep.blocked.push((u.clone(), label, format!("inny znak stacji ({}) niż lokalizacji ({})", q.0, loc.0)));
            continue;
        }
        if g6(&q.4) == g6(&loc.1) && q.5 == loc.2 && q.6 == loc.3 && q.7 == loc.4 && q.9 == loc.6 && (q.8 == loc.5 || loc.5.is_empty()) {
            rep.same.push(label);
            continue;
        }
        match (q.10, q.11, q.12) {
            (Some(id), Some(acc), Some(sid)) => {
                if q.13 == "conflict" {
                    rep.blocked.push((u.clone(), label, "najpierw rozstrzygnij konflikt z Wavelogiem".into()));
                } else if loc.8.is_none()
                    || !conn
                        .query_row("SELECT EXISTS (SELECT 1 FROM location_account WHERE location_id = ?1 AND account_id = ?2)", params![loc_id, acc], |r| r.get::<_, bool>(0))
                        .map_err(e)?
                {
                    rep.blocked.push((u.clone(), label, "nowa lokalizacja nie ma stacji w Wavelogu na koncie tej łączności — usunięta tam, nie miałaby dokąd wrócić".into()));
                } else {
                    remote.push((u.clone(), label, id, acc, sid));
                }
            }
            _ => {
                local_u.push(u.clone());
                rep.local.push(label);
            }
        }
    }
    // odczyt stanu potwierdzeń (i przy próbie, i naprawdę — tuż przed usunięciem)
    let accounts = list_accounts(conn)?;
    let mut clients: HashMap<i64, Option<Client>> = HashMap::new();
    let mut ok_remote: Vec<(String, String, i64, i64)> = Vec::new();
    for (u, label, id, acc, sid) in remote {
        let cl = clients.entry(acc).or_insert_with(|| {
            let a = accounts.iter().find(|a| a.id == acc)?;
            let t = a.token().ok()?;
            Some(Client::new(&a.base_url, &t))
        });
        let Some(cl) = cl.as_ref() else {
            rep.blocked.push((u, label, "konto Waveloga tej łączności jest usunięte albo bez tokenu".into()));
            continue;
        };
        match qsl_state(cl, id, sid) {
            Ok(v) if v.is_empty() => ok_remote.push((u, label, id, acc)),
            Ok(v) => rep.blocked.push((u, label, format!("w Wavelogu: {}", v.join(", ")))),
            Err(x) => rep.blocked.push((u, label, x)),
        }
    }
    rep.wavelog = ok_remote.iter().map(|x| x.1.clone()).collect();
    if dry_run {
        return Ok(rep);
    }
    let nz = |x: &str| (!x.is_empty()).then(|| x.to_string());
    let now = db::now_iso();
    let set_loc = |c: &Connection, u: &str, unlink: bool| -> Result<usize, String> {
        c.execute(
            &format!(
                "UPDATE qso SET my_grid = ?2, my_pota_ref = ?3, my_wwff_ref = ?4, my_sota_ref = ?5, my_sig = ?6, my_sig_info = ?7,
                        updated_at = ?8, sync_version = sync_version + 1{}
                 WHERE uuid = ?1 AND deleted_at IS NULL",
                if unlink {
                    ", wavelog_id = NULL, wavelog_account_id = NULL, wavelog_station_id = NULL, wavelog_snapshot = NULL,
                       sync_state = 'send', sync_error = NULL, sync_conflict = NULL"
                } else {
                    ""
                }
            ),
            params![u, nz(&loc.1), nz(&loc.2), nz(&loc.3), nz(&loc.4), nz(&loc.5), nz(&loc.6), now],
        )
        .map_err(e)
    };
    {
        let tx = conn.transaction().map_err(e)?;
        for u in &local_u {
            rep.done += set_loc(&tx, u, false)?;
        }
        tx.commit().map_err(e)?;
    }
    for (u, label, id, acc) in ok_remote {
        let cl = clients.get(&acc).and_then(|c| c.as_ref()).ok_or("brak klienta Waveloga")?;
        match cl.request("DELETE", &format!("qso/{id}"), None) {
            Ok(r) if r.ok() || r.status == 404 => {
                rep.done += set_loc(conn, &u, true)?;
                eprintln!("przeniesienie: {label} — usunięta w Wavelogu (#{id}), do wysłania na stację lokalizacji {loc_id}");
            }
            Ok(r) => rep.blocked.push((u, label, format!("usunięcie w Wavelogu odrzucone: {}", r.error_text()))),
            Err(x) => rep.blocked.push((u, label, x)),
        }
    }
    Ok(rep)
}

// ---------------------------------------------------------------- uzgadnianie (w transakcji)

/// Powiązanie z łącznością w Wavelogu. Stan zapisywany tylko, gdy łączność nie zmieniła się w oknie od początku
/// przebiegu (ta sama `sync_version`); inaczej „queued” — nowsza zmiana pójdzie w następnym przebiegu.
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

/// Stan wysyłki — tylko gdy łączność nie zmieniła się w oknie od początku przebiegu (patrz `save_link`).
fn set_state(c: &Connection, l: &mut Local, state: &str, err: Option<&str>) -> Result<(), String> {
    c.execute("UPDATE qso SET sync_state = ?2, sync_error = ?3 WHERE id = ?1 AND sync_version = ?4", params![l.id, state, err, l.version])
        .map_err(e)?;
    l.state = state.into();
    Ok(())
}

/// Przed wysyłką: czy łączność jest nadal taka, jak przy uzgadnianiu (okno mogło ją w międzyczasie zmienić albo
/// usunąć — wtedy czeka do następnego przebiegu, który zobaczy nowy stan).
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

/// Kolumna bazy dla pola z porównania (Fields) i wartość do zapisu; None = pole nie do zapisu lokalnie.
fn column_value(k: &str, v: &str) -> Result<Option<(&'static str, Sql)>, String> {
    Ok(Some(match k {
        "start" => ("start_utc", iso_from_key(v).map(Sql::Text).ok_or_else(|| format!("zły czas z Waveloga: {v}"))?),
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

/// Wartości z Waveloga do lokalnej łączności (tylko podane pola) — w bazie i w pamięci (PATCH w tym samym
/// przebiegu liczy różnice z pamięci; bez tego cofnąłby zmianę z Waveloga).
fn apply_remote(c: &Connection, l: &mut Local, keys: &[String], rf: &Fields) -> Result<(), String> {
    for k in keys {
        let v = &rf[k];
        if let Some((col, val)) = column_value(k, v)? {
            c.execute(&format!("UPDATE qso SET {col} = ?2 WHERE id = ?1"), params![l.id, val]).map_err(e)?;
        }
        if let Some(&kk) = INTL_FIELDS.iter().find(|f| **f == k.as_str()) {
            // nowa wartość z Waveloga — wersja ASCII od nowa (stara nie może jej zasłaniać w porównaniu)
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

/// Konflikt do decyzji (kolumna `sync_conflict`): rodzaj, pola (podstawa / tutaj / Wavelog) i stan Waveloga,
/// z którym porównano — rozstrzygnięcie nie potrzebuje ponownego pobierania.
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

/// Zmiany z Waveloga w łączności już powiązanej.
fn reconcile_linked(tx: &Transaction, l: &mut Local, rf: &Fields, rep: &mut Report) -> Result<(), String> {
    if l.deleted {
        // usunięta tutaj: usunięcie pójdzie do Waveloga (queued / error); inaczej — zostawiam i zgłaszam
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
    // zmieniona także tutaj (queued / error / nierozstrzygnięty konflikt): scalanie trójstronne względem podstawy
    let lf = local_fields(l);
    let empty = String::new();
    let mut theirs: Vec<String> = Vec::new(); // zmienione tylko w Wavelogu → tutaj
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
        // podstawa zostaje (następny przebieg policzy od nowa); pola tylko z Waveloga już przeniesione
        let keys: Vec<String> = clash.iter().map(|x| x.0.clone()).collect();
        let msg = format!("zmieniona w obu miejscach — {}", diff_text(&keys, &lf, rf, "tu", "Wavelog"));
        let ex_both = ex("conflict_both", &[&desc(l), &diff_plain(&keys, &lf, rf, "/")]);
        set_conflict(tx, l, &msg, &conflict_json("fields", &clash, Some(rf)))?;
        rep.conflicts.add(ex_both);
        return Ok(());
    }
    // bez sprzeczności: nowa podstawa = stan Waveloga; co zmienione tylko tutaj, pójdzie w PATCH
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
    // pozostałe pola Waveloga (strefy, satelity, DOK, …) do adif_extra; freq_rx z Hz na MHz jak w ADIF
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
    .map_err(|x| format!("dopisanie łączności Wavelog #{rid}: {x}"))?;
    let qid = tx.last_insert_rowid();
    for k in INTL_FIELDS {
        if let Some(a) = to_ascii(&rf[k]) {
            tx.execute(&format!("UPDATE qso SET {k}_ascii = ?2 WHERE id = ?1"), params![qid, a]).map_err(e)?;
        }
    }
    rep.inserted.add(format!("{} {} {} {} [{station_call}]", rf["start"], rf["call"], rf["band"], rf["mode"]));
    Ok(())
}

// ---------------------------------------------------------------- wysyłka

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
            // tylko liczba całkowita w hercach: „14.074” Wavelog czyta jak 14 Hz, a 14.074 w PATCH jak 0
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

/// Lokator → (szerokość, długość) jak `qra2latlong` Waveloga (application/libraries/Qra.php): dopełnienie do 10 znaków
/// („55AA00AA” / „MM00AA” / „55AA” / „MM”) i lewy dolny róg tak dopełnionego pola. Zły lokator — None.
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

/// Dystans krótką drogą w km jak `calc_distance` Waveloga (kosinusy na kuli, mile × 1,609344, zaokrąglenie do 0,1;
/// ten sam lokator — 0). Któryś lokator pusty albo zły — None (Wavelog wtedy też nie liczy).
pub fn wavelog_distance_km(my: &str, dx: &str) -> Option<f64> {
    let (a, b) = (wavelog_latlon(my)?, wavelog_latlon(dx)?);
    let r = f64::to_radians;
    let c = r(a.0).sin() * r(b.0).sin() + r(a.0).cos() * r(b.0).cos() * r(a.1 - b.1).cos();
    let miles = c.acos().to_degrees() * 60.0 * 1.1515;
    let km = miles * 1.609344;
    Some(if km.is_finite() { (km * 10.0).round() / 10.0 } else { 0.0 })
}

fn push_post(c: &Connection, cl: &Client, acc: i64, l: &mut Local, sid: i64, rep: &mut Report) -> Result<(), String> {
    let lf = local_fields(l);
    let mut body = api_body(l, &lf, None);
    body.insert("station_profile_id".into(), json!(sid));
    if let Some(p) = l.tx_pwr {
        body.insert("tx_pwr".into(), json!(p));
    }
    if !l.operator.trim().is_empty() {
        body.insert("operator".into(), json!(l.operator.trim().to_uppercase()));
    }
    // dystans (km) — JSON API go nie liczy, a import ADIF tak (24.11, uwaga sesji QLog); liczony jak w Wavelogu. Tylko przy
    // dopisaniu: PATCH go nie zmienia, GET nie zwraca (do porównań się nie liczy)
    if let Some(d) = wavelog_distance_km(&l.my_grid, l.t.get("grid").map(String::as_str).unwrap_or("")) {
        body.insert("distance".into(), json!(d));
    }
    let r = cl.request("POST", "qso", Some(&Value::Object(body)))?;
    if r.ok() {
        let d = &r.body["data"];
        let rid = num(&d["id"]).ok_or_else(|| format!("{}: Wavelog przyjął, ale nie podał numeru", desc(l)))?;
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
            // wyrównanie wysłane — znacznik zbędny
            c.execute("UPDATE qso SET wavelog_force = NULL WHERE id = ?1", [l.id]).map_err(e)?;
            l.force.clear();
        }
        let mut keys: Vec<String> = diff.into_iter().collect();
        keys.sort();
        check_stored(l, &lf, &keys, &rf, rep);
        rep.patched.add(format!("{}: {}", desc(l), keys.join(", ")));
    } else if r.status == 404 {
        let msg = "zmieniona tutaj, a w Wavelogu usunięta";
        set_conflict(c, l, msg, &conflict_json("deleted_remote", &[], None))?;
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

// ---------------------------------------------------------------- przebieg

/// Postęp przebiegu dla okna: etap („stations”, „download”, „reconcile”, „push”) i licznik (zrobione, wszystkie).
pub type Progress<'a> = &'a dyn Fn(&str, usize, usize);

pub fn sync(conn: &mut Connection, acc_id: i64, dry_run: bool, progress: Progress) -> Result<Report, String> {
    let t0 = std::time::Instant::now();
    let acc = list_accounts(conn)?.into_iter().find(|a| a.id == acc_id).ok_or_else(|| format!("nie ma konta {acc_id}"))?;
    let token = acc.token()?;
    let cl = Client::new(&acc.base_url, &token);
    let mut rep = Report { dry_run, mode: "sync".into(), ..Default::default() };

    eprintln!("konto „{}” ({}): stacje", acc.name, acc.base_url);
    progress("stations", 0, 0);
    if !dry_run {
        create_pending_stations(conn, &acc, &cl, &mut rep)?;
    }
    let acc = list_accounts(conn)?.into_iter().find(|a| a.id == acc_id).ok_or_else(|| format!("nie ma konta {acc_id}"))?;
    let r = cl.request("GET", "station", None)?;
    if !r.ok() {
        return Err(format!("lista stacji: {}", r.error_text()));
    }
    let all_stations: Vec<Value> = r.body["data"].as_array().cloned().unwrap_or_default();
    if all_stations.is_empty() {
        return Err("konto nie ma w Wavelogu żadnej stacji".into());
    }
    // stacja usunięta w Wavelogu (24.11: Marek usunął testową #28) — lokalizacja odpięta z uwagą, nie wysyła już na nią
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
            // kilka tokenów tej stacji: ten jej nie widzi (np. członek wypisany z klubu) — odpięty tylko ten token;
            // ostatni — stacja odpięta od lokalizacji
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
                eprintln!("lokalizacja „{name}” ({lid}): token „{}” nie widzi stacji #{sid} — odpięty", acc.name);
                continue;
            }
            conn.execute(
                "UPDATE location SET wavelog_station_id = NULL, wavelog_patch = 0, wavelog_note = ?2, updated_at = ?3 WHERE id = ?1",
                params![lid, format!("stacja #{sid} usunięta w Wavelogu"), db::now_iso()],
            )
            .map_err(e)?;
            rep.stations_notes.add(ex("station_gone", &[&name, &sid]));
            eprintln!("lokalizacja „{name}” ({lid}): stacji #{sid} nie ma już w Wavelogu — odpięta");
        }
    }
    let (stations, skipped) = select_stations(conn, &acc, &all_stations)?;
    for st in &skipped {
        let si = station_info(st);
        rep.stations_skipped.add(format!("„{}” #{} ({} {})", si.name, si.sid, si.call, si.grid));
    }
    let station_ids: Vec<i64> = stations.iter().filter_map(|x| num(&x["id"])).collect();
    if station_ids.is_empty() {
        return Err(format!(
            "żadna z {} stacji konta nie jest wybrana — ⚙ → Wavelog → „Stacje…” przy koncie (token klubowy: domyślnie tylko stacje odpowiadające lokalizacjom loggera)",
            all_stations.len()
        ));
    }
    let skipped_ids: HashSet<i64> = skipped.iter().filter_map(|x| num(&x["id"])).collect();
    let station_call: HashMap<i64, String> = stations.iter().filter_map(|x| Some((num(&x["id"])?, s(&x["callsign"]).to_uppercase()))).collect();
    eprintln!("łączności ({} stacji)", station_ids.len());
    progress("download", 0, 0);
    let remote = cl.all_qsos(&station_ids, &|n, total| progress("download", n, total))?;
    rep.remote_total = remote.len();

    // IMMEDIATE: blokada zapisu od początku — zapis z okna poczeka (busy_timeout), zamiast unieważnić transakcję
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
    // inne konta tego serwera (także usunięte): numer łączności w Wavelogu jest wspólny dla serwera — łączność powiązana
    // przez inny token (np. drugi token klubu) to ta sama, nie nowa do dopisania (schemat 12)
    let server_accs: HashSet<i64> = {
        let mut st = tx.prepare("SELECT id FROM account WHERE base_url = ?1 AND id <> ?2").map_err(e)?;
        let v = st.query_map(params![acc.base_url, acc_id], |r| r.get(0)).map_err(e)?.collect::<Result<_, _>>().map_err(e)?;
        v
    };
    // tylko do uzgadniania zmian; o usunięciu w Wavelogu rozstrzyga konto, które łączność powiązało (token członka klubu
    // nie widzi cudzych łączności)
    let mut shared: HashMap<i64, usize> = HashMap::new();
    let mut by_wl: HashMap<i64, usize> = HashMap::new();
    let mut cand: HashMap<MatchKey, Vec<usize>> = HashMap::new();
    let mut local_sid: Vec<(usize, i64)> = Vec::new();
    let acc_calls: HashSet<String> = station_call.values().cloned().collect();
    let mut no_station: BTreeMap<String, usize> = BTreeMap::new();
    let mut ambiguous: Vec<(usize, LocKey)> = Vec::new();
    for (i, l) in locals.iter().enumerate() {
        match (l.wl_acc, l.wl_id) {
            // powiązane z pominiętą stacją — poza tym przebiegiem (nie „usunięte w Wavelogu”)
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
                    // kilka możliwych stacji: dopasowanie poniżej; niedopasowana — „bez stacji” (nie zgaduję, gdzie wysłać)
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
        // najbliższa co do sekundy spośród wolnych z minuty ±1 — QLog ma pary w tej samej minucie (FT8), zachłanne
        // „pierwsza wolna” łączyło je na krzyż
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

    // powiązane, których Wavelog już nie ma
    let station_set: HashSet<i64> = station_ids.iter().copied().collect();
    let now = db::now_iso();
    for &i in by_wl.values() {
        let l = &mut locals[i];
        if seen.contains(&l.wl_id.unwrap_or(0)) {
            continue;
        }
        if l.deleted && l.state == "synced" {
            // usunięcie już potwierdzone przez Wavelog — nic do zgłaszania, także gdy stacji już nie ma (24.11: SP0TEST na
            // usuniętej potem stacji #28 liczyła się jako „na stacjach spoza konta”)
        } else if !station_set.contains(&l.wl_station.unwrap_or(-1)) {
            // stacji konto nie widzi — czekające usunięcie też tu (nie da się go potwierdzić)
            rep.foreign_station.add(desc(l));
        } else if l.deleted {
            set_state(&tx, l, "synced", None)?;
        } else if l.state == "synced" {
            tx.execute("UPDATE qso SET deleted_at = ?2, updated_at = ?2 WHERE id = ?1", params![l.id, now]).map_err(e)?;
            l.deleted = true;
            rep.remote_deleted.add(desc(l));
        } else {
            let msg = "usunięta w Wavelogu, a zmieniona tutaj";
            set_conflict(&tx, l, msg, &conflict_json("deleted_remote", &[], None))?;
            rep.conflicts.add(ex("deleted_remote_changed_here", &[&desc(l)]));
        }
    }

    // niepowiązane lokalne na stacjach konta: do wysłania, do decyzji (stan zapisany — lista w oknie) albo wyłączone
    let mut posts: Vec<(usize, i64)> = Vec::new();
    for &(i, sid) in &local_sid {
        if claimed.contains(&i) {
            continue;
        }
        // stacja z kilkoma tokenami: łączność innego operatora wyśle (i oceni) jego token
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
                    let msg = "oznaczona jako wysłana, a w Wavelogu jej nie ma";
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
    // zmiany i usunięcia powiązanych; nieudane wcześniej („error”) — ponownie
    let mine = |l: &Local| {
        l.wl_acc == Some(acc_id) && l.wl_id.is_some() && matches!(l.state.as_str(), "queued" | "error")
            && !l.wl_station.is_some_and(|s| skipped_ids.contains(&s))
    };
    let patches: Vec<usize> = (0..locals.len()).filter(|&i| mine(&locals[i]) && !locals[i].deleted).collect();
    let deletes: Vec<usize> = (0..locals.len()).filter(|&i| mine(&locals[i]) && locals[i].deleted).collect();
    rep.plan_post = posts.len();
    rep.plan_patch = patches.len();
    rep.plan_delete = deletes.len();

    eprintln!("uzgadnianie w transakcji: {:.2} s", t_tx.elapsed().as_secs_f64());
    if dry_run {
        tx.rollback().map_err(e)?;
        rep.seconds = t0.elapsed().as_secs_f64();
        return Ok(rep);
    }
    tx.commit().map_err(e)?;

    // wysyłka — każda łączność osobno zapisana; błąd połączenia przerywa (reszta poczeka do następnego razu);
    // łączność zmieniona w oknie po uzgadnianiu — pominięta w tym przebiegu
    let n = posts.len() + patches.len() + deletes.len();
    if n > 0 {
        eprintln!("wysyłka: {} nowych, {} zmian, {} usunięć", posts.len(), patches.len(), deletes.len());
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

// ---------------------------------------------------------------- sama wysyłka (po zapisie w oknie)

/// Stacje konta ↔ lokalizacje z ostatniej pełnej synchronizacji (bez pytania Waveloga).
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

/// Stacje z kilkoma tokenami (schemat 12): numer stacji → (konto, operator konta, czy konto główne lokalizacji). Tylko
/// tokeny tego samego właściciela na tym serwerze co `acc` (numery stacji są właściciela), bez usuniętych.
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

/// Którym tokenem wysłać nową łączność na stację: tokenem jej operatora (członek klubu — Wavelog i tak wpisze jego znak),
/// inaczej kontem głównym lokalizacji (zwykle oficer — zostawia operatora z programu), inaczej pierwszym. None — stacja
/// bez powiązań (wtedy decyduje dotychczasowa reguła: konto, które ją widzi).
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

/// Sama wysyłka: nowe, zmienione i usunięte łączności konta — bez pobierania całego logu (to robi `sync`). Wymaga
/// pierwszej pełnej synchronizacji (powiązanie lokalizacji ze stacjami). Przed wysłaniem zmiany odczytuje z Waveloga
/// tę jedną łączność: zmieniona tam — scalanie trójstronne jak w `sync` (konflikt zamiast nadpisania), usunięta tam —
/// konflikt. Bez połączenia: nic nie zmienia w stanach, `interrupted` — okno ponowi później.
/// Stanów „hold” / „missing” nie ustala (to wymaga pełnego porównania z Wavelogiem).
pub fn push(conn: &mut Connection, acc_id: i64, progress: Progress) -> Result<Report, String> {
    let t0 = std::time::Instant::now();
    let acc = list_accounts(conn)?.into_iter().find(|a| a.id == acc_id).ok_or_else(|| format!("nie ma konta {acc_id}"))?;
    let mut rep = Report { mode: "push".into(), ..Default::default() };
    // nowe lokalizacje z okna: stacja w Wavelogu zaraz po zapisie (bez sieci — w następnym przebiegu)
    if has_pending_stations(conn, acc_id)? {
        let token = acc.token()?;
        create_pending_stations(conn, &acc, &Client::new(&acc.base_url, &token), &mut rep)?;
    }
    let acc = list_accounts(conn)?.into_iter().find(|a| a.id == acc_id).ok_or_else(|| format!("nie ma konta {acc_id}"))?;
    if acc.last_sync.is_none() {
        return Ok(rep); // jeszcze bez pierwszej synchronizacji — nie wiadomo, która lokalizacja to która stacja
    }
    let mut loc_station = account_loc_station(conn, acc_id)?;
    // jawny wybór stacji: niewybrane bez wysyłki (domyślny wybór tokenu klubowego wynika z powiązań lokalizacji)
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
        return Ok(rep); // nic do wysłania — bez sieci też bez błędu
    }
    let token = acc.token()?;
    let cl = Client::new(&acc.base_url, &token);
    eprintln!("konto „{}”: sama wysyłka — {} nowych, {} zmian, {} usunięć", acc.name, posts.len(), patches.len(), deletes.len());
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
                let msg = "zmieniona tutaj, a w Wavelogu usunięta";
                set_conflict(conn, l, msg, &conflict_json("deleted_remote", &[], None))?;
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
                // zmieniona też w Wavelogu od ostatniej synchronizacji — scalanie albo konflikt, jak w pełnym przebiegu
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

// ---------------------------------------------------------------- decyzje

/// Łączności do decyzji (konflikty, „wysłane według QLoga”, a w Wavelogu brak, nigdy niewysłane z importu) i błędy.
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
    /// powiązana z łącznością w Wavelogu (błąd zmiany / usunięcia — nie da się „nie wysyłać”)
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

/// Decyzja dla wybranych łączności — wszystkie albo żadna (łączność w innym stanie, niż wymaga decyzja = błąd):
///   send        — wyślij (missing / hold / off / error bez powiązania; także z importu)
///   off         — nie wysyłaj (missing / hold / local / send / error bez powiązania)
///   keep_mine   — konflikt pól: zostaje wersja stąd, pójdzie do Waveloga
///   take_remote — konflikt pól: wersja z Waveloga
///   send_again  — usunięta w Wavelogu, a zmieniona tutaj: wyślij jako nową
///   delete_here — usunięta w Wavelogu, a zmieniona tutaj: usuń też tutaj
/// Każda decyzja podbija `sync_version` (przebieg w toku jej nie nadpisze).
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
        let Some((id, state, wl_id, cj)) = row else { return Err(format!("nie ma łączności {u} (albo jest usunięta)")) };
        let cj: Value = cj.as_deref().and_then(|x| serde_json::from_str(x).ok()).unwrap_or(Value::Null);
        let kind = cj["kind"].as_str().unwrap_or("");
        let bad = || format!("łączność {u}: decyzja „{action}” nie pasuje do stanu „{state}”{}", if kind.is_empty() { String::new() } else { format!(" ({kind})") });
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
                let remote: Fields = serde_json::from_value(cj["remote"].clone()).map_err(|x| format!("łączność {u}: zapis konfliktu: {x}"))?;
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
                // nowa podstawa = stan Waveloga z chwili konfliktu; różnice (moje pola) pójdą w PATCH, a jeśli Wavelog
                // od tego czasu znów się zmienił — następny przebieg scali albo zgłosi ponownie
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
            _ => return Err(format!("nieznana decyzja: {action}")),
        }
    }
    tx.commit().map_err(e)?;
    Ok(uuids.len())
}

#[cfg(test)]
mod tests {
    #[test]
    fn dystans_jak_wavelog() {
        use super::wavelog_distance_km as d;
        // wzorzec: calc_distance(qra2latlong(…), "K") z Waveloga (dev, PHP 8.5 w kontenerze), 24.11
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
    fn przyklady_klucz_i_tekst() {
        let s = ex("linked", &[&"„Dom” #5 (SQ8BWM KO11EG)", &16]);
        assert!(s.starts_with('\u{1f}'));
        assert_eq!(ex_text(&s), "„Dom” #5 (SQ8BWM KO11EG) → lokalizacja 16");
        assert_eq!(ex_text("zwykły tekst"), "zwykły tekst");
        assert_eq!(ex_text(&ex("nieznany", &[&1, &"a"])), "nieznany 1 a", "klucz spoza listy — nie ginie");
    }

    /// Wzorce w Ruście (wiersz poleceń) i w pl.js (okno) — te same; każdy klucz z EX_PL ma wersję angielską.
    #[test]
    fn wzorce_zgodne_z_oknem() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../frontend/i18n");
        let pl = std::fs::read_to_string(dir.join("pl.js")).unwrap();
        let en = std::fs::read_to_string(dir.join("en.js")).unwrap();
        for (k, v) in EX_PL {
            assert!(pl.contains(&format!("\"sync.ex.{k}\": \"{v}\",")), "pl.js: sync.ex.{k} inny niż w EX_PL");
            assert!(en.contains(&format!("\"sync.ex.{k}\": \"")), "en.js: brak sync.ex.{k}");
        }
    }
}
