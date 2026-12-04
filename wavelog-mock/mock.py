#!/usr/bin/env python3
"""Wavelog REST API v2 mock — for testing the logger's sync without touching a real server.

Reproduces the behaviour of the Wavelog code (master ca2ed3d, 7.11.2026; specification of 19.11.2026), traps included:
- Authorization: Bearer wl2_…; scopes <resource>:read|write|delete; GET /api/v2/token needs no scope,
- GET /api/v2/station (all of the user's stations, no paging),
- POST /api/v2/station (like Station_resource::create in dev 23.11: name, callsign, dxcc, cq, itu required → 400;
  identical → 409; club token below officer (level 9) → 403 insufficient_club_permission; the new one is NOT added to
  a logbook),
- GET /api/v2/logbook, PATCH /api/v2/logbook/{id} {station_ids: [...]} (full list; club — officer only too),
- PATCH /api/v2/station/{id} (name, city, …; club — officer only),
- GET /api/v2/qso?format=adif: ascending by id, {exported, lastfetchedid, adif} with upload/confirmation fields
  (lotw_qsl_sent, qrzcom_qso_upload_status… — set in the mock through /__test/edit); /__test/noadif — server without
  ADIF (400),
- GET /api/v2/qso: station_id (list), callsign, qso_since/qso_until, since_id, page/per_page (max 5000, default 50),
  JSON order: qso_date DESC, id DESC; meta: page, per_page, count, total, total_pages, has_more,
- POST /api/v2/qso: a single QSO from top-level fields + station_profile_id → 201 with the QSO;
  duplicate (callsign, minute, band, main mode, station) → 400 validation_error WITHOUT the existing id,
  freq: integer / digit string = Hz; a string with a dot ("14.074") is read as Hz (14 Hz — a trap),
  my_* and station_callsign always from the station,
- PATCH /api/v2/qso/{id}: only the given fields; freq as a JSON float → 0 (a trap),
  changing qso_date+time_on sets time_off = time_on if time_off is not given,
- DELETE /api/v2/qso/{id}: hard delete, 204,
- rate limit (option --limit N): N requests per 60 s per token and resource → 429 + Retry-After.

Test control (no token): POST /__test/reset|seed|edit|delete|fail, GET /__test/state, GET /__test/log.

- club token of a member below officer (club_level < 9, member=CALL — the token's creator): like Qso_resource in dev
  (since 3.1): list and single QSO only with OPERATOR = member (someone else's → 404), POST always with operator member;
  officer's club token: operator from the program, empty or equal to the station callsign → member,

Run: mock.py --port 18080 --token wl2_<40 hex>=SQ8BWM:1[:scopes,…,club_level=5,member=SQ8BWA] [--limit 10]
"""
import argparse, json, re, threading, time
from collections import defaultdict, deque
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import urlparse, parse_qs

LOCK = threading.Lock()
STATE = {"stations": [], "qsos": [], "next_id": 1, "next_station": 1, "logbooks": []}
TOKENS = {}          # token -> {"owner", "user_id", "scopes"}
# /lookup: the server's callbook (like HamQTH through Wavelog); HamQTH default image — to be filtered out by the logger
CALLBOOK = {
    "SP9JMP": {"callsign": "SP9JMP", "name": "Janek", "city": "Kraków", "gridsquare": "KN09XX", "cqz": "15", "ituz": "28",
               "email": "sp9jmp@example.org", "image": "https://www.hamqth.com/userfiles/s/sp/sp9jmp.jpg"},
    "SQ5RJA": {"callsign": "SQ5RJA", "name": "Rysiek", "city": "Łódź", "gridsquare": "JO91RS", "cqz": "15", "ituz": "28",
               "image": "https://www.hamqth.com/images/default/hexbeam1.png"},
}
LIMIT = None         # requests per WINDOW s per (token, resource)
WINDOW = 60
CALLS = defaultdict(deque)
LOOKUPS = []         # callsigns from /lookup (tests the logger's result cache)
LOG = []             # (method, path, status) — checked by tests

