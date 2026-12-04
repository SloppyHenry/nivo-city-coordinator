// Web-Dashboard des Koordinators. Baut alles über DOM-Knoten mit textContent
// (nie innerHTML), damit Namen aus Konten und Serverlisten nichts ausführen können.
"use strict";

let csrf = "";
let ablauf = 0;
let reiter = "uebersicht";
let letzteEingabe = Date.now();
let status = null;

const $ = (id) => document.getElementById(id);

function el(tag, eig, ...kinder) {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(eig || {})) {
    if (k === "klasse") e.className = v;
    else if (k === "bei") e.addEventListener("click", v);
    else e.setAttribute(k, v);
  }
  for (const k of kinder.flat()) {
    if (k !== null && k !== undefined) e.append(k instanceof Node ? k : String(k));
  }
  return e;
}

function melden(text) {
  $("meldung").textContent = text;
  if (text) setTimeout(() => { if ($("meldung").textContent === text) $("meldung").textContent = ""; }, 6000);
}

async function api(methode, pfad, daten, extra) {
  const kopf = { "Content-Type": "application/json", ...(extra || {}) };
  if (methode !== "GET") kopf["X-CSRF"] = csrf;
  const r = await fetch(pfad, {
    method: methode,
    headers: kopf,
    body: methode === "GET" ? undefined : JSON.stringify(daten || {}),
    credentials: "same-origin",
    cache: "no-store",
    redirect: "error",
  });
  const j = await r.json().catch(() => ({}));
  if (r.status === 401 && pfad !== "/api/anmelden") {
    zeigeAnmeldung(csrf ? "Sitzung abgelaufen. Bitte neu anmelden." : "");
    throw new Error("abgemeldet");
  }
  if (!r.ok) throw new Error(j.text || `Fehler ${r.status}`);
  return j;
}

const zeit = (t) => (t ? new Date(t * 1000).toLocaleString("de-DE") : "–");
const bytes = (n) => {
  const e = ["B", "KB", "MB", "GB", "TB"];
  let i = 0;
  while (n >= 1024 && i < e.length - 1) { n /= 1024; i++; }
  return `${n.toFixed(i ? 1 : 0)} ${e[i]}`;
};

