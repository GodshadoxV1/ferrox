// Pont minimal : le rendu et la logique sont en Rust. Ce fichier applique le HTML reçu
// et renvoie les gestes de l'utilisateur, rien d'autre.
(() => {
  const $ = (id) => document.getElementById(id);
  const LANG = document.documentElement.lang === "en" ? "en-GB" : "fr-FR";
  const token = document.documentElement.dataset.jeton;
  let queue = Promise.resolve();
  const send = (a, more) => {
    const body = JSON.stringify({ a, ...more });
    // Une requête à la fois : l'ordre des frappes est garanti.
    queue = queue.then(() => fetch("/api", { method: "POST", headers: { "X-Ferrox": token }, body })).catch(() => {});
  };
  const args = (el) => ({ id: +el.dataset.id || 0, v: el.dataset.v || "" });

  // Page Réglages : une rubrique à la fois, ou tout ce qui correspond au texte cherché.
  const settings = document.documentElement.dataset.vue === "settings";
  const newtab = document.documentElement.dataset.vue === "newtab";
  let section = newtab ? "fonds" : "apparence", query = "", step = 0;
  const plain = (text) => text.toLowerCase().normalize("NFD").replace(/\p{M}/gu, "");
  const sort = () => {
    const words = plain(query).split(/\s+/).filter(Boolean);
    const hit = (el) => { const text = plain(el.textContent); return words.every((w) => text.includes(w)); };
    let found = false;
    for (const part of document.querySelectorAll("section[data-nom]")) {
      let any = false;
      for (const card of part.querySelectorAll(".carte")) {
        const whole = !words.length || hit(card.querySelector("h2"));
        card.hidden = !whole;
        for (const el of card.querySelectorAll(".reglage, .module, .theme, .reglage-widget")) {
          el.hidden = !whole && !hit(el);
          if (!el.hidden) card.hidden = false;
        }
        any ||= !card.hidden;
      }
      part.hidden = words.length ? !any : part.dataset.nom !== section;
      found ||= !part.hidden;
    }
    if (settings) $("rien").hidden = found;
    for (const el of document.querySelectorAll("[data-rubrique]")) {
      const here = !words.length && el.dataset.rubrique === section;
      el.classList.toggle("ici", here);
      if (here) el.setAttribute("aria-current", "true"); else el.removeAttribute("aria-current");
    }
  };

  // Assistant de démarrage : une étape à la fois.
  const steps = () => {
    const all = document.querySelectorAll("[data-etape]");
    all.forEach((el, n) => { el.hidden = n !== step; });
    if (!all.length) return;
    document.querySelector('[data-pas="-1"]').disabled = step === 0;
    document.querySelector('[data-pas="1"]').textContent = step === all.length - 1 ? "Commencer" : "Continuer";
  };

  // Historique : heure locale, et un titre par jour.
  const days = () => {
    const now = new Date(), yesterday = new Date();
    yesterday.setDate(now.getDate() - 1);
    let last, list;
    for (const el of document.querySelectorAll("time[data-t]")) {
      const inside = el.closest(".liste");
      if (inside !== list) { list = inside; last = undefined; }
      const when = new Date(el.dataset.t * 1000), day = when.toDateString();
      el.removeAttribute("data-t");
      el.textContent = when.toLocaleTimeString(LANG, { hour: "2-digit", minute: "2-digit" });
      if (day === last) continue;
      last = day;
      const title = document.createElement("h2");
      title.textContent = day === now.toDateString() ? "Aujourd’hui" : day === yesterday.toDateString() ? "Hier"
        : when.toLocaleDateString(LANG, { weekday: "long", day: "numeric", month: "long", year: "numeric" });
      el.closest(".element").before(title);
    }
  };

  let dragged = null, waiting = {};
  const patch = (regions) => {
    for (const [id, html] of Object.entries(regions)) {
      const el = $(id);
      // Les réglages ont pu être modifiés à l'écran depuis : même HTML ne veut pas dire même état.
      if (!el || (el._html === html && !settings && id !== "panneau")) continue;
      if (dragged && el.contains(dragged)) { waiting[id] = html; continue; }
      const focus = el.contains(document.activeElement) && document.activeElement.id;
      const open = [...el.querySelectorAll("details[open]")].map((d) => d.id);
      const scroll = el.querySelector(".rubriques")?.scrollTop;
      el._html = html;
      el.innerHTML = html;
      window.traduire?.(el); // tout de suite : la recherche lit le texte affiché
      for (const name of open) if ($(name)) $(name).open = true;
      if (scroll) el.querySelector(".rubriques").scrollTop = scroll;
      if (focus) $(focus)?.focus();
      const auto = el.querySelector("[autofocus]");
      if (auto) { auto.focus(); auto.select?.(); }
      el.querySelector(".actif")?.scrollIntoView({ block: "nearest", inline: "nearest" });
    }
    if (settings && $("filtre")) $("filtre").value = query;
    if (settings || regions.panneau) sort();
    days();
    steps();
  };

  if (document.documentElement.dataset.vue === "haut") {
    // Les pages à heure fixe suivent l'heure d'ici, changement d'heure compris.
    const zone = () => send("fuseau", { v: String(-new Date().getTimezoneOffset()) });
    zone();
    setInterval(zone, 600000);
  }

  window.F = {
    patch, send,
    section: (name, text = "") => { section = name || section; query = text; if (settings && $("filtre")) $("filtre").value = text; sort(); },
    vider: (id) => { if ($(id)) $(id).value = ""; },
    css: (text, classes) => { $("theme").textContent = text; document.documentElement.className = classes; },
    url: (text, force) => {
      const el = $("url");
      // Le champ reste « actif » quand le clavier passe à la page : seule une saisie en cours est à protéger.
      if (el && (force || document.activeElement !== el || !document.hasFocus())) el.value = text;
    },
    focus: (id) => { const el = $(id); el?.focus(); el?.select?.(); },
    copy: (text) => {
      const once = (e) => { e.clipboardData.setData("text/plain", text); e.preventDefault(); };
      document.addEventListener("copy", once, { once: true });
      document.execCommand("copy");
    },
  };

  // Fond d'écran : envoi par morceaux, puis conversion si Chromium ne sait pas lire la vidéo.
  const post = async (path, body) => {
    const answer = await fetch(path, { method: "POST", headers: { "X-Ferrox": token }, body });
    if (!answer.ok) throw new Error(await answer.text() || "Import interrompu.");
    return answer;
  };
  // Vignette de la bibliothèque : une petite image, pour ne pas ouvrir dix vidéos dans les réglages.
  const thumbnail = async (image, w, h) => {
    const canvas = new OffscreenCanvas(400, Math.max(1, Math.round(400 * h / w)));
    canvas.getContext("2d").drawImage(image, 0, 0, canvas.width, canvas.height);
    await post("/fond-mini", await canvas.convertToBlob({ type: "image/jpeg", quality: .8 }).then((blob) => blob.arrayBuffer()));
  };
  // Une image plus grande que la 4K ne se voit pas mieux, mais occupe largeur × hauteur × 4 octets en mémoire.
  const shrink = async (file) => {
    if (!/^image\/(jpeg|png)$/.test(file.type) || document.querySelector('[data-i="regler:wall_shrink"]')?.checked === false) return file;
    const image = await createImageBitmap(file).catch(() => null);
    if (!image) return file;
    const scale = Math.max(3840 / image.width, 2160 / image.height);
    if (scale >= 1) { image.close(); return file; }
    const canvas = new OffscreenCanvas(Math.round(image.width * scale), Math.round(image.height * scale));
    canvas.getContext("2d").drawImage(image, 0, 0, canvas.width, canvas.height);
    image.close();
    return new File([await canvas.convertToBlob({ type: "image/jpeg", quality: .93 })], file.name, { type: "image/jpeg" }); // WebP figerait la page plusieurs secondes
  };
  const readable = async (file) => {
    const image = await createImageBitmap(file).catch(() => null);
    if (image) {
      await thumbnail(image, image.width, image.height);
      image.close();
      return true;
    }
    const video = document.createElement("video");
    video.muted = true;
    video.src = URL.createObjectURL(file);
    const ok = await new Promise((done) => {
      video.onloadeddata = () => done(video.videoWidth > 0);
      video.onerror = () => done(false);
    });
    if (ok) await thumbnail(video, video.videoWidth, video.videoHeight);
    URL.revokeObjectURL(video.src);
    return ok;
  };
  const convert = async (say) => {
    let encoder, failure, stored = Promise.resolve(), count = 0;
    try {
      for (;;) {
        const answer = await post("/film-image");
        if (answer.status === 204) break;
        const info = (name) => +answer.headers.get(name);
        const w = info("X-Largeur"), h = info("X-Hauteur"), total = info("X-Total");
        const frame = new VideoFrame(await answer.arrayBuffer(), { format: "I420", codedWidth: w, codedHeight: h, timestamp: info("X-Instant") });
        if (!encoder) {
          await thumbnail(frame, w, h);
          const scale = Math.min(1, 1920 / Math.max(w, h)), even = (n) => Math.round(n * scale / 2) * 2;
          const width = even(w), height = even(h), rate = total * 1000 / info("X-Duree") || 30;
          encoder = new VideoEncoder({
            output: (chunk) => {
              const data = new Uint8Array(chunk.byteLength);
              chunk.copyTo(data);
              const path = `/film-bloc?t=${chunk.timestamp}&k=${+(chunk.type === "key")}&l=${width}&h=${height}`;
              stored = stored.then(() => post(path, data)).catch((e) => { failure ??= e; });
            },
            error: (e) => { failure ??= e; },
          });
          encoder.configure({ codec: "vp09.00.51.08", width, height, framerate: rate, latencyMode: "realtime",
            bitrate: Math.min(16e6, Math.max(1e6, width * height * rate * .12)) });
        }
        if (failure) throw failure;
        encoder.encode(frame, { keyFrame: count++ % 120 === 0 });
        frame.close();
        while (encoder.encodeQueueSize > 4 && !failure) await new Promise((done) => setTimeout(done, 5));
        if (failure) throw failure;
        say(`Conversion de la vidéo : ${Math.round(count / total * 100)} %`);
      }
      await encoder?.flush();
      await stored;
      if (failure) throw failure;
    } finally { if (encoder?.state === "configured") encoder.close(); }
  };
  const STEP = 4 << 20;
  const upload = async (file, first, say) => {
    for (let at = 0; at === 0 || at < file.size; at += STEP) {
      await post(at ? "/fond-suite" : first, await file.slice(at, at + STEP).arrayBuffer());
      say(`Copie de ${file.name} : ${Math.round(Math.min(1, (at + STEP) / file.size) * 100)} %`);
    }
  };
  let importing = false;
  // Un fichier à la fois : le serveur n'a qu'une place pour celui en cours.
  const adopt = async (files, sound) => {
    const say = (text) => { const el = $("retour-fond"); if (el && !sound) el.textContent = text; };
    if (importing) return say("Un import est déjà en cours.");
    importing = true;
    const failed = [];
    for (const original of files) {
      const file = sound ? original : await shrink(original);
      try {
        await upload(file, sound ? "/son-debut" : "/fond-debut", say);
        const ok = sound || await readable(file);
        if (!ok) await convert(say);
        send(sound ? "son-ajout" : "fond", { v: ok ? "" : "film", k: file.name });
        await queue;
      } catch (e) { failed.push(`${file.name} : ${e.message}`); }
    }
    importing = false;
    // Après la mise à jour de la page, qui efface ce texte.
    if (failed.length) setTimeout(() => (sound || !$("retour-fond") ? alert(failed.join("\n")) : say(failed.join(" · "))), 300);
  };

  // Un fond en grand, sans l'adopter.
  const preview = (id, film) => {
    const box = Object.assign(document.createElement("dialog"), { id: "apercu" });
    const view = film ? Object.assign(document.createElement("video"), { muted: true, loop: true, autoplay: true }) : Object.assign(document.createElement("img"), { alt: "" });
    view.src = `/fond?${id}`;
    const button = (text, act) => {
      const el = Object.assign(document.createElement("button"), { className: "btn", textContent: text });
      el.onclick = () => { act?.(); box.close(); };
      return el;
    };
    const bar = document.createElement("div");
    bar.append(button("Utiliser ce fond", () => send("fond-choix", { v: id })), button("Fermer"));
    box.append(view, bar);
    box.onclose = () => box.remove();
    document.body.append(box);
    box.showModal();
  };

  // Liste à réordonner : par glisser, ou avec les flèches.
  const reorder = (item, before) => {
    const list = item.closest("[data-range]");
    list.insertBefore(item, before);
    item.focus();
    send(list.dataset.range, { v: [...list.querySelectorAll("[data-cle]")].map((el) => el.dataset.cle).join(" ") });
  };

  const popup = document.documentElement.dataset.vue === "pop";
  // Une suggestion part dès l'appui : au relâchement, la barre d'adresse a perdu le clavier et la liste est fermée.
  for (const type of popup ? ["mousedown", "click"] : ["click"]) document.addEventListener(type, (e) => {
    if (popup && (type === "mousedown") !== !!e.target.closest('[data-a="suggestion"]')) return;
    const link = e.target.closest("[data-rubrique]");
    if (link) {
      section = link.dataset.rubrique;
      query = "";
      if (settings) $("filtre").value = "";
      sort();
      return (newtab ? $("panneau").querySelector(".rubriques") : window).scrollTo(0, 0);
    }
    const move = e.target.closest("[data-pas]");
    if (move) {
      step += +move.dataset.pas;
      if (step >= document.querySelectorAll("[data-etape]").length) return send("bienvenue-fin");
      steps();
      return scrollTo(0, 0);
    }
    if (e.target.closest("button[data-edition]")) return window.F.edition ? window.F.edition(true) : send("edition");
    const look = e.target.closest("[data-apercu]");
    if (look) return preview(look.dataset.apercu, look.dataset.film === "true");
    const help = e.target.closest(".aide");
    if (help) {
      e.preventDefault(); // dans un <label>, le clic changerait aussi le réglage
      const text = help.parentElement.querySelector("small");
      text.hidden = !text.hidden;
      return help.setAttribute("aria-expanded", String(!text.hidden));
    }
    const el = e.target.closest("[data-a]");
    if (!el || e.button) return;
    if (el.dataset.sur && !el.dataset.vu) {
      const [html, label] = [el.innerHTML, el.dataset.sur];
      el.dataset.vu = "1";
      el.textContent = label;
      setTimeout(() => { if (el.isConnected) { delete el.dataset.vu; el.innerHTML = html; } }, 4000);
      return;
    }
    const box = el.getBoundingClientRect();
    if (el.dataset.lit) {
      const fields = el.dataset.lit.split(" ").map($);
      const v = fields.map((field) => field.value).join("\n");
      if ("vider" in el.dataset) for (const field of fields) field.value = "";
      return send(el.dataset.a, { ...args(el), v });
    }
    send(el.dataset.a, { ...args(el), x: Math.round(box.right), y: Math.round(box.bottom) });
  });
  document.addEventListener("auxclick", (e) => {
    const el = e.target.closest("[data-m]");
    if (el && e.button === 1) send(el.dataset.m, args(el));
  });
  document.addEventListener("contextmenu", (e) => {
    const el = e.target.closest("[data-d]");
    if (!el) return;
    e.preventDefault();
    send(el.dataset.d, { ...args(el), x: e.clientX, y: e.clientY });
  });
  document.addEventListener("change", (e) => { if (e.target.dataset.c) send(e.target.dataset.c, { v: e.target.value }); });
  document.addEventListener("input", (e) => {
    const el = e.target;
    if (el.type === "file") {
      const files = [...el.files];
      el.value = ""; // choisir deux fois le même fichier doit marcher
      if (el.dataset.i === "fond" || el.dataset.i === "son-fichier") return adopt(files, el.dataset.i !== "fond");
      return files.forEach((file) => file.text().then((v) => send(el.dataset.i, { v })));
    }
    if (el.id === "filtre") { query = el.value; return sort(); }
    if (el.id === "filtre-liste") {
      for (const row of document.querySelectorAll(".element")) row.hidden = !plain(row.textContent).includes(plain(el.value));
      return;
    }
    if (!el.dataset.i) return;
    const v = el.type === "checkbox" ? String(el.checked) : el.value;
    if (el.nextElementSibling?.tagName === "OUTPUT") el.nextElementSibling.value = v;
    const more = { v, id: +el.dataset.id || 0 };
    if (el.id === "url") {
      const box = el.closest(".omni").getBoundingClientRect();
      Object.assign(more, { x: Math.round(box.left), y: Math.round(box.bottom), w: Math.round(box.width) });
    }
    send(el.dataset.i, more);
  });
  document.addEventListener("keydown", (e) => {
    const el = e.target, box = el.closest?.(".chercher");
    if (box && (e.key === "ArrowDown" || e.key === "ArrowUp")) {
      const all = [$("chercher"), ...box.querySelectorAll(".ligne")];
      e.preventDefault();
      return all[all.indexOf(el) + (e.key === "ArrowDown" ? 1 : -1)]?.focus();
    }
    if (box && e.key === "Escape") return el.blur();
    if (el.dataset?.cle && ["ArrowLeft", "ArrowRight"].includes(e.key)) {
      const near = e.key === "ArrowLeft" ? el.previousElementSibling : el.nextElementSibling;
      if (near) reorder(el, e.key === "ArrowLeft" ? near : near.nextSibling);
      return e.preventDefault();
    }
    // Onglets et étiquettes se choisissent aussi au clavier.
    if (el.getAttribute?.("role") === "tab" && (e.key === "Enter" || e.key === " ")) return el.click();
    if (el.dataset?.touches) {
      const names = { Enter: e.altKey ? "alt-entree" : e.shiftKey ? "maj-entree" : "entree", Escape: "echap" };
      if (el.id === "url") Object.assign(names, { ArrowDown: "bas", ArrowUp: "haut" });
      const name = names[e.key];
      if (!name || e.isComposing) return;
      e.preventDefault();
      send(el.dataset.touches, { v: el.value, k: name });
    }
  });
  document.addEventListener("focusout", (e) => { if (e.target.id === "url") send("omni-sort"); });
  document.addEventListener("focusin", (e) => { if (e.target.id === "url") e.target.select(); });
  // Le clic qui donne le clavier à l'adresse la sélectionne en entier : sans cela, il y placerait le curseur.
  // Le champ reste l'élément actif quand la page a le clavier : c'est `blur` de la fenêtre qui le dit.
  let entering = false, away = false;
  window.addEventListener("blur", () => { away = true; });
  document.addEventListener("keydown", () => { away = false; }, true);
  document.addEventListener("pointerdown", (e) => {
    entering = e.target.id === "url" && (away || document.activeElement !== e.target);
    away = false;
  }, true);
  document.addEventListener("click", (e) => {
    const el = e.target;
    // Au tour suivant : Chromium ne replace le curseur qu'après `click`.
    if (entering) setTimeout(() => { if (el.selectionStart === el.selectionEnd) el.select(); });
    entering = false;
  }, true);

  document.addEventListener("dragstart", (e) => {
    dragged = e.target.closest?.("[data-glisse], [data-cle]");
    if (dragged) e.dataTransfer.effectAllowed = "move"; else e.preventDefault();
  });
  // Fichiers venus du bureau : des fonds d'écran, sur Nouvel onglet et dans les réglages.
  const files = (e) => (newtab || settings) && !dragged && e.dataTransfer.types.includes("Files");
  const over = (on) => document.documentElement.classList.toggle("depot", on);
  document.addEventListener("dragover", (e) => { if (dragged || files(e)) e.preventDefault(); if (files(e)) over(true); });
  document.addEventListener("dragleave", (e) => { if (!e.relatedTarget) over(false); });
  document.addEventListener("drop", (e) => {
    e.preventDefault();
    over(false);
    if (files(e)) return adopt([...e.dataTransfer.files]);
    const target = e.target.closest?.("[data-glisse], [data-cle]");
    if (dragged?.dataset.cle && target?.dataset.cle && target !== dragged) {
      const box = target.getBoundingClientRect();
      reorder(dragged, e.clientX < box.left + box.width / 2 ? target : target.nextSibling);
    } else if (dragged?.dataset.id && target?.dataset.id && target !== dragged) {
      send("deplacer", { id: +dragged.dataset.id, v: target.dataset.id });
    }
  });
  document.addEventListener("dragend", () => { dragged = null; patch(waiting); waiting = {}; });

  // La barre du haut ne se ferme jamais : c'est elle qui rapporte le mode clair ou sombre du système.
  if (document.documentElement.dataset.vue === "haut") {
    const system = matchMedia("(prefers-color-scheme: dark)");
    system.addEventListener("change", () => send("systeme", { v: String(system.matches) }));
    send("systeme", { v: String(system.matches) });
  }
  // Après le script propre à la page, qui complète F.
  setTimeout(() => send("pret", { v: document.documentElement.dataset.vue }));
})();
