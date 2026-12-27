// Vrai si l'onglet peut être déchargé sans rien couper ni perdre.
(() => {
  const all = (s) => [...document.querySelectorAll(s)];
  const plays = all("audio,video").some((m) => !m.paused) || navigator.mediaSession?.playbackState === "playing";
  const embeds = all("iframe").some((f) => /autoplay/.test(f.allow));
  const typed = all("input,textarea").some((f) => f.type !== "hidden" && (f.value !== f.defaultValue || f.checked !== f.defaultChecked))
    || all("[contenteditable=''],[contenteditable=true]").some((e) => e.textContent.trim());
  return !plays && !embeds && !typed;
})()