function tabelle(koepfe, zeilen) {
  return el("table", {},
    el("thead", {}, el("tr", {}, koepfe.map((k) => el("th", k.startsWith("#") ? { klasse: "zahl" } : {}, k.replace(/^#/, ""))))),
    el("tbody", {}, zeilen.map((z) => el("tr", {}, z.map((zelle) => (zelle instanceof Node && zelle.tagName === "TD") ? zelle : el("td", {}, zelle))))));
}

const zahl = (n) => el("td", { klasse: "zahl" }, n);

// ---- Anmeldung ------------------------------------------------------------

async function zeigeAnmeldung(text) {
  csrf = "";
  $("inhalt").hidden = true;
  $("reiter").hidden = true;
  $("sitzung").hidden = true;
  $("anmeldung").hidden = false;
  let hinweis = text || "";
  try {
    const z = await (await fetch("/api/zustand", { cache: "no-store" })).json();
    if (!z.eingerichtet) hinweis = "Noch kein Zugang eingerichtet. Auf dem Server: npv-liste betreiber";
  } catch (_) { /* egal */ }
  $("hinweis").textContent = hinweis;
  $("passwort").focus();
}

async function anmelden(ev) {
  ev.preventDefault();
  try {
    const r = await api("POST", "/api/anmelden", { passwort: $("passwort").value, code: $("code").value });
    csrf = r.csrf;
    $("passwort").value = "";
    $("code").value = "";
    await starten();
  } catch (e) {
    $("code").value = "";
    $("hinweis").textContent = e.message;
  }
}

async function abmelden() {
  try { await api("POST", "/api/abmelden"); } catch (_) { /* egal */ }
  zeigeAnmeldung("Abgemeldet.");
}

async function starten() {
  const ich = await api("GET", "/api/ich");
  csrf = ich.csrf;
  ablauf = ich.ablauf;
  $("anmeldung").hidden = true;
  $("inhalt").hidden = false;
  $("reiter").hidden = false;
  $("sitzung").hidden = false;
  baueReiter();
  await laden();
}

// ---- Reiter ---------------------------------------------------------------

const REITER = [
  ["uebersicht", "Übersicht"],
  ["server", "Server"],
  ["ids", "Server-IDs"],
  ["konten", "Konten"],
  ["protokoll", "Protokoll"],
  ["mail", "E-Mail"],
  ["einstellungen", "Version & Sicherung"],
];

function baueReiter() {
  $("reiter").replaceChildren(...REITER.map(([id, name]) =>
    el("button", { type: "button", klasse: id === reiter ? "aktiv" : "", bei: () => { reiter = id; baueReiter(); laden(); } }, name)));
}

async function laden() {
  try {
    status = await api("GET", "/api/admin/status");
    ablauf = (await api("GET", "/api/ich")).ablauf;
    const seiten = { uebersicht, server, ids, konten, protokoll, mail, einstellungen };
    await seiten[reiter]();
  } catch (e) {
    if (e.message !== "abgemeldet") melden(e.message);
  }
}

function verlauf(punkte) {
  const ns = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(ns, "svg");
  svg.setAttribute("class", "verlauf");
  svg.setAttribute("viewBox", "0 0 1000 100");
  svg.setAttribute("preserveAspectRatio", "none");
  if (punkte.length < 2) return svg;
  const t0 = punkte[0][0];
  const dt = Math.max(punkte[punkte.length - 1][0] - t0, 1);
  for (const [i, klasse] of [[1, "server"], [2, "spieler"]]) {
    const max = Math.max(1, ...punkte.map((p) => p[i]));
    const l = document.createElementNS(ns, "polyline");
    l.setAttribute("class", klasse);
    l.setAttribute("points", punkte.map((p) => `${((p[0] - t0) / dt * 1000).toFixed(1)},${(98 - p[i] / max * 95).toFixed(1)}`).join(" "));
    svg.append(l);
  }
  return svg;
}

function uebersicht() {
  const s = status;
  const kachel = (name, wert) => el("div", { klasse: "kachel" }, el("b", {}, wert), name);
  const relay = s.server_ids.reduce((a, x) => a + (x.relay_bytes || 0), 0);
  $("inhalt").replaceChildren(
    el("h2", {}, "Jetzt"),
    el("div", { klasse: "kacheln" },
      kachel("Server (Liste)", s.server.length),
      kachel("Server mit ID online", s.server_ids.filter((x) => x.online !== false).length),
      kachel("Spieler online", s.spieler_online + s.server_ids.reduce((a, x) => a + x.spieler, 0)),
      kachel("Konten", s.konten),
      kachel("Neu (24 h)", s.neu_24h),
      kachel("Aktiv (24 h)", s.aktiv_24h),
      kachel("Gesperrt", s.gesperrt),
      kachel("Fehlversuche (24 h)", s.fehlversuche_24h),
      kachel("Über Relay", bytes(relay))),
    el("h2", {}, "Letzte 24 Stunden ", el("span", { klasse: "leise" }, "(cyan Server, pink Spieler)")),
    verlauf(s.verlauf || []),
    el("p", { klasse: "leise" }, `Läuft seit ${zeit(s.laeuft_seit)} · neueste Version ${s.neueste_version || "–"}`));
}

async function serverSperren(adresse) {
  const grund = prompt(`Server ${adresse} sperren. Grund:`);
  if (grund === null) return;
  await api("POST", "/api/admin/server/sperren", { adresse, grund });
  melden("Gesperrt.");
  laden();
}

async function serverEntsperren(adresse) {
  await api("POST", "/api/admin/server/entsperren", { adresse });
  melden("Entsperrt.");
  laden();
}

function server() {
  const s = status;
  $("inhalt").replaceChildren(
    el("h2", {}, "Gemeldete Server"),
    tabelle(["Name", "Adresse", "#Spieler", "Karte", "Version", "Zuletzt", ""], s.server.map((e) => [
      e.name, el("code", {}, e.adresse), zahl(`${e.spieler}/${e.max}`), e.karte, e.version, zeit(e.gesehen),
      el("button", { type: "button", klasse: "gefahr", bei: () => serverSperren(e.adresse) }, "Sperren")])),
    el("h2", {}, "Gesperrte Server und IDs"),
    tabelle(["Adresse / ID", "Grund", "Seit", ""], (s.gesperrte_server || []).map(([a, g, t]) => [
      el("code", {}, a), g, zeit(t), el("button", { type: "button", bei: () => serverEntsperren(a) }, "Entsperren")])));
}

function ids() {
  const s = status;
  const anteil = (x) => {
    const n = x.direkt + x.ueber_relay;
    return n ? `${Math.round(x.direkt / n * 100)} % direkt` : "–";
  };
  $("inhalt").replaceChildren(
    el("h2", {}, "Server mit ID (Fernzugang)"),
    tabelle(["Name", "ID", "Code", "Online", "#Spieler", "Wege", "#Relay", "Version", ""], s.server_ids.map((x) => [
      x.name || "–", el("code", { title: x.id }, x.id.slice(0, 12) + "…"), el("code", {}, x.code),
      el("td", { klasse: x.online === false ? "aus" : "an" }, x.online === false ? "nein" : "ja"),
      zahl(`${x.spieler}/${x.max}`), `${x.direkt} direkt / ${x.ueber_relay} Relay (${anteil(x)})`,
      zahl(bytes(x.relay_bytes || 0)), x.version,
      el("button", { type: "button", klasse: "gefahr", bei: () => serverSperren(x.id) }, "Sperren")])));
}

let suche = "";

async function konten() {
  const r = await api("GET", `/api/admin/konten?q=${encodeURIComponent(suche)}`);
  const feld = el("input", { type: "search", placeholder: "Name oder E-Mail", maxlength: "100" });
  feld.value = suche;
  const form = el("form", {}, el("label", {}, "Suche", feld), el("button", { type: "submit" }, "Suchen"));
  form.addEventListener("submit", (ev) => { ev.preventDefault(); suche = feld.value; konten(); });
  const jetzt = Date.now() / 1000;
  $("inhalt").replaceChildren(el("h2", {}, "Konten"), form,
    tabelle(["#ID", "Name", "E-Mail", "Erstellt", "Zuletzt", "#Anm.", "Sperre", ""], r.konten.map((k) => [
      zahl(k.id), k.name, k.email || "–", zeit(k.erstellt), zeit(k.zuletzt), zahl(k.anmeldungen),
      el("td", { klasse: k.gesperrt_bis > jetzt ? "rot" : "leise" }, k.gesperrt_bis > jetzt ? `bis ${zeit(k.gesperrt_bis)}: ${k.sperrgrund}` : "–"),
      el("div", { klasse: "knoepfe" },
        k.gesperrt_bis > jetzt
          ? el("button", { type: "button", bei: () => kontoAktion(k, "entsperren") }, "Entsperren")
          : el("button", { type: "button", bei: () => kontoAktion(k, "sperren") }, "Sperren"),
        k.email ? el("button", { type: "button", bei: () => kontoAktion(k, "zuruecksetzen") }, "Reset-Mail") : "",
        el("button", { type: "button", klasse: "gefahr", bei: () => kontoAktion(k, "loeschen") }, "Löschen"))])));
}

async function kontoAktion(k, was) {
  try {
    if (was === "sperren") {
      const tage = prompt(`${k.name} sperren: Tage (0 = dauerhaft)`, "7");
      if (tage === null) return;
      const grund = prompt("Grund (sieht der Spieler):", "") ?? "";
      await api("POST", `/api/admin/konten/${k.id}/sperren`, { tage: Number(tage) || 0, grund });
    } else if (was === "zuruecksetzen") {
      if (!confirm(`${k.name} einen Code zum Zurücksetzen an ${k.email} schicken?`)) return;
      melden((await api("POST", `/api/admin/konten/${k.id}/zuruecksetzen`)).text);
      return;
    } else if (was === "entsperren") {
      await api("POST", `/api/admin/konten/${k.id}/entsperren`);
    } else {
      if (!confirm(`Konto ${k.name} (#${k.id}) endgültig löschen? Das lässt sich nicht rückgängig machen.`)) return;
      const code = prompt("Zur Bestätigung einen frischen Code aus der App:");
      if (!code) return;
      await api("POST", `/api/admin/konten/${k.id}/loeschen`, {}, { "X-Code": code.trim() });
    }
    melden("Erledigt.");
    konten();
  } catch (e) {
    melden(e.message);
  }
}

async function protokoll() {
  const r = await api("GET", "/api/admin/protokoll");
  $("inhalt").replaceChildren(el("h2", {}, "Protokoll (neueste zuerst)"),
    tabelle(["Zeit", "Art", "Text"], r.zeilen.map((z) => [zeit(z.zeit), z.art, z.text])));
}

// SMTP-Zugang für „Passwort vergessen“. Das Passwort wird nie angezeigt; leer lassen behält es.
async function mail() {
  const z = await api("GET", "/api/admin/mail");
  const feld = (name, wert, eig) => { const f = el("input", { name, maxlength: "200", ...(eig || {}) }); f.value = wert ?? ""; return f; };
  const host = feld("host", z.host), port = feld("port", z.port || 587, { type: "number", min: "1", max: "65535" });
  const sicherheit = el("select", { name: "sicherheit" }, ...["starttls", "tls", "keine"].map((w) => el("option", { value: w }, w)));
  sicherheit.value = z.sicherheit || "starttls";
  const benutzer = feld("benutzer", z.benutzer), absender = feld("absender", z.absender, { placeholder: "Nivo City <noreply@nivo-game.de>" });
  const passwort = feld("passwort", "", { type: "password", autocomplete: "new-password", placeholder: z.passwort_gesetzt ? "gesetzt, leer lassen = behalten" : "" });
  const form = el("form", {}, el("label", {}, "Host", host), el("label", {}, "Port", port), el("label", {}, "Sicherheit", sicherheit),
    el("label", {}, "Benutzer", benutzer), el("label", {}, "Passwort", passwort), el("label", {}, "Absender", absender),
    el("button", { type: "submit" }, "Speichern"));
  form.addEventListener("submit", async (ev) => {
    ev.preventDefault();
    try {
      await api("POST", "/api/admin/mail", { host: host.value.trim(), port: Number(port.value) || 587, sicherheit: sicherheit.value,
        benutzer: benutzer.value.trim(), passwort: passwort.value, absender: absender.value.trim() });
      melden("Gespeichert.");
      mail();
    } catch (e) { melden(e.message); }
  });
  const an = feld("an", "", { type: "email", placeholder: "an@example.org" });
  const test = el("form", {}, el("label", {}, "Testmail an", an), el("button", { type: "submit" }, "Senden"));
  test.addEventListener("submit", async (ev) => {
    ev.preventDefault();
    try { melden((await api("POST", "/api/admin/mail/test", { an: an.value })).text); } catch (e) { melden(e.message); }
  });
  $("inhalt").replaceChildren(el("h2", {}, "E-Mail (Passwort vergessen)"),
    el("p", { klasse: z.eingerichtet ? "leise" : "rot" }, z.eingerichtet
      ? "Eingerichtet: Spieler können ihr Passwort per E-Mail-Code zurücksetzen."
      : "Nicht eingerichtet: „Passwort vergessen“ ist abgeschaltet."),
    form, el("h2", {}, "Test"), test);
}

function einstellungen() {
  const s = status;
  const version = el("input", { maxlength: "20" });
  const hinweis = el("input", { maxlength: "300", size: "60" });
  version.value = s.neueste_version || "";
  hinweis.value = s.hinweis || "";
  const form = el("form", {}, el("label", {}, "Neueste Version", version), el("label", {}, "Hinweis an die Server", hinweis),
    el("button", { type: "submit" }, "Speichern"));
  form.addEventListener("submit", async (ev) => {
    ev.preventDefault();
    try {
      await api("POST", "/api/admin/version", { version: version.value, hinweis: hinweis.value });
      melden("Gespeichert.");
    } catch (e) { melden(e.message); }
  });
  const sichern = el("button", { type: "button", bei: async () => {
    try { melden(`Gesichert nach ${(await api("POST", "/api/admin/sichern")).ordner}`); } catch (e) { melden(e.message); }
  } }, "Jetzt sichern");
  $("inhalt").replaceChildren(el("h2", {}, "Version"), form, el("h2", {}, "Sicherung"), sichern,
    el("h2", {}, "Versionen der Server (30 Tage)"),
    tabelle(["Tag", "Version", "#Server"], (s.versionsverlauf || []).slice(-60).reverse()
      .map(([tag, v, n]) => [new Date(tag * 1000).toLocaleDateString("de-DE"), v || "–", zahl(n)])));
}

// ---- Ablauf ---------------------------------------------------------------

function uhr() {
  const rest = Math.max(0, Math.round(ablauf - Date.now() / 1000));
  $("ablauf").textContent = `Sitzung noch ${Math.floor(rest / 60)} min`;
}

document.addEventListener("DOMContentLoaded", () => {
  $("anmeldeformular").addEventListener("submit", anmelden);
  $("abmelden").addEventListener("click", abmelden);
  for (const art of ["keydown", "pointerdown"]) document.addEventListener(art, () => { letzteEingabe = Date.now(); });
  // Nur bei Benutzung neu laden: Wer nichts tut, wird nach 15 Minuten abgemeldet.
  setInterval(() => {
    if (!csrf || document.hidden || Date.now() - letzteEingabe > 10 * 60 * 1000) return;
    if (reiter === "uebersicht" || reiter === "ids") laden();
  }, 15000);
  setInterval(uhr, 1000);
  starten().catch(() => zeigeAnmeldung(""));
});
