// Test de bout en bout : pilote un vrai Ferrox par le protocole DevTools.
// Usage : node tests/e2e.mjs <exécutable> [port] [options Chromium…]
import { spawn } from "node:child_process";
import { createServer } from "node:http";
import { mkdtempSync, readFileSync, readdirSync, writeFileSync, existsSync, mkdirSync, readlinkSync } from "node:fs";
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
  if (req.url === "/compte") return html(`<title>Compte</title><form><input id=nom name=login><input id=mot type=password></form>`);
  if (req.url === "/flux.xml") return res.end(`<rss><channel><title>Essai</title><item><title>Un &amp; deux</title><link>${base}/deux</link></item><item><title><![CDATA[Trois]]></title><link>${base}/</link></item></channel></rss>`);
  if (req.url === "/radio") return html("<title>Radio</title><audio src=/son.wav loop></audio>");
  if (req.url === "/son.wav") {
    const n = 16000, w = Buffer.alloc(44 + n);
    w.write("RIFF", 0); w.writeUInt32LE(36 + n, 4); w.write("WAVEfmt ", 8); w.writeUInt32LE(16, 16); w.writeUInt16LE(1, 20); w.writeUInt16LE(1, 22);
    w.writeUInt32LE(8000, 24); w.writeUInt32LE(8000, 28); w.writeUInt16LE(1, 32); w.writeUInt16LE(8, 34); w.write("data", 36); w.writeUInt32LE(n, 40); w.fill(128, 44);
    return res.writeHead(200, { "Content-Type": "audio/wav", "Content-Length": w.length }).end(w);
  }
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
    try { const value = await test(); last = undefined; if (value) return value; } catch (e) { last = e; }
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
      setTimeout(() => j(new Error(`${url} ne répond pas`)), 12000);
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
const act = (name, { v = "", id = "" } = {}) => js(TOP, `(() => { const b = document.createElement("button"); b.dataset.a = ${JSON.stringify(name)}; b.dataset.v = ${JSON.stringify(v)}; b.dataset.id = "${id}"; document.body.append(b); b.click(); b.remove(); })()`);

const checks = [];
const check = async (name, run) => {
  try { await run(); checks.push([true, name]); console.log("ok   ", name); }
  catch (e) { checks.push([false, name]); console.log("ÉCHEC", name, "\n      ", e.message.split("\n").slice(0, 12).join("\n       ")); }
};

