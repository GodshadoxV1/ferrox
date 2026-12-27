# Ferrox

Navigateur web personnalisable : moteur Chromium (CEF), application écrite en Rust.

| Système | Moteur | Fichier |
|---|---|---|
| macOS 12 et suivants | Chromium 150, dernier compatible avec Monterey | `Ferrox-…-macos-x86_64.dmg` (Intel) ou `…-aarch64.dmg` (M1 et suivants) |
| Windows 10/11, 64 bits | Chromium 158 | `Ferrox-…-windows-x64.exe` ou `.zip` portable |

## Ce qu'il fait

- **Nouvel onglet** : 13 widgets (horloge, date, météo, recherche, raccourcis, favoris, message, Pomodoro, minuteur, tâches,
  suivi, ambiance, notes) sur une grille. Le bouton en bas à droite ouvre le panneau ; « Déplacer et redimensionner » ouvre
  l'éditeur, à la souris ou au clavier. Dispositions fournies ou enregistrées sous un nom.
- **Fonds d'écran** : bibliothèque d'images, GIF, WebP ou AVIF animés et vidéos, favoris, albums, rotation, luminosité, flou.
  Les MP4 et MOV en H.264 sont convertis en VP9 à l'import. HEVC (H.265) n'est pas pris en charge.
- **Ambiances** : dix sons calculés sur place et vos fichiers, mélangés, avec volumes, mélanges enregistrés et arrêt programmé.
- **Apparence** : huit styles complets, thèmes, éditeur de couleurs, clair/sombre/automatique, transparence, flou, bordures,
  police, densité, barre d'outils à composer, CSS. Une apparence se partage en copiant un texte.
- **Onglets** : en haut ou sur le côté, épinglés, groupes, espaces de travail, mise en veille, session restaurée.
- **Barre d'adresse** : historique, favoris, mots-clés de moteurs (`g recherche`), commandes après `>`.
- **Mots de passe** : `coffre.bin`, chiffré en XChaCha20-Poly1305 ; la clé est dans le Trousseau (macOS) ou protégée par DPAPI
  (Windows). Rien n'est rempli sans un clic, et Ferrox ne propose pas d'enregistrer ce que vous tapez.
- **Importer** : profils Chrome, Brave et Edge, favoris `.html`, mots de passe `.csv`, archive Google Takeout. Aperçu et choix
  avant toute reprise.
- **Prism** : [ce gestionnaire de téléchargements](https://github.com/FortoGraphy/prism-download-manager), s'il est ouvert et si
  le réglage est actif, reçoit les téléchargements. Sinon, Ferrox télécharge lui-même.
- **Extensions Chrome** Manifest V3, depuis un fichier `.zip`, `.crx` ou un dossier.
- **Confidentialité** : traqueurs connus bloqués, HTTPS seul, cookies tiers, autorisations par site.
- **Sauvegarde** : un fichier ZIP, sans les mots de passe.

Ajouter un style : une entrée dans `src/modules.rs`, une couleur dans `Theme::builtin` (`src/store.rs`) et une classe
`.mod-<id>` dans `assets/modules.css`. Les noms de produits cités désignent un style, sans lien avec leurs éditeurs.

## Limites connues

- Pas de Netflix (DRM) ni de H.264/AAC sur les sites.
- Exécutables non signés, pas de mise à jour automatique.
- Sous Monterey, Chromium 150 ne reçoit plus de correctifs de sécurité.
- Pas de synchronisation Google : elle est réservée à Chrome. Google peut aussi refuser la connexion à son compte.
- Une seule fenêtre. Pas de bouton d'extension dans la barre d'outils, ni de Chrome Web Store.
- Le blocage des traqueurs est une liste courte ; pour les publicités, installer uBlock Origin Lite.

## Licences des éléments inclus

Police Poppins : SIL Open Font License 1.1, `assets/police/OFL.txt`.

## Construire

```bash
packaging/macos.sh x86_64    # sur un Mac, ou depuis Linux
packaging/windows.sh         # depuis Linux
```

Les outils requis sont listés en tête de chaque script. Le moteur est téléchargé et vérifié par `packaging/fetch-cef.sh`.

Mettre à jour le moteur Windows : changer la version dans `packaging/fetch-cef.sh`, celle de `cef` dans `Cargo.toml`,
puis `cargo update -p cef`. À faire à chaque version de Chromium : c'est elle qui apporte les correctifs de sécurité.

## Tester

```bash
cargo test --lib
node tests/e2e.mjs <chemin de l'exécutable>
```

Données de l'utilisateur : `~/Library/Application Support/Ferrox` ou `%LOCALAPPDATA%\Ferrox`.
`FERROX_DATA=<dossier>` lance un profil séparé.
