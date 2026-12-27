# Ferrox

Navigateur web personnalisable : moteur Chromium (CEF), application écrite en Rust.

| Système | Moteur | Fichier |
|---|---|---|
| macOS 12 et suivants | Chromium 150, dernier compatible avec Monterey | `Ferrox-…-macos-x86_64.dmg` (Intel) ou `…-aarch64.dmg` (M1 et suivants) |
| Windows 10/11, 64 bits | Chromium 158 | `Ferrox-…-windows-x64.exe` ou `.zip` portable |

## Personnaliser

- **Panneau du nouvel onglet** (bouton en bas à droite) : fond, widgets, raccourcis et style, avec le résultat visible derrière.
- **Fond d'écran** : image, GIF, WebP ou AVIF animé, vidéo WebM. Les MP4 et MOV en H.264 sont convertis en VP9 à l'import,
  par tranches envoyées à `src/film.rs`. HEVC (H.265) n'est pas pris en charge.
- **Historique** : bouton dans la barre d'outils ou Ctrl+H (⌘Y sur Mac), par jour, avec recherche.
- **Google** : avec ce moteur, la frappe est envoyée à Google au fur et à mesure, sans cookies, pour proposer des
  recherches ; elle ne l'est plus dès qu'elle forme une adresse, ni jamais en onglet privé. Désactivable dans Réglages > Navigation.
- **Importer** : favoris et historique de Chrome, Brave et Edge installés, fichiers `.html` de favoris, historique
  Google Takeout. Ni mots de passe ni cookies : ils sont chiffrés pour le navigateur d'origine.
- **Modules** : huit apparences complètes en un clic (Liquid Glass, Linear, Notion, Terminal, Néon, Material…).
- **Couleurs, Interface, Avancé** : tout se retouche ensuite, jusqu'au CSS.

Ajouter un module : une entrée dans `src/modules.rs`, une couleur dans `Theme::builtin` (`src/store.rs`) et une classe
`.mod-<id>` dans `assets/modules.css`. Les noms de produits cités désignent un style, sans lien avec leurs éditeurs.

## Limites connues

Pas de Netflix (DRM) ni de H.264/AAC sur les sites, pas d'extensions Chrome, pas de mise à jour automatique, exécutables non signés.
Sous Monterey, Chromium 150 ne reçoit plus de correctifs de sécurité.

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
