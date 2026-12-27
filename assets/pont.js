// Pont minimal : le rendu et la logique sont en Rust. Ce fichier applique le HTML reçu
// et renvoie les gestes de l'utilisateur, rien d'autre.
(() => {
  const $ = (id) => document.getElementById(id);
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
  let section = "modules", query = "";
  const plain = (text) => text.toLowerCase().normalize("NFD").replace(/\p{M}/gu, "");
  const sort = () => {
    const words = plain(query).split(/\s+/).filter(Boolean);
    const hit = (el) => { const text = plain(el.textContent); return words.every((w) => text.includes(w)); };
    let found = false;
    for (const part of document.querySelectorAll("section[data-nom]")) {
      const whole = words.length > 0 && hit(part.querySelector("h2"));
      let any = whole;
      for (const el of part.querySelectorAll(".reglage, .module, .theme")) {
        el.hidden = !whole && !hit(el);
        any ||= !el.hidden;
      }
      part.hidden = words.length ? !any : part.dataset.nom !== section;
      found ||= !part.hidden;
    }
    $("rien").hidden = found;
    for (const el of document.querySelectorAll("[data-rubrique]")) {
      const here = !words.length && el.dataset.rubrique === section;
      el.classList.toggle("ici", here);
      if (here) el.setAttribute("aria-current", "true"); else el.removeAttribute("aria-current");
    }
  };

  let dragged = null, waiting = {};
  const patch = (regions) => {
    for (const [id, html] of Object.entries(regions)) {
      const el = $(id);
      // Les réglages ont pu être modifiés à l'écran depuis : même HTML ne veut pas dire même état.
      if (!el || (el._html === html && !settings)) continue;
      if (dragged && el.contains(dragged)) { waiting[id] = html; continue; }
      const focus = el.contains(document.activeElement) && document.activeElement.id;
      el._html = html;
      el.innerHTML = html;
      if (focus) $(focus)?.focus();
      const auto = el.querySelector("[autofocus]");
      if (auto) { auto.focus(); auto.select?.(); }
      el.querySelector(".actif")?.scrollIntoView({ block: "nearest", inline: "nearest" });
    }
    if (settings && $("filtre")) { $("filtre").value = query; sort(); }
  };

  window.F = {
    patch,
    css: (text, classes) => { $("theme").textContent = text; document.documentElement.className = classes; },
    url: (text, force) => {
      const el = $("url");
      if (el && (force || document.activeElement !== el)) el.value = text;
    },
    focus: (id) => { const el = $(id); el?.focus(); el?.select?.(); },
    copy: (text) => {
      const once = (e) => { e.clipboardData.setData("text/plain", text); e.preventDefault(); };
      document.addEventListener("copy", once, { once: true });
      document.execCommand("copy");
    },
  };

  const popup = document.documentElement.dataset.vue === "pop";
  document.addEventListener(popup ? "mousedown" : "click", (e) => {
    const link = e.target.closest("[data-rubrique]");
    if (link) { section = link.dataset.rubrique; query = $("filtre").value = ""; sort(); return scrollTo(0, 0); }
    const el = e.target.closest("[data-a]");
    if (!el || e.button) return;
    const box = el.getBoundingClientRect();
    if (el.dataset.lit) return send(el.dataset.a, { ...args(el), v: $(el.dataset.lit).value });
    send(el.dataset.a, { ...args(el), x: Math.round(box.right), y: Math.round(box.bottom) });
  });
  document.addEventListener("auxclick", (e) => {
    const el = e.target.closest("[data-m]");
    if (el && e.button === 1) send(el.dataset.m, args(el));
  });
  document.addEventListener("input", (e) => {
    const el = e.target;
    if (el.type === "file") {
      const file = el.files[0];
      if (!file) return;
      const reader = new FileReader();
      reader.onload = () => send(el.dataset.i, { v: reader.result });
      return reader.readAsDataURL(file);
    }
    if (el.id === "filtre") { query = el.value; return sort(); }
    if (!el.dataset.i) return;
    const v = el.type === "checkbox" ? String(el.checked) : el.value;
    if (el.nextElementSibling?.tagName === "OUTPUT") el.nextElementSibling.value = v;
    const more = { v };
    if (el.id === "url") {
      const box = el.closest(".omni").getBoundingClientRect();
      Object.assign(more, { x: Math.round(box.left), y: Math.round(box.bottom), w: Math.round(box.width) });
    }
    send(el.dataset.i, more);
  });
  document.addEventListener("keydown", (e) => {
    const el = e.target;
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

  document.addEventListener("dragstart", (e) => {
    dragged = e.target.closest?.("[data-glisse]");
    if (dragged) e.dataTransfer.effectAllowed = "move"; else e.preventDefault();
  });
  document.addEventListener("dragover", (e) => { if (dragged) e.preventDefault(); });
  document.addEventListener("drop", (e) => {
    e.preventDefault();
    const target = e.target.closest?.("[data-glisse]");
    if (dragged && target && target !== dragged) {
      send("deplacer", { id: +dragged.dataset.id, v: target.dataset.id });
    }
  });
  document.addEventListener("dragend", () => { dragged = null; patch(waiting); waiting = {}; });

  if (document.documentElement.dataset.vue === "newtab") {
    const tick = () => {
      const now = new Date(), clock = $("heure");
      if (!clock) return;
      clock.textContent = now.toLocaleTimeString("fr-FR", { hour: "2-digit", minute: "2-digit" });
      $("date").textContent = now.toLocaleDateString("fr-FR", { weekday: "long", day: "numeric", month: "long" });
    };
    setInterval(tick, 5000);
    const base = patch;
    window.F.patch = (r) => { base(r); tick(); };
  }
  send("pret", { v: document.documentElement.dataset.vue });
})();
