// Retouche d'une capture. Tout se passe dans cette page ; seul « Enregistrer » écrit un fichier.
(() => {
  const box = document.getElementById("contenu"), token = document.documentElement.dataset.jeton;
  const make = (tag, more, ...inside) => { const el = Object.assign(document.createElement(tag), more); el.append(...inside); return el; };
  const canvas = make("canvas", { className: "capture" }), g = canvas.getContext("2d");
  const color = make("input", { type: "color", value: "#e5484d", title: "Couleur", ariaLabel: "Couleur" });
  const say = make("p", { role: "status" });
  const image = new Image();
  let tool = "trait", ops = [], live = null;

  const draw = () => {
    const all = live ? [...ops, live] : ops;
    // Le recadrage en cours se montre par un cadre ; il ne coupe l'image qu'une fois relâché.
    const crop = ops.findLast((o) => o.tool === "recadrer") || { x: 0, y: 0, w: image.width, h: image.height };
    if (canvas.width !== crop.w || canvas.height !== crop.h) Object.assign(canvas, { width: crop.w, height: crop.h });
    const thick = Math.max(3, image.width / 400);
    g.setTransform(1, 0, 0, 1, -crop.x, -crop.y);
    g.drawImage(image, 0, 0);
    for (const o of all) {
      Object.assign(g, { strokeStyle: o.color, fillStyle: "#111", lineWidth: thick, lineCap: "round", lineJoin: "round" });
      if (o.tool === "trait") { g.beginPath(); o.points.forEach(([x, y]) => g.lineTo(x, y)); g.stroke(); }
      if (o.tool === "cadre") g.strokeRect(o.x, o.y, o.w, o.h);
      if (o.tool === "masquer") g.fillRect(o.x, o.y, o.w, o.h); // un aplat, pas un flou : un flou se défait
      if (o === live && o.tool === "recadrer") { g.setLineDash([thick * 3, thick * 2]); g.strokeRect(o.x, o.y, o.w, o.h); g.setLineDash([]); }
    }
  };
  const at = (e) => {
    const crop = ops.findLast((o) => o.tool === "recadrer") || { x: 0, y: 0 }, r = canvas.getBoundingClientRect();
    const inside = (v, max) => Math.round(Math.min(Math.max(v, 0), max));
    return [crop.x + inside((e.clientX - r.x) * canvas.width / r.width, canvas.width), crop.y + inside((e.clientY - r.y) * canvas.height / r.height, canvas.height)];
  };
  let from;
  canvas.onpointerdown = (e) => {
    from = at(e);
    canvas.setPointerCapture(e.pointerId);
    live = { tool, color: color.value, points: [from], x: from[0], y: from[1], w: 0, h: 0 };
  };
  canvas.onpointermove = (e) => {
    if (!live) return;
    const [x, y] = at(e);
    live.points.push([x, y]);
    Object.assign(live, { x: Math.min(x, from[0]), y: Math.min(y, from[1]), w: Math.abs(x - from[0]), h: Math.abs(y - from[1]) });
    draw();
  };
  canvas.onpointerup = () => {
    if (live && (live.tool === "trait" ? live.points.length > 1 : live.w > 4 && live.h > 4)) ops.push(live);
    live = null;
    draw();
  };
  canvas.onpointercancel = () => { live = null; draw(); };

  const blob = () => new Promise((done) => canvas.toBlob(done, "image/png"));
  const button = (text, act, className = "btn") => make("button", { textContent: text, className, onclick: act });
  const tools = [["trait", "Crayon"], ["cadre", "Cadre"], ["masquer", "Masquer"], ["recadrer", "Recadrer"]].map(([id, name]) => {
    const el = button(name, () => { tool = id; tools.forEach((t) => (t.ariaPressed = t === el)); });
    el.ariaPressed = id === tool;
    return el;
  });
  const save = async () => {
    // CEF ne transmet pas le contenu d'un Blob : des octets, oui.
    const answer = await fetch("/capture-fichier", { method: "POST", headers: { "X-Ferrox": token }, body: await (await blob()).arrayBuffer() }).catch(() => null);
    const text = answer ? await answer.text() : "";
    say.textContent = answer?.ok ? `Enregistrée : ${text}` : `Enregistrement impossible. ${text}`;
  };
  const copy = async () => {
    try {
      await navigator.clipboard.write([new ClipboardItem({ "image/png": blob() })]);
      say.textContent = "Image copiée.";
    } catch { say.textContent = "Copie refusée par le système. Enregistrez le fichier à la place."; }
  };
  image.onload = () => {
    box.replaceChildren(
      make("div", { className: "actions outils-capture" }, ...tools, color, button("Annuler", () => { ops.pop(); draw(); }), button("Copier", copy), button("Enregistrer", save, "btn fort")),
      say, canvas);
    draw();
  };
  image.onerror = () => box.replaceChildren(make("p", { textContent: "Aucune capture en mémoire. Elle disparaît quand Ferrox se ferme." }));
  image.src = `/capture-image?${token}`;
})();