QSO_FIELDS = ["call", "band", "band_rx", "rst_sent", "rst_rcvd", "gridsquare", "name", "comment", "notes", "qth", "prop_mode",
              "sat_name", "sat_mode", "sota_ref", "pota_ref", "wwff_ref", "iota", "sig", "sig_info", "darc_dok", "state", "cnty",
              "cqz", "ituz", "qsl_via", "qsl_sent", "qsl_sent_via", "email", "srx", "stx", "srx_string", "stx_string", "operator"]
QSL_ADIF = ["qsl_sent", "qsl_rcvd", "lotw_qsl_sent", "lotw_qsl_rcvd", "eqsl_qsl_sent", "eqsl_qsl_rcvd", "qrzcom_qso_upload_status",
            "clublog_qso_upload_status", "hrdlog_qso_upload_status", "dcl_qsl_sent", "dcl_qsl_rcvd"]
SUBMODES = {"USB": "SSB", "LSB": "SSB", "FT4": "MFSK", "JS8": "MFSK", "Q65": "MFSK", "FST4": "MFSK"}
CALL_RX = re.compile(r"^[A-Z0-9/-]{1,30}$")


def api_error(code, message, status, details=None):
    e = {"error": {"code": code, "message": message}}
    if details is not None:
        e["error"]["details"] = details
    return status, e


def fmt_qso(q):
    out = {"id": q["id"], "station_id": q["station_id"], "qso_date": q["qso_date"], "mode": q["mode"],
           "submode": q.get("submode") or "", "freq": str(q.get("freq") or 0), "freq_rx": str(q.get("freq_rx") or 0),
           "qslsdate": q.get("qslsdate")}
    for f in QSO_FIELDS:
        out[f] = q.get(f)
    return out


def parse_freq(v, from_json_float_patch=False):
    """Like Logbook_model::parse_frequency: only int or string; a JSON float in PATCH → 0."""
    if from_json_float_patch and isinstance(v, float):
        return 0
    if isinstance(v, bool) or v is None:
        return 0
    if isinstance(v, int):
        return v
    s = str(v).strip().upper()
    m = re.match(r"^([0-9.]+)\s*([KMG]?)", s)
    if not m:
        return 0
    num, suf = float(m.group(1)), m.group(2)
    mult = {"": 1, "K": 1e3, "M": 1e6, "G": 1e9}[suf]
    return int(num * mult)   # "14.074" without a suffix = 14 Hz (a trap from the real Wavelog)


def norm_date(d, t):
    d = str(d).replace("-", "")
    t = str(t).replace(":", "")
    if not re.match(r"^\d{8}$", d) or not re.match(r"^\d{4}(\d{2})?$", t):
        return None
    t = t + "00" if len(t) == 4 else t
    return f"{d[:4]}-{d[4:6]}-{d[6:8]} {t[:2]}:{t[2:4]}:{t[4:6]}"