await start();
await check("démarre sur la page Nouvel onglet", async () => {
  await until("accueil du premier lancement", () => js("ferrox://welcome", `document.querySelectorAll("[data-etape]:not([hidden])").length === 1`));
  await click("ferrox://welcome", '[data-a="bienvenue-fin"]').catch(() => {}); // la page part avant de répondre
  await until("horloge", () => js("ferrox://newtab", `document.querySelector(".heure").textContent.length === 5`));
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
  // La page est ouverte dans l'autre onglet : c'est lui qui est proposé, pas une seconde copie.
  await until("sélection", () => js("ferrox://pop", `document.querySelector(".ligne.actif .titre").textContent === "Accueil test"`));
  await press(TOP, "#url", "Escape");
});
await check("palette : onglet ouvert, thème, réglage précis, doublons", async () => {
  const run = async (text, wanted) => {
    await type(TOP, "#url", text);
    await until(text, () => js("ferrox://pop", `document.querySelector("#s0 .titre")?.textContent === ${JSON.stringify(wanted)}`));
    await press(TOP, "#url", "Enter");
  };
  const active = () => top(`document.querySelector(".actif .titre").textContent`);
  await run("@accueil", "Accueil test");
  await until("onglet", async () => (await active()) === "Accueil test");
  await run("> theme papier", "Papier");
  await until("thème", () => top(`getComputedStyle(document.documentElement).getPropertyValue("--barre") === "#f4f1ea"`));
  await run("> theme ferrox", "Ferrox");
  await run("> dupliquer", "Dupliquer l’onglet");
  await until("double", async () => (await tabs()).filter((t) => t === "Accueil test").length === 2);
  await run("> en double", "Fermer les onglets en double");
  await until("fermé", async () => (await tabs()).filter((t) => t === "Accueil test").length === 1);
  await run("> confidentialite", "Confidentialité");
  await until("rubrique", () => js(SET, `!document.querySelector('[data-nom="confidentialite"]').hidden`));
  await act("fermer-actif");
  await until("fini", async () => (await tabs()).length === 2);
  if ((await active()) !== EVIL) await run("@deux", EVIL);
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
await check("téléchargements : message, tri par genre, recherche", async () => {
  await until("message", () => js("ferrox://pop", `/essai.zip est téléchargé/.test(document.body.textContent)`));
  await click(TOP, '[data-a="page:downloads"]');
  const DL = "ferrox://downloads", files = () => js(DL, `document.querySelectorAll("#dl-finis .dl").length`);
  await until("fichier", async () => (await files()) === 1);
  assert.deepEqual(await js(DL, `[...document.querySelectorAll(".genres button")].map(b => b.dataset.v)`), ["", "archives"]);
  await type(DL, '[data-i="dl-cherche"]', "introuvable");
  await until("recherche", async () => (await files()) === 0);
  await type(DL, '[data-i="dl-cherche"]', "essai");
  await click(DL, '[data-a="dl-genre"][data-v="archives"]');
  await until("genre", async () => (await files()) === 1);
  await act("fermer-actif");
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
  // Un fichier pris en privé se voit pendant la session, sans entrer dans la liste enregistrée.
  await js(base + "/form", `location.href = "/zip"`);
  await until("fichier", () => existsSync(join(home, "Downloads", "essai (1).zip")));
  await sleep(2600);
  assert.equal(JSON.parse(readFileSync(join(data, "telechargements.json"))).length, 1);
  await act("fermer-actif");
});
await check("réglages : thème, couleur personnelle, onglets sur le côté", async () => {
  await act("page:settings");
  await until("thèmes", () => js(SET, `document.querySelectorAll(".theme").length === 18`));
  await click(SET, '#themes .theme[data-v="papier"]');
  const color = () => top(`getComputedStyle(document.documentElement).getPropertyValue("--barre")`);
  await until("papier", async () => (await color()) === "#f4f1ea");
  await type(SET, '[data-i="couleur:accent"]', "#123456");
  await until("copie", () => js(SET, `document.querySelectorAll(".theme").length === 19`));
  await type(SET, '[data-i="regler:side_tabs"][value="true"]', "true");
  await until("colonne", () => js("ferrox://cote", `document.querySelectorAll(".onglet").length >= 2`));
  await type(SET, '[data-i="regler:css"]', "body { --essai: 1 }");
  await until("css", () => top(`getComputedStyle(document.body).getPropertyValue("--essai") === "1"`));
  await type(SET, '[data-i="regler:side_tabs"][value="false"]', "false");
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
  for (const name of ["fond"]) {
    assert.ok(await js(SET, `(() => { const i = document.querySelector('[data-i="${name}"]'); let asked = false;
      i.addEventListener("click", (e) => { e.preventDefault(); asked = true; }, { once: true }); i.closest(".btn").click(); return asked; })()`), name);
  }
});
const walls = () => existsSync(join(data, "fonds")) ? readdirSync(join(data, "fonds")).filter((f) => !f.endsWith(".mini")) : [];
const stored = (id) => existsSync(join(data, "fonds", id)) ? readFileSync(join(data, "fonds", id)) : Buffer.alloc(0);
await check("fond d’écran : image animée, puis vidéo H.264 convertie et lue en boucle", async () => {
  // GIF 1×1 de deux images.
  const gif = Buffer.from("R0lGODlhAQABAIAAAP8AAAAA/yH/C05FVFNDQVBFMi4wAwEAAAAh+QQACgAAACwAAAAAAQABAAACAkQBACH5BAAKAAAALAAAAAABAAEAAAICTAEAOw==", "base64");
  await pick(FOND, "a.gif", "image/gif", gif);
  await until("gif", () => stored("1").equals(gif));
  await pick(FOND, "piege.mp4", "video/mp4", Buffer.from("<html><script>alert(1)</script>"));
  await until("refus", () => js(SET, `/Format non reconnu/.test(document.querySelector("#retour-fond").textContent)`));
  assert.deepEqual(walls(), ["1"], "un fichier refusé est entré dans la bibliothèque");
  await pick(FOND, "a.mp4", "video/mp4", readFileSync(new URL("film.mp4", import.meta.url)));
  await until("webm", () => stored("2").readUInt32BE(0) === 0x1A45DFA3, 15000);
  await act("nouveau");
  const NEW = "ferrox://newtab", video = (e) => js(NEW, `(() => { const v = document.querySelector("#film video"); return ${e}; })()`);
  await until("lecture", () => video(`v.videoWidth === 64 && !v.paused && v.currentTime > .3`));
  assert.ok(Math.abs(await video("v.duration") - 2) < .15, `durée ${await video("v.duration")}`);
  await js(NEW, `new Promise((r) => { const v = document.querySelector("#film video"); let last = 0; v.ontimeupdate = () => { if (v.currentTime < last) r(); last = v.currentTime; }; })`);
  await act("fermer-actif");
  await click(SET, "#fond-1 [data-a='fond-moins'], [data-a='fond-moins'][data-v='1']");
  await until("suppression", () => walls().join() === "2");
  await type(SET, '[data-i="regler:wallpaper"]', false);
});
const NEW = "ferrox://newtab", kinds = () => js(NEW, `[...document.querySelectorAll(".widget")].map((e) => e.className.match(/w-(\\w+)/)[1]).join()`);
await check("nouvel onglet : widgets ajoutés, réglés, déplacés, annulés", async () => {
  await act("nouveau");
  await until("panneau", () => js(NEW, `!!document.querySelector("#panneau .carte")`));
  assert.ok(await js(NEW, `document.querySelector("#panneau").inert && document.querySelectorAll("div.raccourci").length === 0`));
  await click(NEW, "#tiroir");
  await click(NEW, "#panneau [data-rubrique=widgets]");
  const start = await kinds();
  await click(NEW, '#panneau [data-a="widget-plus"][data-v="message"]');
  await until("message", async () => (await kinds()) === start + ",message");
  const id = await js(NEW, `document.querySelector(".w-message").dataset.w`);
  await js(NEW, `(() => { const e = document.querySelector('#panneau [data-c="widget:${id}:texte"]'); e.value = ${JSON.stringify(EVIL)}; e.dispatchEvent(new Event("change", { bubbles: true })); })()`);
  await until("texte", () => js(NEW, `document.querySelector(".w-message p").textContent === ${JSON.stringify(EVIL)}`));
  await js(NEW, `F.edition(true)`);
  const place = () => js(NEW, `document.querySelector(".w-message").dataset.case`);
  const before = await place();
  await press(NEW, ".w-message", "ArrowDown");
  await until("déplacement", async () => +(await place()).split(" ")[1] === +before.split(" ")[1] + 1);
  await click(NEW, ".w-message [data-regler]");
  await until("réglages du widget", () => js(NEW, `!document.querySelector("#panneau").inert && document.querySelector("#reglages-${id}").open`));
  await click(NEW, "#edition-fin");
  assert.ok(await js(NEW, `!("edition" in document.documentElement.dataset)`));
  await type(NEW, `#panneau [data-i="widget-visible:${id}"]`, false);
  await until("masqué", async () => (await kinds()) === start);
  await click(NEW, `#panneau [data-a="disposition"][data-v="travail"]`);
  await until("disposition", async () => /pomodoro.*suivi.*taches/.test(await kinds()));
  await click(NEW, '#panneau [data-a="widgets-defaire"]');
  await until("annulée", async () => (await kinds()) === start);
  await act("fermer-actif");
});
await check("nouvel onglet : raccourcis choisis à la main", async () => {
  await act("nouveau");
  await until("formulaire", () => js(NEW, `!!document.querySelector("#ajout")`));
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
await check("pages d’accueil : créée d’un modèle, réglée, puis retour", async () => {
  const NEW = "ferrox://newtab", kinds = () => js(NEW, `[...document.querySelectorAll(".widget")].map(w => w.classList[1]).join()`);
  await act("nouveau");
  await until("widgets", async () => (await kinds()) !== "");
  const before = await kinds();
  assert.equal(await js(NEW, `!!document.querySelector(".pages")`), false);
  await click(NEW, '[data-a="page-plus"][data-v="minimale"]');
  await until("modèle", async () => (await kinds()) === "w-horloge,w-recherche");
  assert.equal(await js(NEW, `document.querySelectorAll(".pages > button").length`), 2);
  const bar = () => js(NEW, `getComputedStyle(document.documentElement).getPropertyValue("--barre")`);
  assert.equal(await bar(), "#eef3f7", "couleurs de la page");
  assert.notEqual(await top(`getComputedStyle(document.documentElement).getPropertyValue("--barre")`), "#eef3f7", "le reste ne change pas");
  await click(NEW, ".pages button");
  await until("retour", async () => (await kinds()) === before);
  await type(TOP, "#url", "> page minimaliste");
  await until("palette", () => js("ferrox://pop", `document.querySelector("#s0 .titre")?.textContent === "Minimaliste"`));
  await press(TOP, "#url", "Enter");
  await until("palette appliquée", async () => (await kinds()) === "w-horloge,w-recherche");
  await click(NEW, ".pages button");
  await until("première page", async () => (await kinds()) === before);
  await act("fermer-actif");
});
await check("fonds d’écran : dépôt d’un fichier, 4K au plus, aperçu, retour au précédent", async () => {
  await act("page:settings");
  const drop = (color) => js(SET, `(async () => {
    const c = new OffscreenCanvas(4200, 2400), g = c.getContext("2d"); g.fillStyle = "${color}"; g.fillRect(0, 0, 4200, 2400);
    const dt = new DataTransfer(); dt.items.add(new File([await c.convertToBlob({ type: "image/png" })], "${color}.png", { type: "image/png" }));
    document.dispatchEvent(new DragEvent("drop", { bubbles: true, cancelable: true, dataTransfer: dt }));
  })()`);
  const wall = () => js(SET, `document.querySelector('[data-a="fond-choix"][aria-pressed=true]')?.title ?? ""`);
  await drop("red");
  await until("rouge", async () => (await wall()) === "red");
  await drop("blue");
  await until("bleu", async () => (await wall()) === "blue");
  await click(SET, '[data-apercu][data-film=false]');
  const size = await until("aperçu", () => js(SET, `document.querySelector("#apercu img")?.naturalWidth`));
  assert.equal(size, 3840);
  assert.equal(await wall(), "blue", "l'aperçu ne change rien");
  await js(SET, `[...document.querySelectorAll("#apercu button")].at(-1).click()`);
  await click(SET, '[data-a="fond-precedent"]');
  await until("précédent", async () => (await wall()) === "red");
  await click(SET, '[data-i="regler:wallpaper"]');
});
await check("nouveaux widgets : calendrier, flux, système, batterie, et tableau de bord", async () => {
  await act("nouveau");
  await act("page-plus", { v: "minimale" });
  for (const kind of ["calendrier", "flux", "systeme", "batterie"]) await act("widget-plus", { v: kind });
  await until("widgets", () => js(NEW, `document.querySelectorAll(".w-calendrier,.w-flux,.w-systeme,.w-batterie").length === 4`));
  await until("mois", () => js(NEW, `document.querySelectorAll(".mois button").length >= 28 && !!document.querySelector(".mois .ici")`));
  await js(NEW, `document.querySelector(".mois .ici").click(); document.querySelector('.w-calendrier [placeholder^="Ajouter"]').value = "Dentiste"`);
  await click(NEW, '[data-a="date-plus"]');
  await until("date notée", () => js(NEW, `/Dentiste/.test(document.querySelector(".w-calendrier .defile").textContent) && !!document.querySelector(".mois .ici.note-ici")`));
  await js(NEW, `(() => { const i = document.querySelector(".w-flux input"); i.value = "${base}/flux.xml"; i.dispatchEvent(new Event("change", { bubbles: true })); })()`);
  await until("flux", () => js(NEW, `[...document.querySelectorAll(".w-flux .article")].map(a => a.textContent).join() === "Un & deux,Trois"`));
  await until("mémoire", () => js(NEW, `/[1-9][\\d,]* [MG]o/.test(document.querySelector(".mesures")?.textContent ?? "")`));
  await until("batterie", () => js(NEW, `document.querySelector(".batterie b").textContent !== "…"`));
  await act("page:tableau");
  const BOARD = "ferrox://tableau";
  await until("processus", () => js(BOARD, `document.querySelectorAll(".processus tbody tr").length >= 3 && /[1-9][\\d,]* [MG]o/.test(document.querySelector(".chiffres b").textContent)`));
  await act("fermer-actif");
  await click(NEW, ".pages button");
  for (const id of [3, 2]) await act("page-moins", { id });
  await until("page retirée", () => js(NEW, `!document.querySelector(".pages button")`));
  await act("fermer-actif");
});
await check("tâches et minuteur, gardés d’un onglet à l’autre", async () => {
  await act("nouveau");
  await until("panneau", () => js(NEW, `!!document.querySelector("#panneau .carte")`));
  await click(NEW, '#panneau [data-a="disposition"][data-v="travail"]');
  await until("champ", () => js(NEW, `!!document.querySelector("#tache")`));
  await type(NEW, "#tache", "Essayer Ferrox");
  await press(NEW, "#tache", "Enter");
  await until("tâche", () => js(NEW, `/Essayer Ferrox/.test(document.querySelector(".w-taches").textContent) && document.querySelector("#tache").value === ""`));
  await click(NEW, '[data-a="tache-choix"]');
  await until("tâche de la séance", () => js(NEW, `document.querySelector(".w-pomodoro .en-cours")?.textContent === "Essayer Ferrox"`));
  await click(NEW, '.w-pomodoro [data-a="minuteur-go"]');
  await until("compte à rebours", () => js(NEW, `/^24:5/.test(document.querySelector(".w-pomodoro [data-fin]").textContent)`));
  await click(NEW, '.w-pomodoro [data-a="minuteur-stop"]');
  await until("arrêt", () => js(NEW, `!!document.querySelector('.w-pomodoro [data-a="minuteur-go"]')`));
  await click(NEW, '#panneau [data-a="disposition"][data-v="ferrox"]');
  await act("fermer-actif");
});
await check("ambiances : plusieurs sons joués ensemble, puis arrêt", async () => {
  await act("nouveau");
  await until("panneau", () => js(NEW, `!!document.querySelector("#panneau .carte")`));
  await click(NEW, '#panneau [data-a="disposition"][data-v="detente"]');
  await until("lecteur", () => js(NEW, `!!document.querySelector('.w-ambiance [data-a="son"]')`));
  for (const n of [0, 1]) await click(NEW, `.w-ambiance [data-a="son"]:not([aria-pressed="true"])`), await sleep(300);
  await until("deux sons", () => top(`F.sons === 2`));
  await act("ambiance");
  await until("silence", () => top(`F.sons === 0`));
  await click(NEW, '#panneau [data-a="disposition"][data-v="ferrox"]');
  await act("fermer-actif");
});
await check("moteurs : mot-clé, ajout, refus d’une adresse invalide", async () => {
  await click(SET, "#aller-moteurs");
  const save = async (name, key, url) => {
    if (!await js(SET, `!!document.querySelector("#moteur-url")`)) await click(SET, '[data-a="moteur-modifier"][data-v="+"]');
    await until("formulaire", () => js(SET, `!!document.querySelector("#moteur-url")`));
    await js(SET, `[["nom", ${JSON.stringify(name)}], ["cle", ${JSON.stringify(key)}], ["url", ${JSON.stringify(url)}]].forEach(([n, v]) => { document.querySelector("#moteur-" + n).value = v; }); 0`);
    await click(SET, '[data-a="moteur-garder"]');
  };
  await save("Piège", "x", "javascript:alert('%s')");
  await until("refus", () => js(SET, `/https/.test(document.querySelector("#retour-moteur").textContent)`));
  await save("Essai", "g", base + "/form?q=%s");
  await until("mot-clé pris", () => js(SET, `/déjà/.test(document.querySelector("#retour-moteur").textContent)`));
  await save("Essai", "zz", base + "/form?q=%s");
  await until("ajouté", () => js(SET, `/Essai/.test(document.body.textContent) && !document.querySelector("#moteur-url")`));
  await act("nouveau");
  await visit("zz deux mots");
  await until("recherche", async () => (await targets()).some((t) => /\/form\?q=deux(\+|%20)mots$/.test(t.url)));
  await act("fermer-actif");
});
await check("onglets : épinglé, groupe, espace de travail", async () => {
  await sleep(500); // l'onglet du contrôle précédent finit de se fermer
  await act("nouveau");
  await until("onglet", () => js(NEW, "true"));
  const count = (await tabs()).length;
  await act("epingler");
  await until("épinglé en tête", () => top(`document.querySelector(".onglet").matches(".epingle.actif")`));
  await act("epingler");
  await until("détaché", () => top(`!document.querySelector(".epingle")`));
  const menu = async (button) => {
    await top(`(() => { const e = document.querySelector(".onglet.actif"), r = e.getBoundingClientRect(); e.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: r.x + 5, clientY: r.y + 5 })); })()`);
    await until(button, () => js("ferrox://pop", `!!document.querySelector('[data-a="${button}"]')`));
    await click("ferrox://pop", `[data-a="${button}"]`);
  };
  await menu("onglet-groupe-neuf");
  await until("groupe", () => top(`!!document.querySelector(".etiquette")`));
  await act("fermer-actif");
  await until("groupe vide retiré", () => top(`!document.querySelector(".etiquette")`));
  assert.equal((await tabs()).length, count - 1);
});
await check("mots de passe : chiffrés sur le disque, remplis au clic", async () => {
  await act("page:passwords");
  const PASS = "ferrox://passwords";
  await until("formulaire", () => js(PASS, `!!document.querySelector("#mdp-site")`));
  await js(PASS, `document.querySelector("#mdp-site").value = ${JSON.stringify("http://localhost:" + site.address().port)}; document.querySelector("#mdp-nom").value = "moi"; document.querySelector("#mdp-mot").value = "Tr3s-Secret"; 0`);
  await click(PASS, '[data-a="mdp-plus"]');
  await until("compte", () => js(PASS, `!!document.querySelector('[data-a="mdp-voir"]') && !document.body.textContent.includes("Tr3s-Secret")`));
  const files = readdirSync(data, { recursive: true, withFileTypes: true }).filter((f) => f.isFile() && !f.parentPath.includes("Chromium"));
  for (const f of files) assert.ok(!readFileSync(join(f.parentPath, f.name)).includes("Tr3s-Secret"), `en clair dans ${f.name}`);
  const page = `http://localhost:${site.address().port}/compte`;
  await visit(page);
  await until("clé", async () => (await tabs()).includes("Compte") && top(`!!document.querySelector('[data-a="remplir"]')`));
  assert.equal(await js(page, `document.querySelector("#mot").value`), "", "rempli sans clic");
  await click(TOP, '[data-a="remplir"]');
  await until("rempli", () => js(page, `document.querySelector("#mot").value === "Tr3s-Secret" && document.querySelector("#nom").value === "moi"`));
  await act("fermer-actif");
});
await check("retire les traqueurs connus, laisse passer le reste", async () => {
  await act("nouveau");
  await visit(base + "/form");
  await until("page", async () => (await tabs()).includes("Formulaire"));
  const load = (url) => js(base + "/form", `new Promise((r) => { const s = new Image(); s.onload = () => r("passe"); s.onerror = () => r("bloqué"); s.src = ${JSON.stringify(url)}; setTimeout(() => r("attente"), 4000); })`);
  assert.equal(await load("https://www.google-analytics.com/collect?v=1"), "bloqué");
  // Panneau du cadenas : ce qui a été bloqué, puis les données du site.
  await js(base + "/form", `document.cookie = "a=1"; localStorage.b = 2`);
  await until("compteur du site", () => top(`document.querySelector(".site small")?.textContent === "1"`));
  await click(TOP, ".site");
  await until("panneau", () => js("ferrox://pop", `/google-analytics\\.com/.test(document.body.textContent) && !!document.querySelector('[data-a="site-effacer"]')`));
  await click("ferrox://pop", '[data-a="site-effacer"]');
  await until("données effacées", () => js(base + "/form", `document.cookie === "" && localStorage.length === 0`));
  await click(TOP, ".site");
  await until("panneau", () => js("ferrox://pop", `!!document.querySelector('[data-v="muet"]')`));
  await click("ferrox://pop", '[data-v="muet"]');
  await until("muet", async () => /"mute":true/.test(readFileSync(join(data, "reglages.json"), "utf8")));
  await click(TOP, ".site");
  await until("panneau", () => js("ferrox://pop", `/Rendre le son/.test(document.body.textContent)`));
  await click("ferrox://pop", '[data-v="muet"]');
  await act("fermer-actif");
  await js(SET, "location.reload()").catch(() => {});
  await until("compteur", () => js(SET, `/bloquées[^0-9]*[1-9]/.test(document.querySelector('[data-nom="confidentialite"]').textContent)`));
});
await check("importe des favoris exportés, avec leurs dossiers", async () => {
  const html = `<DL><p><DT><A HREF="https://importe.fr/">Importé</A><DT><H3>Dev</H3><DL><p><DT><A HREF="https://dev.fr/">Dev</A></DL></DL>`;
  await js(SET, `F.send("import-fichier", { v: ${JSON.stringify(html)} })`);
  await until("aperçu", () => js(SET, `/2/.test(document.querySelector("#apercu-import").textContent)`));
  assert.doesNotMatch(await top(`document.querySelector("#favoris").textContent`), /Importé/, "importé avant l’accord");
  await click(SET, '[data-a="import-oui"]');
  await until("réponse", () => js(SET, `/Favoris : 2 ajoutés/.test(document.querySelector("#retour-import").textContent)`));
  assert.match(await top(`document.querySelector("#favoris").textContent`), /Importé(?!.*Dev)/);
});
await check("profils : fenêtre et données à part, suppression seulement une fois fermé", async () => {
  const profils = join(data, "Profils");
  await click(SET, '[data-a="profil-plus"]');
  const id = await until("dossier", () => existsSync(profils) && readdirSync(profils)[0]);
  const own = join(profils, id);
  try {
    await until("lancé par Ferrox", () => existsSync(join(own, "Chromium")));
    // En root (conteneur), Chromium refuse de partir sans « --no-sandbox », que Ferrox n’ajoute jamais de lui-même.
    spawn(exe, process.argv.slice(4), { cwd: dirname(exe), env: { ...process.env, FERROX_DATA: data, FERROX_PROFIL: id, HOME: home }, stdio: "ignore" });
    await until("profil ouvert", () => existsSync(join(own, "ouvert")) && existsSync(join(own, "reglages.json")));
    await js(SET, "location.reload()").catch(() => {});
    await until("marqué ouvert", () => js(SET, `document.querySelectorAll(".profil").length === 2 && !document.querySelector('[data-a="profil-moins"]')`));
    assert.equal(JSON.parse(readFileSync(join(own, "favoris.json"))).length, 0);
  } finally {
    process.kill(+readlinkSync(join(own, "Chromium/SingletonLock")).split("-").pop());
  }
  await sleep(500);
  await act("profil-moins", { id: +id });
  await until("supprimé", () => !existsSync(own));
  assert.ok(existsSync(join(data, "favoris.json")));
});
await check("panneau latéral : notes partagées, site épinglé, repli sans arrêt", async () => {
  const NOTES = "ferrox://notes", gone = (url) => async () => !(await targets()).some((t) => t.url.startsWith(url));
  await act("nouveau");
  await until("onglet", () => js("ferrox://newtab", "true"));
  await visit(base + "/form?panneau");
  await until("page", async () => (await targets()).some((t) => t.url.endsWith("?panneau")) && top(`(() => { const t = document.querySelector(".actif .titre").textContent; if (t !== "Accueil test") throw new Error(t); return true; })()`));
  const count = (await tabs()).length, width = () => js(base + "/form?panneau", "innerWidth");
  const full = await width();
  await act("panneau", { v: NOTES + "/" });
  await until("notes", () => js(NOTES, `!!document.querySelector("#notes")`));
  await type(NOTES, "#notes", "Une idée");
  await act("note-page");
  await until("page notée", () => js(NOTES, `/^Une idée\\nAccueil test\\nhttp:.*panneau/.test(document.querySelector("#notes").value)`));
  await until("place prise", async () => (await width()) === full - 400);
  await act("panneau", { v: NOTES + "/" });
  await until("replié", async () => (await width()) === full);
  await visit(base + "/form?epingle");
  await until("page", async () => (await targets()).some((t) => t.url.endsWith("?epingle")) && top(`(() => { const t = document.querySelector(".actif .titre").textContent; if (t !== "Accueil test") throw new Error(t); return true; })()`));
  await sleep(300); // même titre que la page précédente
  await act("panneau-plus");
  await until("site dans le panneau", async () => (await targets()).filter((t) => t.url.endsWith("?epingle")).length === 2);
  assert.equal((await tabs()).length, count, "le panneau ne compte pas comme un onglet");
  await act("panneau-moins");
  await until("panneau fermé", async () => (await targets()).filter((t) => t.url.endsWith("?epingle")).length === 1);
  await act("panneau", { v: NOTES + "/" });
  await act("panneau-fermer");
  await until("notes fermées", gone(NOTES));
  await act("fermer-actif");
});
await check("session enregistrée, puis rouverte dans un espace neuf", async () => {
  const HIST = "ferrox://history";
  await act("nouveau");
  await until("onglet", () => js("ferrox://newtab", "true"));
  await visit(base + "/form?session");
  await until("page", async () => (await targets()).some((t) => t.url.endsWith("?session")) && top(`(() => { const t = document.querySelector(".actif .titre").textContent; if (t !== "Accueil test") throw new Error(t); return true; })()`));
  await act("sessions-plus");
  await click(TOP, '[data-a="page:history"]');
  await until("session", () => js(HIST, `!!document.querySelector('[data-a="sessions-ouvrir"]')`));
  await click(HIST, '[data-a="sessions-ouvrir"]');
  const read = () => JSON.parse(readFileSync(join(data, "session.json")));
  const session = await until("espace neuf enregistré", () => [read()].find((x) => x.space && x.tabs.some((t) => t.space === x.space)));
  const inside = session.tabs.filter((t) => t.space === session.space).map((t) => t.url);
  assert.deepEqual(inside.sort(), session.kept[0].tabs.map((t) => t.url).sort());
  assert.ok(inside.includes(base + "/form?session"));
  for (const _ of inside) { await act("fermer-actif"); await sleep(300); }
  await act("espace-moins", { id: session.space });
  await until("retour", async () => (await tabs()).includes("Historique"));
});
await check("lecteurs : la musique d’un onglet se met en pause depuis la barre", async () => {
  const RADIO = base + "/radio", POP = "ferrox://pop", paused = () => js(RADIO, `document.querySelector("audio").paused`);
  await act("nouveau");
  await until("onglet", () => js("ferrox://newtab", "true"));
  await visit(RADIO);
  await until("page", async () => (await targets()).some((t) => t.url === RADIO) && js(RADIO, `!!document.querySelector("audio")`));
  await js(RADIO, `document.querySelector("audio").play()`);
  await act("menu-lecteurs");
  await until("lecteur", () => js(POP, `/Radio/.test(document.querySelector('[data-a="lecteur-jouer"]')?.textContent)`));
  await click(POP, '[data-a="lecteur-jouer"]');
  await until("pause", paused);
  await click(POP, '[data-a="lecteur-jouer"]');
  await until("reprise", async () => !(await paused()));
  await act("fermer-actif");
});
await check("capture : page entière, recadrage, fichier enregistré", async () => {
  const CAP = "ferrox://capture";
  await act("nouveau");
  await until("onglet", () => js("ferrox://newtab", "true"));
  await visit(base + "/form?capture");
  await until("page", async () => (await targets()).some((t) => t.url === base + "/form?capture"));
  await until("corps", () => js(base + "/form?capture", `document.readyState === "complete" && !!(document.body.style.height = "3000px")`));
  await sleep(300);
  await act("capture-page");
  const height = await until("image", () => js(CAP, `document.querySelector("canvas")?.height`));
  assert.ok(height >= 3000, `hauteur ${height}`);
  await js(CAP, `(() => {
    [...document.querySelectorAll("button")].find((b) => b.textContent === "Recadrer").click();
    const c = document.querySelector("canvas"), r = c.getBoundingClientRect(); c.setPointerCapture = () => {};
    const go = (type, x, y) => c["onpointer" + type]({ clientX: r.x + x, clientY: r.y + y, pointerId: 1 });
    go("down", 10, 10); go("move", 110, 60); go("up");
    [...document.querySelectorAll("button")].find((b) => b.textContent === "Enregistrer").click();
  })()`);
  const file = await until("fichier", () => js(CAP, `document.querySelector("[role=status]").textContent.split("Enregistrée : ")[1]`));
  const png = readFileSync(file);
  assert.ok(png.readUInt32BE(16) < 200 && png.readUInt32BE(20) < 100, "recadrée");
  assert.equal(await js(CAP, `fetch("/capture-image?x").then((r) => r.status)`), 403);
  await act("fermer-actif"); await act("fermer-actif");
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
await check("accessibilité : chaque contrôle a un nom, et le nom d’un réglage le commande", async () => {
  for (const page of ["settings", "downloads", "tableau", "passwords"]) {
    const url = "ferrox://" + page;
    await act("page:" + page);
    await until(page, () => js(url, `!!document.querySelector("#contenu *")`));
    const bad = JSON.parse(await js(url, `JSON.stringify([...document.querySelectorAll("button, a, input:not([type=hidden]), select, textarea")]
      .filter((e) => !(e.getAttribute("aria-label") || e.title || e.textContent || e.placeholder || (e.labels?.[0]?.control === e && e.labels[0].textContent) || "").trim())
      .concat([...document.querySelectorAll("label.reglage")].filter((l) => l.control?.matches("button"))).map((e) => e.outerHTML.slice(0, 160)))`));
    assert.deepEqual(bad, [], page);
    await act("fermer-actif");
  }
});

await check("anglais : tout l’écran change, sauf le contenu du Web, puis retour au français", async () => {
  const SET = "ferrox://settings", BAR = "ferrox://haut";
  await act("page:settings");
  await until("réglages", () => js(SET, `!!document.querySelector("#contenu h2")`));
  await act("regler:language", { v: "en" });
  await until("anglais", () => js(SET, `document.documentElement.lang === "en" && document.querySelector("[data-rubrique=confidentialite]")?.textContent.trim() === "Privacy"`));
  await until("barre", () => js(BAR, `document.getElementById("url")?.placeholder === "Search or enter an address" && !!document.querySelector("[data-a=menu]")`));
  // Rien d'accentué ne doit rester, hors noms propres.
  const left = JSON.parse(await js(SET, `(() => { const out = [], walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    while (walk.nextNode()) { const node = walk.currentNode; if (!node.parentElement.closest("script, textarea, .chemin") && /[à-ÿÀ-Ü«»]| [:;?!]/.test(node.nodeValue)) out.push(node.nodeValue.trim()); }
    return JSON.stringify(out); })()`));
  assert.deepEqual(left.filter((t) => !["Français", "Rosé Pine"].includes(t)), []);
  assert.equal(await js(SET, `(async () => { const box = document.createElement("p"); box.innerHTML = '<span class="titre">Historique</span>|<span>Historique</span>|<span>3 onglets</span>';
    document.body.append(box); await 0; const text = box.textContent; box.remove(); return text; })()`), "Historique|History|3 tabs");
  await act("regler:language", { v: "fr" });
  await until("français", () => js(SET, `document.querySelector("[data-rubrique=confidentialite]")?.textContent.trim() === "Confidentialité"`));
  await until("barre", () => js(BAR, `document.getElementById("url")?.placeholder === "Rechercher ou saisir une adresse"`));
  await act("fermer-actif");
});

await check("nouvel onglet : le bouton loupe lance la recherche", async () => {
  await act("nouveau");
  await until("champ", () => js("ferrox://newtab", `!!document.querySelector("#chercher")`));
  await type("ferrox://newtab", "#chercher", base + "/form?loupe");
  await click("ferrox://newtab", ".recherche button");
  await until("page", async () => (await targets()).some((t) => t.url.endsWith("/form?loupe")));
  await act("fermer-actif");
});
await check("onglets fermés : liste, puis retour à leur place", async () => {
  const HIST = "ferrox://history", count = (await tabs()).length;
  await click(TOP, '[data-a="page:history"]');
  await until("liste", () => js(HIST, `!!document.querySelector("#fermes .lien")`));
  assert.equal(await js(HIST, `/Onglet privé|Nouvel onglet/.test(document.querySelector("#fermes").textContent)`), false);
  await click(HIST, "#fermes .lien");
  await until("onglet rendu", async () => (await tabs()).length > count);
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
// Extension posée pendant que Ferrox est fermé : elle n’est chargée qu’au démarrage.
const essai = join(data, "extensions/essai");
mkdirSync(essai, { recursive: true });
writeFileSync(join(essai, "manifest.json"), JSON.stringify({ manifest_version: 3, name: "Essai", version: "1", permissions: ["tabs", "storage"], action: { default_popup: "p.html" } }));
writeFileSync(join(essai, "p.html"), `<title>Essai</title><p id=o></p><script src=p.js></script>`);
writeFileSync(join(essai, "p.js"), `chrome.storage.local.set({ a: 1 }).then(() => chrome.storage.local.get("a")).then(async (s) => { document.title = "Essai " + s.a; o.textContent = JSON.stringify([await chrome.tabs.query({}), await chrome.tabs.query({ active: true, currentWindow: true })]); });`);
const kept = JSON.parse(readFileSync(join(data, "reglages.json"), "utf8"));
writeFileSync(join(data, "reglages.json"), JSON.stringify({ ...kept, extensions: { essai: true } }));
await check("restaure la session, onglets en veille, et ouvre l’adresse reçue", async () => {
  await start(base + "/deux");
  await until("onglets", async () => (await tabs()).length === before.length + 1);
  assert.equal(await top(`document.querySelectorAll(".onglet.dort").length`), before.length);
  await until("actif", () => top(`document.querySelector(".actif .titre").textContent.startsWith("Deux")`));
});
await check("extension : sa fenêtre s’ouvre dans le panneau, avec ses propres droits", async () => {
  await act("menu-extensions");
  await until("menu", () => js("ferrox://pop", `[...document.querySelectorAll('[data-a="panneau"]')].some((b) => /Essai/.test(b.textContent))`));
  const count = (await tabs()).length;
  await click("ferrox://pop", '[data-a="panneau"]');
  await until("fenêtre", async () => (await js("chrome-extension://", "document.title")) === "Essai 1");
  assert.equal((await tabs()).length, count);
  if (process.env.VOIR) console.log(await js("chrome-extension://", "document.querySelector('#o').textContent"));
  await act("panneau-fermer");
});
await check("un second lancement ouvre un onglet dans la fenêtre existante", async () => {
  const count = (await tabs()).length, first = child;
  await start(base + "/form");
  await until("onglet", async () => (await tabs()).length === count + 1);
  child = first;
});
await check("quitte encore proprement, en effaçant ce qui a été demandé", async () => {
  await until("historique écrit", () => /form/.test(readFileSync(join(data, "historique.json"), "utf8")));
  for (const key of ["wipe_history", "wipe_data"]) await act("regler:" + key, { v: "true" });
  await act("quitter").catch(() => {}); // le navigateur peut mourir avant de répondre
  assert.equal(await Promise.race([child.done, sleep(8000).then(() => "bloqué")]), 0);
  for (const name of ["historique.json", "Chromium/Default/Cookies", "Chromium/Default/Local Storage"]) assert.ok(!existsSync(join(data, name)), name);
  assert.ok(existsSync(join(data, "favoris.json")));
});
child.kill(); site.close();
const failed = checks.filter((c) => !c[0]).length;
console.log(`${checks.length - failed}/${checks.length} contrôles réussis — profil : ${home}`);
process.exit(failed ? 1 : 0);
