# Ferrox

Navigateur web personnalisable : moteur Chromium (CEF), application écrite en Rust.

| Système | Moteur | Fichier |
|---|---|---|
| macOS 12 et suivants | Chromium 150, dernier compatible avec Monterey | `Ferrox-…-macos-x86_64.dmg` (Intel) ou `…-aarch64.dmg` (M1 et suivants) |
| Windows 10/11, 64 bits | Chromium 158 | `Ferrox-…-windows-x64.exe` ou `.zip` portable |

## Ce qu'il fait

- **Pages d'accueil** : plusieurs pages, chacune avec ses widgets, son fond, ses raccourcis, ses couleurs et ses heures
  d'affichage. Vingt widgets sur une grille : horloge, date, météo, recherche, raccourcis, favoris, message, Pomodoro, minuteur,
  tâches, suivi, ambiance, notes, calendrier, flux RSS, téléchargements, batterie, système, temps passé, grand bouton.
- **Fonds d'écran** : images, GIF, WebP ou AVIF animés et vidéos, collections, favoris, rotation par durée, au hasard ou selon
  le moment de la journée, retour en arrière, aperçu, flou, luminosité, couleur. Les MP4 et MOV en H.264 sont convertis en VP9
  à l'import. HEVC (H.265) n'est pas pris en charge.
- **Ambiances** : douze sons calculés sur place et vos fichiers, mélangés, avec volumes, mélanges enregistrés et arrêt programmé.
- **Travail** : Pomodoro lié à une tâche, objectif du jour, statistiques, sites fermés pendant une séance.
- **Commandes** : `Ctrl+K` trouve une commande, un onglet, un réglage, un thème, un espace ou un moteur.
- **Onglets** : en haut ou sur le côté, épinglés, temporaires, groupes, espaces de travail, sessions enregistrées, onglets
  fermés, mise en veille, nettoyage des doublons et des oubliés.
- **Panneau latéral** : notes rapides et sites épinglés, à côté de la page.
- **Capture** : la page affichée ou entière, avec crayon, cadre, masquage et recadrage.
- **Lecteurs** : la musique et les vidéos de tous les onglets dans un seul menu, avec pause et petite fenêtre.
- **Tableau de bord** : mémoire, processeur, processus de Chromium, cache, téléchargements, traqueurs, travail.
- **Profils** : favoris, historique, extensions, mots de passe, cookies et fenêtre séparés.
- **Apparence** : huit styles complets, thèmes, éditeur de couleurs, clair/sombre/automatique, transparence, flou, bordures,
  police, densité, barre d'outils à composer, raccourcis clavier, CSS. Une apparence se partage en copiant un texte.
- **Langues** : français et anglais (Réglages, Navigation).
- **Mots de passe** : `coffre.bin`, chiffré en XChaCha20-Poly1305 ; la clé est dans le Trousseau (macOS) ou protégée par DPAPI
  (Windows). Rien n'est rempli sans un clic, et Ferrox ne propose pas d'enregistrer ce que vous tapez.
- **Importer** : profils Chrome, Brave, Edge et Firefox, favoris `.html`, mots de passe `.csv`, archive Google Takeout.
  Aperçu et choix avant toute reprise.
- **Téléchargements** : pause, reprise, vitesse, temps restant, catégories, dossier par site.
  [Prism](https://github.com/FortoGraphy/prism-download-manager), s'il est ouvert et si le réglage est actif, les reçoit.
- **Extensions Chrome** Manifest V3, depuis un fichier `.zip`, `.crx` ou un dossier.
- **Confidentialité** : traqueurs connus bloqués, liste à ajouter, HTTPS seul, cookies tiers, règles et autorisations par
  site, autorisation d'une fois, effacement à la fermeture.
- **Sauvegarde** : un fichier ZIP, sans les mots de passe, et une copie automatique par jour.

Ajouter un style : une entrée dans `src/modules.rs`, une couleur dans `Theme::builtin` (`src/store.rs`) et une classe
`.mod-<id>` dans `assets/modules.css`. Les noms de produits cités désignent un style, sans lien avec leurs éditeurs.

## Limites connues

- Pas de Netflix (DRM) ni de H.264/AAC sur les sites.
- Exécutables non signés, pas de mise à jour automatique.
- **Sur macOS, Chromium 150 ne reçoit plus de correctifs de sécurité** : évitez-y la banque et les sites inconnus.
- Extensions : pas de Chrome Web Store ni de mise à jour automatique. Elles ne voient pas les onglets de Ferrox : celles qui
  agissent sur « l'onglet actif » depuis leur fenêtre ne marchent pas.
- Une seule fenêtre par profil. Les liens cliqués dans d'autres logiciels s'ouvrent dans le profil principal.
- Lecteurs : un média placé dans un cadre d'un autre site n'est pas vu.
- Effacement à la fermeture : après un arrêt brutal, il attend la fermeture suivante.
- Pas de synchronisation Google : elle est réservée à Chrome. Google peut aussi refuser la connexion à son compte.
- Le blocage des traqueurs est une liste courte ; pour les publicités, installer uBlock Origin Lite.
- En anglais, les textes écrits par Chromium changent au démarrage suivant.

Détails, plan et études (codecs, moteur, signature, plusieurs fenêtres) : `docs/AUDIT.md`.

## Licences des éléments inclus

Police Poppins : SIL Open Font License 1.1, `assets/police/OFL.txt`.

## Construire

```bash
packaging/macos.sh x86_64    # sur un Mac, ou depuis Linux
packaging/windows.sh         # depuis Linux
```

Les outils requis sont listés en tête de chaque script. Le moteur est téléchargé et vérifié par `packaging/fetch-cef.sh`.

Mettre à jour le moteur Windows : changer la version et la somme SHA-256 dans `packaging/fetch-cef.sh`, celle de `cef` dans `Cargo.toml`,
puis `cargo update -p cef`. À faire à chaque version de Chromium : c'est elle qui apporte les correctifs de sécurité.

Ajouter un texte à l'écran : l'écrire en français dans le code, puis sa ligne `français|anglais` dans `assets/en.txt`.

## Tester

```bash
cargo test --lib
node tests/e2e.mjs <chemin de l'exécutable>
```

Données de l'utilisateur : `~/Library/Application Support/Ferrox` ou `%LOCALAPPDATA%\Ferrox`.
`FERROX_DATA=<dossier>` lance un profil séparé.
