// Traduit ce que Ferrox écrit, avant l'affichage. Ce qui vient du Web ou de l'utilisateur
// (titres, adresses, notes, noms) est laissé tel quel. N'écrit que du texte, jamais du HTML.
(() => {
  const exact = new Map(), patterns = [], known = new Map(), done = new WeakMap();
  const escape = (text) => text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  for (const line of DICO.split("\n")) {
    const [french, english] = line.split("|");
    if (!english) continue;
    if (french.includes("{}")) patterns.push([new RegExp(`^${french.split("{}").map(escape).join("(.+?)")}$`, "s"), english, french.length]);
    else exact.set(french, english);
  }
  patterns.sort((a, b) => b[2] - a[2]); // le plus précis d'abord
  const value = (text) => exact.get(text) ?? (/^\d+,\d+$/.test(text) ? text.replace(",", ".") : text);
  const whole = (text) => {
    if (exact.has(text)) return exact.get(text);
    for (const [shape, english] of patterns) {
      const found = shape.exec(text);
      if (found) { let n = 0; return english.replace(/\{\}/g, () => value(found[++n])); }
    }
  };
  const translate = (text, action) => {
    const bare = text.trim().replace(/\s+/g, (space) => space === "\n" ? " " : space);
    if (!/\p{L}|%/u.test(bare)) return text;
    const key = `${bare}@${action}`;
    if (!known.has(key)) {
      if (known.size > 5000) known.clear();
      known.set(key, exact.get(key) ?? whole(bare) ?? bare.split(/( · |, )/).map((part) => whole(part) ?? part).join(""));
    }
    return known.get(key) === bare ? text : text.replace(text.trim(), () => known.get(key));
  };
  // Contenu du Web ou de l'utilisateur.
  const FOREIGN = "[translate=no], script, style, textarea, code, .titre, .adresse:not(.dl .adresse), .chemin, #favoris [data-a=ouvrir], .rang[data-a=ouvrir-ici]";
  const ATTRIBUTES = ["title", "aria-label", "placeholder", "data-sur", "alt"];
  const text = (node) => {
    const parent = node.parentElement;
    if (done.get(node) === node.nodeValue || !parent || parent.closest(FOREIGN)) return;
    const made = translate(node.nodeValue, parent.closest("[data-a]")?.dataset.a);
    if (made !== node.nodeValue) node.nodeValue = made;
    done.set(node, made);
  };
  const attribute = (el, name) => {
    const now = el.getAttribute(name), seen = done.get(el) ?? {};
    if (!now || seen[name] === now || el.closest("[translate=no], .onglet, #favoris") && name === "title") return;
    const made = translate(now, el.dataset.a);
    if (made !== now) el.setAttribute(name, made);
    done.set(el, { ...seen, [name]: made });
  };
  const walk = (root) => {
    if (root.nodeType === Node.TEXT_NODE) return text(root);
    if (root.nodeType !== Node.ELEMENT_NODE) return;
    for (const el of [root, ...root.querySelectorAll("[title], [aria-label], [placeholder], [data-sur], [alt]")]) for (const name of ATTRIBUTES) attribute(el, name);
    const nodes = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    while (nodes.nextNode()) text(nodes.currentNode);
  };
  window.traduire = walk;
  walk(document.documentElement);
  // L'observateur passe avant l'affichage suivant : le français n'est jamais visible.
  new MutationObserver((changes) => {
    for (const change of changes) {
      if (change.type === "childList") change.addedNodes.forEach(walk);
      else if (change.type === "attributes") attribute(change.target, change.attributeName);
      else text(change.target);
    }
  }).observe(document.documentElement, { subtree: true, childList: true, characterData: true, attributes: true, attributeFilter: ATTRIBUTES });
})();
