// Lecteur principal de la page : le lire, le mettre en pause, le sortir dans une petite fenêtre. ACTION est remplacé.
(async (action) => {
  const all = [...document.querySelectorAll("video,audio")].filter((m) => m.currentSrc || m.srcObject);
  const media = all.find((m) => !m.paused && !m.muted) || all.find((m) => !m.paused) || all.find((m) => m.currentTime > 0);
  if (!media) return null;
  try {
    if (action === "jouer") await (media.paused ? media.play() : media.pause());
    if (action === "image") await (document.pictureInPictureElement ? document.exitPictureInPicture() : media.requestPictureInPicture());
  } catch {}
  const info = navigator.mediaSession?.metadata;
  return { title: String(info?.title || document.title).slice(0, 200), artist: String(info?.artist || "").slice(0, 100), playing: !media.paused,
    time: media.currentTime, total: Number.isFinite(media.duration) ? media.duration : 0, video: media.videoWidth > 0 };
})(ACTION)
