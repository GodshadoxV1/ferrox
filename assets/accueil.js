
// Page Nouvel onglet : ce qui dépend de l'heure locale, le fond, et l'éditeur de la grille.
(() => {
  const F = window.F, root = document.documentElement, $ = (id) => document.getElementById(id);
  const page = $("contenu"), COLS = 24, ROWS = 16;
  const all = (selector) => page.querySelectorAll(selector);

  // Heure, date, minuteurs --------------------------------------------------
  const formats = new Map();
  const format = (zone, options) => {
    const key = zone + JSON.stringify(options);
    if (!formats.has(key)) {
      let made;
      try { made = new Intl.DateTimeFormat("fr-FR", { ...options, timeZone: zone || undefined }); }
      catch { made = new Intl.DateTimeFormat("fr-FR", options); } // fuseau inconnu : celui de l'ordinateur
      formats.set(key, made);
    }
    return formats.get(key);
  };
  const DATES = {
    longue: { weekday: "long", day: "numeric", month: "long" },
    complete: { weekday: "long", day: "numeric", month: "long", year: "numeric" },
    courte: { day: "2-digit", month: "2-digit", year: "numeric" },
  };
  const write = (el, text) => { if (el.textContent !== text) el.textContent = text; };
  const two = (n) => String(n).padStart(2, "0");
  const tick = () => {
    const now = new Date();
    for (const el of all("[data-heure]")) {
      const { heure, secondes, fuseau } = el.dataset;
      if (heure === "aiguilles") {
        const parts = format(fuseau, { hour: "numeric", minute: "numeric", second: "numeric", hour12: false }).formatToParts(now);
        const [h, m, s] = ["hour", "minute", "second"].map((type) => +parts.find((p) => p.type === type).value);
        const turn = (name, angle) => el.querySelector(name)?.setAttribute("transform", `rotate(${angle} 50 50)`);
        turn(".h", (h % 12) * 30 + m / 2);
        turn(".m", m * 6 + s / 10);
        turn(".s", s * 6);
      } else {
        const second = secondes === "oui" ? { second: "2-digit" } : {};
        write(el, format(fuseau, { hour: "2-digit", minute: "2-digit", hour12: heure === "12", ...second }).format(now));
      }
    }
    for (const el of all("[data-date]")) {
      const zone = el.closest(".widget").querySelector("[data-fuseau]")?.dataset.fuseau || "";
      write(el, format(zone, DATES[el.dataset.date] ?? DATES.longue).format(now));
    }
    for (const el of all("[data-fin]")) {
      const end = +el.dataset.fin, total = +el.dataset.total;
      const left = end ? Math.max(0, Math.round(end - now / 1000)) : +el.dataset.reste;
      write(el.firstElementChild, left >= 3600 ? `${Math.floor(left / 3600)}:${two(Math.floor(left / 60) % 60)}:${two(left % 60)}` : `${two(Math.floor(left / 60))}:${two(left % 60)}`);
      el.lastElementChild.value = total - left;
    }
  };
  const today = Math.floor((Date.now() - new Date().getTimezoneOffset() * 60_000) / 86_400_000), luck = Math.random();
  const LANG = root.lang === "en" ? "en-GB" : "fr-FR";
  const iso = (d) => `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}`;
  // Décalage en mois de chaque calendrier : il survit au rendu suivant.
  const months = new Map();
  const month = (el) => {
    const box = el.closest(".widget"), id = box.dataset.w, day = new Date(), here = iso(day), noted = el.dataset.notes.split(" ");
    day.setDate(1);
    day.setMonth(day.getMonth() + (months.get(id) || 0));
    box.querySelector(".mois-nom span").textContent = day.toLocaleDateString(LANG, { month: "long", year: "numeric" });
    const name = (n) => new Date(2024, 0, 1 + n).toLocaleDateString(LANG, { weekday: "narrow" }); // le 1er janvier 2024 est un lundi
    const cells = [...Array(7)].map((_, n) => `<span class="nom">${name(n)}</span>`), wanted = day.getMonth();
    cells.push(..."_".repeat((day.getDay() + 6) % 7).split("").map(() => "<span></span>"));
    for (; day.getMonth() === wanted; day.setDate(day.getDate() + 1)) {
      const at = iso(day);
      cells.push(`<button data-jour-note="${at}" class="${at === here ? "ici" : ""}${noted.includes(at) ? " note-ici" : ""}"${at === here ? ' aria-current="date"' : ""}>${day.getDate()}</button>`);
    }
    el.innerHTML = cells.join("");
  };
  document.addEventListener("click", (e) => {
    const turn = e.target.closest("[data-mois]"), day = e.target.closest("[data-jour-note]"), box = e.target.closest(".widget");
    if (turn) { months.set(box.dataset.w, (months.get(box.dataset.w) || 0) + +turn.dataset.mois); month(box.querySelector(".mois")); }
    const field = day && box.querySelector("[type=date]");
    if (field) { field.value = day.dataset.jourNote; field.nextElementSibling.focus(); }
  });
  let power;
  const battery = async () => {
    if (!all(".batterie").length) return;
    if (!power) {
      power = await navigator.getBattery?.().catch(() => null) ?? {};
      for (const type of ["levelchange", "chargingchange", "dischargingtimechange", "chargingtimechange"]) power.addEventListener?.(type, battery);
    }
    // Sans batterie, Chromium annonce une charge pleine, branchée, terminée depuis 0 s.
    const none = power.level === undefined || (power.charging && power.level === 1 && power.chargingTime === 0 && power.dischargingTime === Infinity);
    const time = power.charging ? power.chargingTime : power.dischargingTime;
    const left = Number.isFinite(time) && time > 0 ? ` · ${Math.floor(time / 3600)} h ${two(Math.round(time / 60) % 60)}` : "";
    for (const el of all(".batterie")) {
      el.querySelector("b").textContent = none ? "Secteur" : `${Math.round(power.level * 100)} %`;
      el.querySelector("span").textContent = none ? "Chargé, ou sans batterie" : (power.charging ? "En charge" : "Sur batterie") + left;
    }
  };
  const fill = () => {
    for (const el of all("[data-jour]")) el.textContent = new Date(`${el.dataset.jour}T12:00`).toLocaleDateString("fr-FR", { weekday: "short" });
    for (const el of all(".messages")) {
      const lines = [...el.children];
      const chosen = el.dataset.ordre === "jour" ? today % lines.length : Math.floor(luck * lines.length);
      lines.forEach((line, n) => { line.hidden = n !== chosen; });
    }
    for (const el of all(".mois")) month(el);
    const here = iso(new Date());
    for (const el of all("[data-passe]")) el.hidden = el.dataset.passe < here;
    for (const el of all("[data-date-courte]")) el.textContent = new Date(`${el.dataset.dateCourte}T12:00`).toLocaleDateString(LANG, { day: "numeric", month: "short" });
    battery();
    for (const el of all("[data-suivi]")) {
      const goal = +el.dataset.objectif, log = el.dataset.suivi.split(" ").filter(Boolean).map((entry) => entry.split(":").map(Number));
      const days = [...Array(7)].map((_, n) => {
        const day = new Date();
        day.setDate(day.getDate() - 6 + n);
        const own = log.filter(([end]) => new Date(end * 1000).toDateString() === day.toDateString());
        return { name: day.toLocaleDateString("fr-FR", { weekday: "short" }), count: own.length, minutes: own.reduce((sum, e) => sum + e[1], 0) };
      });
      const length = (m) => (m < 60 ? `${m} min` : `${Math.floor(m / 60)} h ${two(m % 60)}`);
      const top = Math.max(goal, 1, ...days.map((d) => d.minutes)), last = days[6];
      el.innerHTML = `<p><b>${length(last.minutes)}</b> aujourd’hui${goal ? ` sur ${length(goal)}` : ""} · ${last.count} séance${last.count > 1 ? "s" : ""}</p><div class="barres">${
        days.map((d, n) => `<div class="${n === 6 ? "ici" : ""}" title="${d.name} : ${length(d.minutes)}"><i style="height:${100 * d.minutes / top}%"></i><span>${d.name}</span></div>`).join("")}</div>`;
    }
  };
  setInterval(() => { if (!document.hidden) tick(); }, 1000);
  document.addEventListener("visibilitychange", () => { if (!document.hidden) tick(); });

  // Rendu widget par widget : celui qu'on utilise n'est pas remplacé sous la main --------------
  let held = null, grip = null;
  const FIELDS = "button, input, select, textarea";
  const busy = (el) => el === grip?.el || el.contains(held) || el.querySelector("textarea:focus, select:focus, :popover-open");
  const swap = (old, next) => {
    const own = document.activeElement === old;
    const at = [...old.querySelectorAll(FIELDS)].indexOf(document.activeElement);
    const typed = [...old.querySelectorAll("input[id]")].map((el) => [el.id, el.value, el.selectionStart]);
    const scroll = old.querySelector(".defile")?.scrollTop;
    old.replaceWith(next);
    for (const [id, value, caret] of typed) {
      const el = next.querySelector(`#${id}`);
      if (!el || !value) continue;
      el.value = value;
      el.setSelectionRange(caret, caret);
    }
    if (scroll) { const list = next.querySelector(".defile"); if (list) list.scrollTop = scroll; }
    if (own) next.focus({ preventScroll: true });
    if (at >= 0) next.querySelectorAll(FIELDS)[at]?.focus({ preventScroll: true });
  };
  const equip = (el) => {
    const id = el.dataset.w;
    if (id === "pages") return; // les pages d'accueil ne sont pas un widget
    el.insertAdjacentHTML("beforeend", `<div class="widget-outils"><button data-regler="${id}" title="Régler" aria-label="Régler"><svg viewBox="0 0 16 16"><path d="M3 5h6M12 5h1M3 11h1M7 11h6M10.500 3.500v3M5.500 9.500v3"/></svg></button><button data-a="widget-moins" data-id="${id}" title="Supprimer" aria-label="Supprimer"><svg viewBox="0 0 16 16"><path d="m4 4 8 8M12 4l-8 8"/></svg></button></div>`);
    if ("edition" in root.dataset) el.tabIndex = 0;
  };
  const show = (html) => {
    const box = document.createElement("template");
    box.innerHTML = html;
    const old = new Map([...page.children].map((el) => [el.dataset.w, el]));
    for (const next of [...box.content.children]) {
      const now = old.get(next.dataset.w);
      old.delete(next.dataset.w);
      next._html = next.outerHTML;
      if (now?._html === next._html) { now._next = null; continue; }
      if (now && busy(now)) { now._next = next; continue; }
      equip(next);
      if (now) swap(now, next); else page.append(next);
    }
    for (const [id, el] of old) if (id) el.remove();
  };
  const catchUp = () => {
    let changed = false;
    for (const el of [...page.children]) {
      if (!el._next || busy(el)) continue;
      equip(el._next);
      swap(el, el._next);
      changed = true;
    }
    if (changed) { fill(); tick(); }
  };
  document.addEventListener("pointerdown", (e) => { if (e.target.type === "range") held = e.target; }, true);
  for (const type of ["pointerup", "pointercancel"]) document.addEventListener(type, () => { held = null; setTimeout(catchUp); }, true);
  document.addEventListener("focusout", () => setTimeout(catchUp));
  document.addEventListener("change", (e) => { if (e.target.tagName === "SELECT") { e.target.blur(); } });
  document.addEventListener("toggle", () => setTimeout(catchUp), true);

  // Fond ---------------------------------------------------------------------
  const calm = matchMedia("(prefers-reduced-motion: reduce)");
  const film = async () => {
    const box = $("film"), wanted = getComputedStyle(root).getPropertyValue("--fond").replace(/['"]/g, "").trim();
    const [kind, ...rest] = wanted.split(" "), id = rest.at(-1), still = rest.length > 1 || calm.matches;
    const state = `${wanted} ${still}`;
    if (box.dataset.etat === state) return;
    box.dataset.etat = state;
    if (kind !== "image" && kind !== "video") return box.replaceChildren();
    let el;
    if (kind === "video") {
      el = Object.assign(document.createElement("video"), { muted: true, loop: true, playsInline: true, autoplay: !still, src: `/fond?${id}` });
    } else if (still) {
      // Première image d'un GIF : une balise <img> le jouerait quand même.
      const image = await fetch(`/fond?${id}`).then((r) => r.blob()).then(createImageBitmap).catch(() => null);
      if (box.dataset.etat !== state || !image) return;
      el = Object.assign(document.createElement("canvas"), { width: image.width, height: image.height });
      el.getContext("2d").drawImage(image, 0, 0);
      image.close();
    } else {
      el = Object.assign(document.createElement("img"), { alt: "", src: `/fond?${id}`, draggable: false });
    }
    // Fondu : l'ancien fond reste dessous jusqu'à ce que le nouveau soit prêt.
    const old = [...box.children];
    if (!old.length || calm.matches || root.classList.contains("calme")) return box.replaceChildren(el);
    el.classList.add("arrive");
    box.append(el);
    const ready = el.tagName === "VIDEO" ? new Promise((done) => { el.onloadeddata = el.onerror = done; }) : el.decode?.().catch(() => {});
    await ready;
    el.classList.remove("arrive");
    setTimeout(() => { for (const gone of old) gone.remove(); }, 700);
  };
  // Onglet caché : la vidéo s'arrête vraiment, décodage compris.
  document.addEventListener("visibilitychange", () => {
    for (const video of $("film").querySelectorAll("video[autoplay]")) if (document.hidden) video.pause(); else video.play().catch(() => {});
  });
  calm.addEventListener("change", film);
  film();
  const css = F.css;
  F.css = (...args) => { css(...args); film(); };
  const patch = F.patch;
  F.patch = ({ contenu, ...others }) => {
    if (contenu !== undefined) { show(contenu); fill(); }
    patch(others);
    tick();
  };

  // Panneau ------------------------------------------------------------------
  const panel = $("panneau"), handle = $("tiroir");
  const drawer = (open) => {
    if (open === !panel.inert) return;
    panel.inert = !open;
    handle.setAttribute("aria-expanded", String(open));
    (open ? panel.querySelector("nav button") : handle)?.focus({ preventScroll: true });
  };
  handle.addEventListener("click", () => drawer(panel.inert));
  page.addEventListener("pointerdown", () => {
    if (!panel.inert && !("edition" in root.dataset)) { panel.inert = true; handle.setAttribute("aria-expanded", "false"); }
  });
  // Icône d'un raccourci : elle ne remplace l'initiale qu'une fois chargée.
  document.addEventListener("load", (e) => e.target.closest?.(".logo")?.classList.add("vu"), true);
  // Le bouton du formulaire envoie déjà tout : pas de navigation.
  document.addEventListener("submit", (e) => e.preventDefault());

  // Éditeur ------------------------------------------------------------------
  F.edition = (on) => {
    if (on) root.dataset.edition = ""; else delete root.dataset.edition;
    $("outils-edition").hidden = !on;
    if (on) drawer(false);
    for (const el of all(".widget")) if (on) el.tabIndex = 0; else el.removeAttribute("tabindex");
  };
  $("edition-fin").addEventListener("click", () => { drawer(false); F.edition(false); });
  $("edition-ajout").addEventListener("click", () => { F.section("widgets"); drawer(true); });
  page.addEventListener("click", (e) => {
    const id = e.target.closest("[data-regler]")?.dataset.regler;
    if (!id) return;
    F.section("widgets");
    drawer(true);
    const details = $(`reglages-${id}`);
    if (details) { details.open = true; details.scrollIntoView({ block: "start" }); }
  });
  const place = (el) => el.dataset.case.split(" ").map(Number);
  const area = ([x, y, w, h]) => `${y + 1}/${x + 1}/span ${h}/span ${w}`;
  const clamp = (n, low, high) => Math.min(high, Math.max(low, n));
  // 2 × 1 cases au moins, et rien hors de la page. Le serveur vérifie aussi.
  const fit = ([x, y, w, h], resizing) => {
    if (resizing) return [x, y, clamp(w, 2, COLS - x), clamp(h, 1, ROWS - y)];
    return [clamp(x, 0, COLS - w), clamp(y, 0, ROWS - h), w, h];
  };
  const settle = (el, spot) => {
    el.style.gridArea = area(spot);
    el.dataset.case = spot.join(" ");
    F.send("widget-place", { id: +el.dataset.w, v: spot.join(" ") });
  };
  const shadow = Object.assign(document.createElement("div"), { id: "ombre" });
  const release = (keep) => {
    if (!grip) return;
    const { el, spot, from } = grip;
    grip = null;
    el.classList.remove("pris");
    el.style.translate = el.style.width = el.style.height = "";
    shadow.remove();
    if (keep && spot.join() !== from.join()) settle(el, spot);
    setTimeout(catchUp);
  };
  page.addEventListener("pointerdown", (e) => {
    const el = e.target.closest(".widget");
    if (!el || e.button || !("edition" in root.dataset) || e.target.closest(".widget-outils") || innerWidth <= 760) return;
    e.preventDefault();
    el.focus({ preventScroll: true });
    const box = el.getBoundingClientRect();
    grip = { el, from: place(el), spot: place(el), x: e.clientX, y: e.clientY, box, resizing: box.right - e.clientX < 26 && box.bottom - e.clientY < 26 };
    el.setPointerCapture(e.pointerId);
  });
  page.addEventListener("pointermove", (e) => {
    if (!grip) return;
    const { el, from, box, resizing } = grip, dx = e.clientX - grip.x, dy = e.clientY - grip.y;
    if (!shadow.isConnected) {
      if (Math.hypot(dx, dy) < 4) return;
      el.classList.add("pris");
      page.append(shadow);
    }
    const style = getComputedStyle(page), pad = parseFloat(style.paddingLeft) * 2;
    const cx = Math.round(dx / ((page.clientWidth - pad) / COLS)), cy = Math.round(dy / ((page.clientHeight - pad) / ROWS));
    const [x, y, w, h] = from;
    if (resizing) {
      el.style.width = `${Math.max(40, box.width + dx)}px`;
      el.style.height = `${Math.max(24, box.height + dy)}px`;
      grip.spot = fit([x, y, w + cx, h + cy], true);
    } else {
      el.style.translate = `${dx}px ${dy}px`;
      grip.spot = fit([x + cx, y + cy, w, h]);
    }
    shadow.style.gridArea = area(grip.spot);
  });
  page.addEventListener("pointerup", () => release(true));
  page.addEventListener("pointercancel", () => release(false));
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape") {
      if (grip) return release(false);
      if (!panel.inert) return drawer(false);
      return F.edition(false);
    }
    const step = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[e.key];
    if (!step || !("edition" in root.dataset) || !e.target.matches?.(".widget")) return;
    e.preventDefault();
    const [x, y, w, h] = place(e.target), [dx, dy] = step;
    settle(e.target, e.shiftKey ? fit([x, y, w + dx, h + dy], true) : fit([x + dx, y + dy, w, h]));
  });
})();
