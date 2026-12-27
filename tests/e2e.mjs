// Test de bout en bout : pilote un vrai Ferrox par le protocole DevTools.
// Usage : node tests/e2e.mjs <exécutable> [port] [options Chromium…]
import { spawn } from "node:child_process";
import { createServer } from "node:http";
import { mkdtempSync, readFileSync, existsSync, mkdirSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import assert from "node:assert/strict";

const exe = resolve(process.argv[2]);
const port = +(process.argv[3] || 9444);
const home = mkdtempSync(join(tmpdir(), "ferrox-e2e-"));
const data = join(home, "data");
mkdirSync(data); mkdirSync(join(home, "Downloads"));
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const EVIL = "Deux <img src=x onerror=alert(1)>";
const site = createServer((req, res) => {
  const html = (body, code = 200, more = {}) => res.writeHead(code, { "Content-Type": "text/html; charset=utf-8", ...more }).end(body);
  if (req.url === "/zip") return res.writeHead(200, { "Content-Type": "application/zip", "Content-Disposition": "attachment; filename=essai.zip" }).end(Buffer.alloc(100_000, 7));
  if (req.url === "/prive") {
    const ok = req.headers.authorization === "Basic " + Buffer.from("moi:secret").toString("base64");
    return ok ? html("<title>Entré</title>ouvert") : html("non", 401, { "WWW-Authenticate": 'Basic realm="x"' });
  }
  if (req.url === "/deux") return html(`<title>${EVIL.replaceAll("<", "&lt;")}</title><p id=o></p><script>o.textContent=!!window.opener</script>mot mot mot`);
  if (req.url === "/form") return html("<title>Formulaire</title><input>");
  html(`<title>Accueil test</title><a id=lien href=/deux target=_blank rel=opener>lien</a><a id=zip href=/zip>zip</a>`);
}).listen(0, "127.0.0.1");
await new Promise((r) => site.once("listening", r));
const base = `http://127.0.0.1:${site.address().port}`;

let child;
const start = async (...args) => {
  child = spawn(exe, [`--remote-debugging-port=${port}`, "--remote-allow-origins=*", ...process.argv.slice(4), ...args],
    { cwd: dirname(exe), env: { ...process.env, FERROX_DATA: data, HOME: home, USERPROFILE: home }, stdio: "ignore" });
  child.done = new Promise((r) => child.once("exit", (code, signal) => r(signal || code)));
};
const targets = async () => (await fetch(`http://127.0.0.1:${port}/json`)).json().catch(() => []);
const until = async (what, test, ms = 15000) => {
  const end = Date.now() + ms;
  let last;
  while (Date.now() < end) {
    try { const value = await test(); if (value) return value; } catch (e) { last = e; }
    await sleep(100);
  }
  throw new Error(`Délai dépassé : ${what}${last ? ` (${last.message})` : ""}`);
};
const call = async (url, method, params) => {
  const target = await until(`page ${url}`, async () => (await targets()).find((t) => t.type === "page" && t.url.startsWith(url)));
  const ws = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((r, j) => { ws.onopen = r; ws.onerror = j; });
  try {
    return await new Promise((r, j) => {
      setTimeout(() => j(new Error(`${url} ne répond pas`)), 6000);
      ws.onmessage = (m) => { const d = JSON.parse(m.data); if (d.id === 1) r(d.result); };
      ws.send(JSON.stringify({ id: 1, method, params }));
    });
  } finally { ws.close(); }
};
const js = async (url, expression, userGesture = true) => {
  const out = await call(url, "Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true, userGesture });
  if (out.exceptionDetails) throw new Error(out.exceptionDetails.exception?.description || "exception");
  return out.result.value;
};
const TOP = "ferrox://haut", SET = "ferrox://settings";
const top = (e) => js(TOP, e);
const click = (url, selector) => js(url, `document.querySelector(${JSON.stringify(selector)}).click()`);
const type = (url, selector, value) => js(url, `(() => { const e = document.querySelector(${JSON.stringify(selector)}); e.focus(); if (e.type === "checkbox") e.checked = ${value === true}; else e.value = ${JSON.stringify(value)}; e.dispatchEvent(new Event("input", { bubbles: true })); })()`);
const press = (url, selector, key) => js(url, `document.querySelector(${JSON.stringify(selector)}).dispatchEvent(new KeyboardEvent("keydown", { key: ${JSON.stringify(key)}, bubbles: true }))`);
const visit = async (url) => { await type(TOP, "#url", url); await press(TOP, "#url", "Enter"); };
const tabs = () => top(`[...document.querySelectorAll(".onglet .titre")].map(e => e.textContent)`);
const act = (name) => js(TOP, `(() => { const b = document.createElement("button"); b.dataset.a = ${JSON.stringify(name)}; document.body.append(b); b.click(); b.remove(); })()`);

const checks = [];
const check = async (name, run) => {
  try { await run(); checks.push([true, name]); console.log("ok   ", name); }
  catch (e) { checks.push([false, name]); console.log("ÉCHEC", name, "\n      ", e.message.split("\n").slice(0, 12).join("\n       ")); }
};

await start();
await check("démarre sur la page Nouvel onglet", async () => {
  await until("horloge", () => js("ferrox://newtab", `document.querySelector("#heure").textContent.length === 5`));
  await until("onglet", async () => (await tabs()).length === 1);
});
await check("navigue depuis la barre d’adresse", async () => {
  await visit(base + "/");
  await until("titre", async () => (await tabs())[0] === "Accueil test");
  assert.equal(await top(`document.querySelector("#url").value`), base + "/");
  assert.match(await top(`document.querySelector("#etat").textContent`), /Non sécurisé/);
});
await check("ouvre un lien en onglet, garde l’opener, neutralise un titre piégé", async () => {
  await click(base, "#lien");
  await until("2e onglet", async () => (await tabs())[1] === EVIL);
  assert.equal(await js(base + "/deux", `document.querySelector("#o").textContent`, false), "true");
  assert.equal(await top(`document.querySelectorAll(".onglet .titre img").length`), 0);
});
await check("bloque les fenêtres sans geste de l’utilisateur", async () => {
  await call(base + "/deux", "Runtime.evaluate", { expression: `window.open("/form")`, userGesture: false });
  await sleep(500);
  assert.equal((await tabs()).length, 2);
});
await check("propose des suggestions tirées de l’historique", async () => {
  await type(TOP, "#url", "accueil");
  await until("suggestion", () => js("ferrox://pop", `/Accueil test/.test(document.body.textContent)`));
  await press(TOP, "#url", "ArrowDown"); await press(TOP, "#url", "ArrowDown");
  await until("sélection", () => top(`document.querySelector("#url").value === ${JSON.stringify(base + "/")}`));
  await press(TOP, "#url", "Escape");
});
await check("recherche dans la page", async () => {
  await act("bande-trouver");
  await until("bandeau", () => top(`!!document.querySelector("#trouver")`));
  await type(TOP, "#trouver", "mot");
  await until("compteur", () => top(`/(^| sur )3( résultats)?$/.test(document.querySelector("#trouves").textContent)`));
  await press(TOP, "#trouver", "Escape");
  await until("fermeture", () => top(`!document.querySelector("#trouver")`));
});
await check("télécharge un fichier intact", async () => {
  await visit(base + "/zip");
  const file = join(home, "Downloads", "essai.zip");
  await until("fichier", () => existsSync(file) && readFileSync(file).length === 100_000);
  await until("bouton", () => top(`!!document.querySelector('[data-a="page:downloads"]')`));
});
await check("affiche une erreur claire et garde l’adresse", async () => {
  await visit("http://127.0.0.1:1/");
  await until("erreur", () => js("ferrox://error", `/Impossible/.test(document.body.textContent)`));
  assert.equal(await top(`document.querySelector("#url").value`), "http://127.0.0.1:1/");
});
await check("authentification HTTP", async () => {
  await visit(base + "/prive");
  await until("bandeau", () => top(`!!document.querySelector("#auth-nom")`));
  await type(TOP, "#auth-nom", "moi"); await type(TOP, "[type=password]", "secret");
  await click(TOP, '[data-a="bande-oui"]');
  await until("entrée", async () => (await tabs()).includes("Entré"));
});
await check("demande de permission, refusée", async () => {
  const wait = js(base + "/prive", `new Promise(r => navigator.geolocation.getCurrentPosition(() => r("oui"), e => r(e.code)))`);
  await until("bandeau", () => top(`/votre position/.test(document.querySelector("#bandeau").textContent)`));
  await click(TOP, '[data-a="bande-non"]');
  assert.equal(await wait, 1);
});
await check("favoris", async () => {
  assert.equal(await top(`getComputedStyle(document.querySelector("#favoris")).display`), "none", "barre visible sans favori");
  await click(TOP, '[data-a="favori"]');
  await until("barre", () => top(`document.querySelector("#favoris").textContent.includes("Entré")`));
});
await check("onglet privé : rien dans l’historique ni les cookies partagés", async () => {
  await js(base + "/prive", `document.cookie = "a=1; max-age=9999"`);
  await act("prive");
  await until("onglet privé", () => js("ferrox://newtab", `/Onglet privé/.test(document.body.textContent)`));
  await visit(base + "/form");
  await until("page", async () => (await tabs()).includes("Formulaire"));
  assert.equal(await js(base + "/form", "document.cookie"), "");
  await act("fermer-actif");
});
await check("réglages : thème, couleur personnelle, onglets sur le côté", async () => {
  await act("page:settings");
  await until("thèmes", () => js(SET, `document.querySelectorAll(".theme").length === 18`));
  await click(SET, '.theme[data-v="papier"]');
  const color = () => top(`getComputedStyle(document.documentElement).getPropertyValue("--barre")`);
  await until("papier", async () => (await color()) === "#f4f1ea");
  await type(SET, '[data-i="couleur:accent"]', "#123456");
  await until("copie", () => js(SET, `document.querySelectorAll(".theme").length === 19`));
  await type(SET, '[data-i="regler:side_tabs"]', "true");
  await until("colonne", () => js("ferrox://cote", `document.querySelectorAll(".onglet").length >= 2`));
  await type(SET, '[data-i="regler:css"]', "body { --essai: 1 }");
  await until("css", () => top(`getComputedStyle(document.body).getPropertyValue("--essai") === "1"`));
  await type(SET, '[data-i="regler:side_tabs"]', "false");
});
await check("réglages : modules, rubriques et recherche", async () => {
  await click(SET, "#module-linear");
  const look = () => top(`document.documentElement.className + getComputedStyle(document.documentElement).getPropertyValue("--barre")`);
  await until("linear", async () => /mod-linear.* vertical.*#101113/.test(await look()));
  await until("carte active", () => js(SET, `document.querySelector("#module-linear").ariaPressed === "true"`));
  assert.equal(await js(SET, `document.querySelector("[name=side_tabs]:checked").value`), "true");
  // Retoucher puis revenir : les commandes doivent suivre le module, pas garder la retouche.
  await type(SET, '[data-i="regler:radius"]', "19");
  await click(SET, "#module-ferrox");
  await until("ferrox", async () => /mod-ferrox(?!.*vertical).*#241a12/.test(await look()));
  await until("curseur", () => js(SET, `document.querySelector('[data-i="regler:radius"]').value === "12"`));
  const shown = () => js(SET, `[...document.querySelectorAll("section:not([hidden])")].map(s => s.dataset.nom).join()`);
  await click(SET, "#aller-navigation");
  assert.equal(await shown(), "navigation");
  await type(SET, "#filtre", "densite");
  assert.equal(await shown(), "interface");
  assert.equal(await js(SET, `document.querySelectorAll("section:not([hidden]) .reglage:not([hidden])").length`), 1);
  await type(SET, "#filtre", "zzz");
  assert.equal(await js(SET, `document.querySelector("#rien").hidden`), false);
  await type(SET, "#filtre", "");
  assert.equal(await shown(), "navigation");
});
const pick = (selector, name, type, bytes) => js(SET, `(() => {
    const bytes = Uint8Array.from(atob("${Buffer.from(bytes).toString("base64")}"), c => c.charCodeAt(0));
    const d = new DataTransfer(), i = document.querySelector(${JSON.stringify(selector)});
    d.items.add(new File([bytes], ${JSON.stringify(name)}, { type: ${JSON.stringify(type)} }));
    i.files = d.files; i.dispatchEvent(new Event("input", { bubbles: true })); })()`);
const FOND = '[data-i="fond"]';
await check("les boutons d’import ouvrent bien le choix de fichier", async () => {
  for (const name of ["fond", "import-fichier"]) {
    assert.ok(await js(SET, `(() => { const i = document.querySelector('[data-i="${name}"]'); let asked = false;
      i.addEventListener("click", (e) => { e.preventDefault(); asked = true; }, { once: true }); i.closest(".btn").click(); return asked; })()`), name);
  }
});
const stored = () => existsSync(join(data, "fond")) ? readFileSync(join(data, "fond")) : Buffer.alloc(0);
await check("fond d’écran : image animée, puis vidéo H.264 convertie et lue en boucle", async () => {
  // GIF 1×1 de deux images.
  const gif = Buffer.from("R0lGODlhAQABAIAAAP8AAAAA/yH/C05FVFNDQVBFMi4wAwEAAAAh+QQACgAAACwAAAAAAQABAAACAkQBACH5BAAKAAAALAAAAAABAAEAAAICTAEAOw==", "base64");
  await pick(FOND, "a.gif", "image/gif", gif);
  await until("gif", () => stored().equals(gif));
  await pick(FOND, "piege.mp4", "video/mp4", Buffer.from("<html><script>alert(1)</script>"));
  await until("refus", () => js(SET, `/Format non reconnu/.test(document.querySelector("#retour-fond").textContent)`));
  assert.ok(stored().equals(gif), "un fichier refusé a remplacé le fond");
  await pick(FOND, "a.mp4", "video/mp4", readFileSync(new URL("film.mp4", import.meta.url)));
  await until("webm", () => stored().readUInt32BE(0) === 0x1A45DFA3, 15000);
  await act("nouveau");
  const NEW = "ferrox://newtab", video = (e) => js(NEW, `(() => { const v = document.querySelector("#film video"); return ${e}; })()`);
  await until("lecture", () => video(`v.videoWidth === 64 && !v.paused && v.currentTime > .3`));
  assert.ok(Math.abs(await video("v.duration") - 2) < .15, `durée ${await video("v.duration")}`);
  await js(NEW, `new Promise((r) => { const v = document.querySelector("#film video"); let last = 0; v.ontimeupdate = () => { if (v.currentTime < last) r(); last = v.currentTime; }; })`);
  await act("fermer-actif");
  await type(SET, '[data-i="regler:wallpaper"]', false);
});
await check("nouvel onglet : panneau et raccourcis choisis à la main", async () => {
  const NEW = "ferrox://newtab";
  await act("nouveau");
  await until("panneau", () => js(NEW, `!!document.querySelector("#panneau .carte")`));
  assert.ok(await js(NEW, `document.querySelector("#panneau").inert && document.querySelectorAll("div.raccourci").length === 0`));
  await click(NEW, "#tiroir");
  await click(NEW, "#panneau [data-rubrique=widgets]");
  await click(NEW, "#panneau section:not([hidden]) .aide");
  assert.deepEqual(await js(NEW, `[document.querySelector("#panneau").inert, document.querySelector("#panneau section:not([hidden]) small").hidden, document.querySelector('[data-i="regler:search"]').checked]`), [false, false, true]);
  await type(NEW, '#panneau [data-i="regler:clock"]', false);
  await until("sans horloge", () => js(NEW, `!document.querySelector("#heure") && !document.querySelector("#panneau").inert`));
  await type(NEW, '#panneau [data-i="regler:clock"]', true);
  await until("horloge", () => js(NEW, `!!document.querySelector("#heure")`));
  const add = async (url, name) => {
    await js(NEW, `document.querySelector("#ajout-url").value = ${JSON.stringify(url)}; document.querySelector("#ajout-nom").value = ${JSON.stringify(name)}; 0`);
    await click(NEW, "#ajout .btn");
  };
  await add("javascript:alert(1)", "piège");
  await add("exemple.fr/a", "<b>Exemple</b>");
  await until("raccourci", () => js(NEW, `document.querySelectorAll("div.raccourci").length === 1`));
  assert.match(await js(NEW, `document.querySelector("div.raccourci button").dataset.v + document.querySelector("div.raccourci .coupe").textContent`), /^https?:\/\/exemple\.fr\/a<b>Exemple<\/b>$/);
  await click(NEW, ".raccourci .x");
  await until("retiré", () => js(NEW, `document.querySelectorAll("div.raccourci").length === 0`));
  await act("fermer-actif");
});
await check("importe des favoris exportés, avec leurs dossiers", async () => {
  const html = `<DL><p><DT><A HREF="https://importe.fr/">Importé</A><DT><H3>Dev</H3><DL><p><DT><A HREF="https://dev.fr/">Dev</A></DL></DL>`;
  await pick('[data-i="import-fichier"]', "favoris.html", "text/html", html);
  await until("réponse", () => js(SET, `/2 favoris et 0 pages/.test(document.querySelector("#retour-import").textContent)`));
  assert.match(await top(`document.querySelector("#favoris").textContent`), /Importé(?!.*Dev)/);
});
await check("un site ne peut ni lire ni piloter l’interface", async () => {
  await act("nouveau");
  await until("onglet", () => js("ferrox://newtab", "true"));
  await visit(base + "/form");
  await until("page", async () => (await tabs()).includes("Formulaire"));
  const read = await js(base + "/form", `fetch("ferrox://settings/").then(r => r.text()).catch(() => "refusé")`);
  assert.equal(read, "refusé");
  await js(base + "/form", `fetch("ferrox://haut/api", { method: "POST", mode: "no-cors", body: '{"a":"theme","v":"nord"}' }).catch(() => {})`);
  await js(base + "/form", `location.href = "ferrox://settings/"`).catch(() => {});
  await sleep(600);
  assert.ok((await targets()).some((t) => t.url === base + "/form"), "le site a pu ouvrir une page interne");
  assert.notEqual(await top(`getComputedStyle(document.documentElement).getPropertyValue("--barre")`), "#2e3440");
});
await check("nouvel onglet : le bouton loupe lance la recherche", async () => {
  await act("nouveau");
  await until("champ", () => js("ferrox://newtab", `!!document.querySelector("#chercher")`));
  await type("ferrox://newtab", "#chercher", base + "/form?loupe");
  await click("ferrox://newtab", ".recherche button");
  await until("page", async () => (await targets()).some((t) => t.url.endsWith("/form?loupe")));
  await act("fermer-actif");
});
await check("historique : bouton, regroupement par jour, puis tout effacer sans plantage", async () => {
  await click(TOP, '[data-a="page:history"]');
  const HIST = "ferrox://history", rows = () => js(HIST, `document.querySelectorAll(".element").length`);
  await until("jour", () => js(HIST, `document.querySelector("#liste h2").textContent === "Aujourd’hui"`));
  const count = await rows();
  await click(HIST, '[data-a="hist-suppr"]');
  await until("suppression", async () => (await rows()) === count - 1);
  await click(HIST, '[data-a="hist-vider"]');
  await until("confirmation", () => js(HIST, `!!document.querySelector('[data-a="hist-vider-oui"]')`));
  await click(HIST, '[data-a="hist-vider-oui"]');
  await sleep(500); // le vidage du cache se termine après coup
  assert.equal(await rows(), 0);
});
const before = await tabs();
await check("quitte proprement", async () => {
  await act("quitter").catch(() => {}); // le navigateur peut mourir avant de répondre
  assert.equal(await Promise.race([child.done, sleep(8000).then(() => "bloqué")]), 0);
  assert.equal(JSON.parse(readFileSync(join(data, "session.json"))).tabs.length, before.length);
});
await check("restaure la session, onglets en veille, et ouvre l’adresse reçue", async () => {
  await start(base + "/deux");
  await until("onglets", async () => (await tabs()).length === before.length + 1);
  assert.equal(await top(`document.querySelectorAll(".onglet.dort").length`), before.length);
  await until("actif", () => top(`document.querySelector(".actif .titre").textContent.startsWith("Deux")`));
});
await check("un second lancement ouvre un onglet dans la fenêtre existante", async () => {
  const count = (await tabs()).length, first = child;
  await start(base + "/form");
  await until("onglet", async () => (await tabs()).length === count + 1);
  child = first;
});
await check("quitte encore proprement", async () => {
  await act("quitter").catch(() => {}); // le navigateur peut mourir avant de répondre
  assert.equal(await Promise.race([child.done, sleep(8000).then(() => "bloqué")]), 0);
});
child.kill(); site.close();
const failed = checks.filter((c) => !c[0]).length;
console.log(`${checks.length - failed}/${checks.length} contrôles réussis — profil : ${home}`);
process.exit(failed ? 1 : 0);
