// Lanroll admin page. Credentials live only in this page's memory; every
// value from the server is inserted with textContent, never as HTML.
"use strict";

let auth = null;
let pairTimer = null;
const $ = (id) => document.getElementById(id);

async function api(method, path, body) {
  const res = await fetch(path, {
    method,
    headers: { authorization: auth, ...(body ? { "content-type": "application/json" } : {}) },
    body: body ? JSON.stringify(body) : undefined,
    cache: "no-store",
  });
  if (res.status === 401) { signOut("Wrong username or password."); throw new Error("signed out"); }
  if (res.status === 429) { signOut("Too many wrong sign-ins. Wait 15 minutes."); throw new Error("locked"); }
  if (res.status === 204) return null;
  const data = await res.json();
  if (!res.ok) throw new Error(data.message || "Request failed");
  return data;
}

function el(tag, text, cls) {
  const e = document.createElement(tag);
  if (text !== undefined) e.textContent = text;
  if (cls) e.className = cls;
  return e;
}

function when(seconds) {
  return seconds ? new Date(seconds * 1000).toLocaleString() : "never";
}

function signOut(message) {
  auth = null;
  $("app").hidden = true;
  $("signout").hidden = true;
  $("signin").hidden = false;
  $("pass").value = "";
  $("signin-error").textContent = message || "";
}

async function load() {
  const [people, lockouts, audit] = await Promise.all([
    api("GET", "/admin/v1/users"),
    api("GET", "/admin/v1/lockouts"),
    api("GET", "/admin/v1/audit?limit=30"),
  ]);
  const list = $("people");
  list.replaceChildren();
  for (const p of people.filter((x) => !x.removed)) {
    const li = el("li");
    li.append(el("span", p.name, "name"));
    const pair = el("button", "Pair phone", "primary");
    pair.addEventListener("click", () => startPairing(p));
    const remove = el("button", "Remove", "danger");
    remove.addEventListener("click", async () => {
      if (!confirm(`Remove ${p.name}? Their phones stop working. Their photos stay on the NAS.`)) return;
      await api("DELETE", `/admin/v1/users/${encodeURIComponent(p.id)}`);
      load();
    });
    li.append(pair, remove);
    const devices = await api("GET", `/admin/v1/users/${encodeURIComponent(p.id)}/devices`);
    const ul = el("ul", undefined, "devices");
    if (devices.length === 0) ul.append(el("li", "No phones yet"));
    for (const d of devices) {
      const row = el("li");
      row.append(el("span", `${d.name} · last seen ${when(d.last_seen)}`));
      const revoke = el("button", "Revoke", "link");
      revoke.addEventListener("click", async () => {
        if (!confirm(`Revoke ${d.name}? It will stop connecting immediately.`)) return;
        await api("DELETE", `/admin/v1/users/${encodeURIComponent(p.id)}/devices/${encodeURIComponent(d.id)}`);
        load();
      });
      row.append(revoke);
      ul.append(row);
    }
    li.append(ul);
    list.append(li);
  }
  if (!list.children.length) list.append(el("li", "No people yet. Add yourself below.", "muted"));

  const lk = $("lockouts");
  lk.replaceChildren();
  for (const l of lockouts) lk.append(el("li", `${l.ip} · locked ${when(l.locked_at)}`));
  if (!lockouts.length) lk.append(el("li", "None", "muted"));
  $("clear-lockouts").hidden = !lockouts.length;

  const au = $("audit");
  au.replaceChildren();
  for (const a of audit) au.append(el("li", `${when(a.at)} · ${a.event}`));
}

async function startPairing(person) {
  const code = await api("POST", `/admin/v1/users/${encodeURIComponent(person.id)}/pairing-code`);
  $("pair-name").textContent = person.name;
  $("pair-code").textContent = code.code;
  $("pair-qr").src = "data:image/svg+xml;base64," + btoa(code.qr_svg);
  $("pairing").hidden = false;
  $("pairing").scrollIntoView({ behavior: "smooth" });
  clearInterval(pairTimer);
  const tick = () => {
    const left = Math.max(0, code.expires_at - Math.floor(Date.now() / 1000));
    $("pair-left").textContent = `${Math.floor(left / 60)}:${String(left % 60).padStart(2, "0")}`;
    if (left === 0) { clearInterval(pairTimer); $("pairing").hidden = true; load(); }
  };
  tick();
  pairTimer = setInterval(tick, 1000);
}

document.addEventListener("DOMContentLoaded", () => {
  $("signin-form").addEventListener("submit", async (ev) => {
    ev.preventDefault();
    auth = "Basic " + btoa(`${$("user").value}:${$("pass").value}`);
    $("pass").value = "";
    try {
      await load();
      $("signin").hidden = true;
      $("app").hidden = false;
      $("signout").hidden = false;
      $("signin-error").textContent = "";
    } catch (e) { /* signOut already showed the message */ }
  });
  $("signout").addEventListener("click", () => signOut());
  $("add-form").addEventListener("submit", async (ev) => {
    ev.preventDefault();
    await api("POST", "/admin/v1/users", { name: $("new-name").value });
    $("new-name").value = "";
    load();
  });
  $("pair-done").addEventListener("click", () => { clearInterval(pairTimer); $("pairing").hidden = true; load(); });
  $("clear-lockouts").addEventListener("click", async () => { await api("DELETE", "/admin/v1/lockouts"); load(); });
});