class H(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def send(self, status, body=None, headers=None):
        data = b"" if body is None else json.dumps(body).encode()
        self.send_response(status)
        if body is not None:
            self.send_header("Content-Type", "application/json")
        for k, v in (headers or {}).items():
            self.send_header(k, v)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)
        LOG.append((self.command, urlparse(self.path).path, status))

    def body(self):
        n = int(self.headers.get("Content-Length") or 0)
        raw = self.rfile.read(n) if n else b""
        if not raw:
            return {}
        return json.loads(raw)

    def do_GET(self): self.route()
    def do_POST(self): self.route()
    def do_PATCH(self): self.route()
    def do_DELETE(self): self.route()
    def do_PUT(self): self.route()

    def route(self):
        u = urlparse(self.path)
        path = re.sub(r"^/index\.php", "", u.path).rstrip("/")
        q = {k: v[0] for k, v in parse_qs(u.query).items()}
        if path.startswith("/__test"):
            return self.test_control(path, q)
        if not path.startswith("/api/v2"):
            return self.send(404, {"error": {"code": "not_found", "message": "not found"}})
        parts = path[len("/api/v2"):].strip("/").split("/") if path != "/api/v2" else []
        resource = parts[0] if parts else ""
        if resource in ("", "status"):
            return self.send(200, {"data": {"name": "Wavelog API (mock)", "status": "ok"}, "meta": {}})
        # authentication
        m = re.match(r"^Bearer\s+(\S+)$", self.headers.get("Authorization", ""), re.I)
        token = m.group(1) if m else self.headers.get("X-API-Key")
        if not token:
            return self.send(*api_error("unauthorized", "Missing API token", 401))
        if not re.match(r"^wl2_[0-9a-f]{40}$", token) or token not in TOKENS:
            return self.send(*api_error("invalid_token", "Invalid or revoked token", 401))
        tok = TOKENS[token]
        # rate limit
        if LIMIT:
            key = (token, resource)
            now = time.time()
            dq = CALLS[key]
            while dq and now - dq[0] > WINDOW:
                dq.popleft()
            if len(dq) >= LIMIT:
                retry = int(WINDOW - (now - dq[0])) + 1
                return self.send(429, {"error": {"code": "rate_limited", "message": "Rate limit exceeded", "details": {"retry_after": retry}}},
                                 {"Retry-After": str(retry)})
            dq.append(now)
        if resource == "token":
            return self.send(200, {"data": {"id": 1, "name": "test", "owner": tok["owner"], "user_id": tok["user_id"],
                                            "scopes": tok["scopes"], "expires_at": None}, "meta": {}})
        method = self.command
        # /__test/fail: a server error for this method on QSOs (a move: refused upload, failed deletion)
        if resource == "qso" and STATE.get("fail", {}).get(method):
            return self.send(*api_error("server_error", f"Simulated failure of {method}", 500))
        need = {"GET": "read", "DELETE": "delete"}.get(method, "write")
        if resource not in ("qso", "station", "lookup", "logbook"):
            return self.send(*api_error("not_found", "Unknown resource", 404))
        if method == "PUT" or (resource == "qso" and method == "POST" and len(parts) > 1):
            return self.send(405, {"error": {"code": "method_not_allowed", "message": "Method not allowed"}}, {"Allow": "GET, POST, PATCH, DELETE"})
        scope = f"{resource}:{need}"
        if scope not in tok["scopes"]:
            return self.send(*api_error("insufficient_scope", "Token lacks scope", 403, {"required_scope": scope}))
        with LOCK:
            mine = [s for s in STATE["stations"] if s["user_id"] == tok["user_id"]]
            mine_ids = {s["id"] for s in mine}
            if resource == "lookup":            # like Lookup_resource.php: always 200; callbook — from CALLBOOK or an error
                call = (q.get("callsign") or "").upper()
                if not call:
                    return self.send(*api_error("bad_request", "callsign required", 400))
                LOOKUPS.append(call)
                cb = CALLBOOK.get(call)
                d = {"callsign": call, "dxcc": "Poland", "dxcc_id": 269, "dxcc_flag": "🇵🇱", "dxcc_cqz": 15, "dxcc_ituz": 28, "cont": "EU",
                     "lotw_member": 5 if cb else False, "name": "", "gridsquare": "", "location": "", "bearing": "", "suffix_slash": None,
                     "call_worked": False}
                if q.get("callbook") == "true":
                    d["callbook"] = dict(cb, source="HamQTH", error="") if cb else {"error": f"Not found: {call}", "gridsquare": "", "geoloc": ""}
                return self.send(200, {"data": d, "meta": {"detail": "full"}})
            club = tok.get("club_level")
            officer_only = lambda: api_error("insufficient_club_permission", "This operation requires clubstation permission level 9", 403,
                                             {"required_level": 9, "granted_level": club})
            if resource == "station":
                if method == "GET" and len(parts) == 1:
                    return self.send(200, {"data": mine, "meta": {"count": len(mine)}})
                if method == "POST" and len(parts) == 1:
                    if club is not None and club < 9:
                        return self.send(*officer_only())
                    b = self.body()
                    miss = [k for k in ("name", "callsign", "dxcc", "cq", "itu") if b.get(k) in (None, "")]
                    if miss:
                        return self.send(*api_error("validation_error", "Missing required field(s): " + ", ".join(miss), 400, {"missing": miss}))
                    keys = ("callsign", "gridsquare", "pota", "wwff", "sota", "sig", "sig_info")
                    norm = lambda x: tuple(str(x.get(k) or "").upper() for k in keys)
                    if any(norm(x) == norm(b) and x["name"] == b["name"] for x in mine):
                        return self.send(*api_error("conflict", "An identical station location already exists", 409))
                    sid = max([x["id"] for x in STATE["stations"]] + [0]) + 1
                    new = {"id": sid, "user_id": tok["user_id"], "uuid": f"s{sid}", "name": b["name"], "callsign": str(b["callsign"]).upper(),
                           "gridsquare": str(b.get("gridsquare") or "").upper(), "city": b.get("city") or "", "dxcc": int(b["dxcc"]),
                           "cq": int(b["cq"]), "itu": int(b["itu"]), "pota": b.get("pota"), "wwff": b.get("wwff"), "sota": b.get("sota") or "",
                           "sig": b.get("sig"), "sig_info": b.get("sig_info"), "power": None, "active": not any(x.get("active") for x in mine)}
                    STATE["stations"].append(new)
                    return self.send(201, {"data": new, "meta": {}}, {"Location": f"/api/v2/station/{sid}"})
                if method == "PATCH" and len(parts) == 2:
                    if club is not None and club < 9:
                        return self.send(*officer_only())
                    stn = next((x for x in mine if str(x["id"]) == parts[1]), None)
                    if not stn:
                        return self.send(*api_error("not_found", "Station not found", 404))
                    b = self.body()
                    for k in ("name", "city", "gridsquare", "pota", "wwff", "sota", "sig", "sig_info"):
                        if k in b:
                            stn[k] = b[k]
                    return self.send(200, {"data": stn, "meta": {}})
                return self.send(*api_error("method_not_allowed", "not in mock", 405))
            if resource == "logbook":
                if club is not None and club < 9:
                    return self.send(*officer_only())
                lbs = [x for x in STATE["logbooks"] if x["user_id"] == tok["user_id"]]
                fmt = lambda x: {"id": x["id"], "name": x["name"], "active": x["active"], "station_ids": list(x["station_ids"])}
                if method == "GET" and len(parts) == 1:
                    return self.send(200, {"data": [fmt(x) for x in lbs], "meta": {}})
                lb = next((x for x in lbs if len(parts) > 1 and str(x["id"]) == parts[1]), None)
                if not lb:
                    return self.send(*api_error("not_found", "Logbook not found", 404))
                if method == "PATCH":
                    ids = self.body().get("station_ids")
                    if not isinstance(ids, list) or any(i not in mine_ids for i in ids):
                        return self.send(*api_error("validation_error", "station_ids must be your station ids", 400))
                    lb["station_ids"] = list(ids)
                    return self.send(200, {"data": fmt(lb), "meta": {}})
                return self.send(*api_error("method_not_allowed", "not in mock", 405))
            # --- qso ---
            # a club member below officer sees and changes only their own QSOs (Qso_resource: is_restricted_club_member)
            self.only_op = tok.get("member") if club is not None and club < 9 else None
            self.tok = tok
            if method == "GET" and len(parts) == 1:
                return self.list_qsos(q, mine_ids)
            if method == "GET":
                rec = self.find(parts[1], mine_ids)
                return self.send(200, {"data": fmt_qso(rec), "meta": {}}) if rec else self.send(*api_error("not_found", "QSO not found", 404))
            if method == "POST":
                return self.create(self.body(), mine)
            if method == "PATCH":
                rec = self.find(parts[1], mine_ids)
                if not rec:
                    return self.send(*api_error("not_found", "QSO not found", 404))
                return self.patch(rec, self.body())
            if method == "DELETE":
                rec = self.find(parts[1], mine_ids)
                if not rec:
                    return self.send(*api_error("not_found", "QSO not found", 404))
                STATE["qsos"].remove(rec)
                return self.send(204)

    def find(self, sid, mine_ids):
        if not str(sid).isdigit():
            return None
        op = getattr(self, "only_op", None)
        return next((x for x in STATE["qsos"] if x["id"] == int(sid) and x["station_id"] in mine_ids
                     and (op is None or str(x.get("operator") or "").upper() == op.upper())), None)

    def list_qsos(self, q, mine_ids):
        ids = mine_ids
        if q.get("station_id"):
            want = [x.strip() for x in q["station_id"].split(",")]
            if any(not w.isdigit() for w in want):
                return self.send(*api_error("validation_error", "station_id must be numeric", 400))
            want = {int(w) for w in want}
            if not want <= mine_ids:
                return self.send(*api_error("forbidden", "station_id does not belong to the API key owner", 403))
            ids = want
        rows = [x for x in STATE["qsos"] if x["station_id"] in ids]
        if getattr(self, "only_op", None):
            rows = [x for x in rows if str(x.get("operator") or "").upper() == self.only_op.upper()]
        if q.get("callsign"):
            rows = [x for x in rows if x["call"].upper() == q["callsign"].upper()]
        if q.get("since_id"):
            rows = [x for x in rows if x["id"] > int(q["since_id"])]
        if q.get("qso_since"):
            rows = [x for x in rows if x["qso_date"][:10] >= q["qso_since"]]
        if q.get("qso_until"):
            rows = [x for x in rows if x["qso_date"][:10] <= q["qso_until"]]
        fmt = q.get("format") or "json"
        if fmt not in ("json", "adif") or (fmt == "adif" and STATE.get("noadif")):
            return self.send(*api_error("validation_error", f'Unknown format "{fmt}". Allowed: json', 400))
        if fmt == "adif":   # like respond_qsos: ascending by id, lastfetchedid = the highest id
            rows.sort(key=lambda x: x["id"])
            per = min(int(q.get("per_page") or 1000), 5000)
            chunk = rows[:per]
            f = lambda k, v: f"<{k.upper()}:{len(str(v))}>{v}\r\n"
            adif = "<ADIF_VER:5>3.1.4\r\n<EOH>\r\n" + "".join(
                f("call", x["call"]) + f("qso_date", x["qso_date"][:10].replace("-", "")) + f("band", x.get("band") or "") +
                "".join(f(k, x[k]) for k in QSL_ADIF if x.get(k)) + "<EOR>\r\n" for x in chunk)
            last = max([int(q.get("since_id") or 0)] + [x["id"] for x in chunk])
            return self.send(200, {"data": {"exported": len(chunk), "lastfetchedid": last, "adif": adif if chunk else None},
                                   "meta": {"per_page": per, "count": len(chunk), "total": len(rows)}})
        rows.sort(key=lambda x: (x["qso_date"], x["id"]), reverse=True)
        per = min(int(q.get("per_page") or 50), 5000)
        page = max(int(q.get("page") or 1), 1)
        chunk = rows[(page - 1) * per: page * per]
        total = len(rows)
        return self.send(200, {"data": [fmt_qso(x) for x in chunk],
                               "meta": {"page": page, "per_page": per, "count": len(chunk), "total": total,
                                        "total_pages": (total + per - 1) // per, "has_more": page * per < total}})

    def create(self, b, mine):
        sid = b.get("station_profile_id")
        st = next((s for s in mine if str(s["id"]) == str(sid)), None)
        if st is None:
            return self.send(*api_error("forbidden", "station_profile_id does not belong to the API key owner", 403))
        if "qsos" in b:
            return self.send(*api_error("validation_error", "bulk not implemented in mock", 400))
        missing = [f for f in ("call", "band", "mode", "qso_date", "time_on") if not b.get(f)]
        if missing:
            return self.send(*api_error("validation_error", "Missing required fields", 400, {"missing": missing}))
        dt = norm_date(b["qso_date"], b["time_on"])
        if not dt:
            return self.send(*api_error("validation_error", "Invalid date/time", 400))
        call = str(b["call"]).upper()
        mode = str(b["mode"]).upper()
        main = SUBMODES.get(mode, mode)
        sub = b.get("submode") or (mode if main != mode else "")
        band = str(b["band"]).lower()
        for x in STATE["qsos"]:
            if (x["station_id"] == st["id"] and x["call"].upper() == call and x["qso_date"][:16] == dt[:16]
                    and x["band"].lower() == band and x["mode"] == main):
                return self.send(*api_error("validation_error", "QSO could not be imported", 400,
                                            {"critical": [], "validation": [], "duplicate": [f"Duplicate for {call}"]}))
        rec = {"id": STATE["next_id"], "station_id": st["id"], "call": call, "qso_date": dt, "band": band,
               "mode": main, "submode": sub, "freq": parse_freq(b.get("freq")) if b.get("freq") is not None else 0,
               "time_off": norm_date(b.get("qso_date_off") or b["qso_date"], b["time_off"]) if b.get("time_off") else dt,
               "station_callsign": st["callsign"], "my_gridsquare": st["gridsquare"], "my_pota_ref": st.get("pota"),
               "my_wwff_ref": st.get("wwff"), "my_sig": st.get("sig"), "my_sig_info": st.get("sig_info"),
               "tx_pwr": b.get("tx_pwr", st.get("power")), "operator": b.get("operator") or st["callsign"]}
        for f in QSO_FIELDS:
            if f not in ("call", "band") and f in b:
                rec[f] = b[f]
        # force_club_operator: club token — empty operator or equal to the station callsign → the token's creator; member → always them
        member = getattr(self, "tok", {}).get("member")
        if member:
            if not rec.get("operator") or str(rec["operator"]).upper() == st["callsign"].upper():
                rec["operator"] = member
            if getattr(self, "only_op", None):
                rec["operator"] = member
        if "distance" in b:   # like Wavelog: import takes the number; JSON GET does not return it (only the ADIF list and the mock state)
            rec["distance"] = b["distance"]
        STATE["next_id"] += 1
        STATE["qsos"].append(rec)
        return self.send(201, {"data": fmt_qso(rec), "meta": {}}, {"Location": f"/api/v2/qso/{rec['id']}"})

    def patch(self, rec, b):
        if not b:
            return self.send(*api_error("validation_error", "Empty body", 400))
        if ("qso_date" in b) != ("time_on" in b):
            return self.send(*api_error("validation_error", "qso_date and time_on must be sent together", 400))
        if "call" in b and not CALL_RX.match(str(b["call"])):
            return self.send(*api_error("validation_error", "Invalid callsign", 400, {"field": "call"}))
        if "qso_date" in b:
            dt = norm_date(b["qso_date"], b["time_on"])
            if not dt:
                return self.send(*api_error("validation_error", "Invalid date/time", 400))
            rec["qso_date"] = dt
            rec["time_off"] = norm_date(b.get("qso_date_off") or b["qso_date"], b["time_off"]) if b.get("time_off") else dt
        if "freq" in b:
            rec["freq"] = parse_freq(b["freq"], from_json_float_patch=True)
        if "mode" in b:
            mode = str(b["mode"])          # case unchanged (as in Wavelog)
            main = SUBMODES.get(mode, mode)
            rec["mode"], rec["submode"] = main, (mode if main != mode else "")
        if "tx_pwr" in b:
            rec["tx_pwr"] = b["tx_pwr"]
        for f in QSO_FIELDS:
            if f in b and f != "band" or f == "band" and "band" in b:
                rec[f] = b[f] if f != "call" else str(b[f]).upper()
        return self.send(200, {"data": fmt_qso(rec), "meta": {}})

    def test_control(self, path, q):
        with LOCK:
            if path == "/__test/state":
                return self.send(200, STATE)
            if path == "/__test/lookups":
                return self.send(200, {"lookups": LOOKUPS})
            if path == "/__test/log":
                return self.send(200, {"log": LOG[-int(q.get("n") or 200):]})
            b = self.body()
            if path == "/__test/reset":
                STATE.update({"stations": [], "qsos": [], "next_id": 1, "next_station": 1, "logbooks": []}); LOG.clear(); CALLS.clear()
                return self.send(200, {"ok": True})
            if path == "/__test/seed":          # {"stations":[...], "qsos":[...]} — fields as in Wavelog
                for s in b.get("stations", []):
                    STATE["stations"].append(s)
                for lb in b.get("logbooks", []):      # {"id", "user_id", "name", "active", "station_ids"}
                    STATE["logbooks"].append(lb)
                for x in b.get("qsos", []):          # with "id" (a /__test/state dump) the id is kept — links survive a restart
                    x = dict(x)
                    if "id" not in x:
                        x["id"] = STATE["next_id"]
                    STATE["next_id"] = max(STATE["next_id"], x["id"] + 1)
                    STATE["qsos"].append(x)
                return self.send(200, {"stations": len(STATE["stations"]), "qsos": len(STATE["qsos"]), "next_id": STATE["next_id"]})
            if path == "/__test/edit":          # {"id":…, fields…} — a change "in Wavelog" without a trace (like the real one)
                rec = next((x for x in STATE["qsos"] if x["id"] == b["id"]), None)
                if not rec:
                    return self.send(404, {"ok": False})
                rec.update({k: v for k, v in b.items() if k != "id"})
                return self.send(200, {"ok": True})
            if path == "/__test/delstation":   # deleting a station in Wavelog (through the web UI) — together with its QSOs
                STATE["stations"] = [x for x in STATE["stations"] if x["id"] != b["id"]]
                STATE["qsos"] = [x for x in STATE["qsos"] if x["station_id"] != b["id"]]
                return self.send(200, {"ok": True})
            if path == "/__test/fail":          # {"method": "POST"|"DELETE"|…, "on": bool}
                STATE.setdefault("fail", {})[b["method"]] = bool(b.get("on", True))
                return self.send(200, {"ok": True})
            if path == "/__test/noadif":
                STATE["noadif"] = bool(b.get("on", True))
                return self.send(200, {"ok": True})
            if path == "/__test/delete":
                STATE["qsos"] = [x for x in STATE["qsos"] if x["id"] not in set(b["ids"])]
                return self.send(200, {"ok": True})
        return self.send(404, {"ok": False})


def main():
    global LIMIT, WINDOW
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", type=int, default=18080)
    ap.add_argument("--token", action="append", default=[], help="wl2_…=CALL:user_id[:comma-separated scopes]")
    ap.add_argument("--limit", type=int, default=None)
    ap.add_argument("--window", type=int, default=60, help="rate limit window in seconds")
    a = ap.parse_args()
    LIMIT, WINDOW = a.limit, a.window
    for t in a.token:
        tok, rest = t.split("=", 1)
        parts = rest.split(":", 2)   # scopes contain colons themselves (qso:read,…)
        scopes = parts[2].split(",") if len(parts) > 2 else ["qso:read", "qso:write", "qso:delete", "station:read"]
        club = next((int(x.split("=")[1]) for x in scopes if x.startswith("club_level=")), None)   # club token: member level
        member = next((x.split("=")[1].upper() for x in scopes if x.startswith("member=")), None)   # creator of the club token
        TOKENS[tok] = {"owner": parts[0], "user_id": int(parts[1]), "scopes": [x for x in scopes if "=" not in x], "club_level": club,
                       "member": member}
    srv = ThreadingHTTPServer(("127.0.0.1", a.port), H)
    print(f"Wavelog mock at http://127.0.0.1:{a.port}", flush=True)
    srv.serve_forever()


if __name__ == "__main__":
    main()
