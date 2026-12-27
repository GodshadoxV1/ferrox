# Audit de Ferrox 0.4.1 (point de départ de la refonte)

## Architecture

| Partie | Rôle | État |
|---|---|---|
| `src/app.rs` | État unique et file d'événements sur le fil d'interface de CEF | Sain, mais 1 700 lignes : à découper |
| `src/handlers.rs` | Rappels CEF, sans état : ils émettent des événements | Sain |
| `src/view.rs` | Rendu HTML, sans dépendance à CEF, tout texte du web est échappé | Sain, à découper |
| `src/scheme.rs` | Protocole `ferrox://`, jeton de session, CSP à nonce | Sain |
| `src/store.rs` | JSON, écriture atomique, fichier illisible mis de côté | Sain |
| `src/import.rs` | Favoris et historique (Chrome, Brave, Edge, HTML, Takeout JSON) | Incomplet : ni ZIP, ni aperçu |
| `src/film.rs` | H.264 vers VP9, conteneur WebM | Fini ; rotation du téléphone ignorée |
| `packaging/` | DMG Intel et Apple Silicon, installateur et ZIP Windows | Fini ; rien n'est signé |
| `tests/` | 20 tests unitaires, 25 contrôles de bout en bout | Bon socle |

Dépendances : `cef`, `openh264`, `re_mp4`, `rusqlite`, `serde`. Aucune inutilisée.

## Constats

1. **Wallsflow n'est pas dans le code.** Aucune ligne, dans aucun commit : seule l'apparence du panneau a été refaite
   d'après des captures. Présent : un fond unique (image, GIF, vidéo), assombrissement, horloge, recherche, raccourcis.
   Absent : bibliothèque, rotation, flou, luminosité, widgets déplaçables, météo, messages, ambiances, Pomodoro,
   tâches, mode concentration. Wallsflow étant une extension fermée, ces fonctions sont écrites pour Ferrox.
2. **Le README se trompait sur les extensions.** Essai réel sur Chromium 150 et 158 : une extension décompressée se
   charge, avec script de contenu, service worker et stockage.
3. Les « modules » sont huit apparences, pas un système de modules.
4. Un seul moteur personnalisé, aucun mot-clé.
5. Téléchargements : ni pause, ni vitesse, ni historique, ni reprise.
6. Permissions de sites oubliées à la fermeture ; aucun réglage de vie privée.
7. Aucune sauvegarde, aucun assistant de démarrage, raccourcis clavier figés.
8. macOS 12 est bloqué sur Chromium 150, qui ne reçoit plus de correctifs de sécurité.

## Prism (github.com/FortoGraphy/prism-download-manager, MIT, Rust et Tauri)

L'application ouvre un serveur HTTP local sur un port au hasard, décrit dans `ipc.json` avec un jeton. Deux entrées :
`/v1/message` (protocole de son extension de navigateur) et `/v1/control` (scripts, à autoriser dans Prism).
Choix : parler ce protocole. Embarquer `prism-core` ajouterait plusieurs centaines de dépendances et un second
gestionnaire concurrent de l'application installée.

## Écarté, et pourquoi

- **Connexion Google par OAuth** : Google n'offre aucune API donnant favoris, historique ou mots de passe de Chrome, et
  la synchronisation de Chrome est réservée à Chrome. Le bouton existerait pour ne rien faire. L'import de
  Takeout et du fichier CSV des mots de passe couvre le besoin réel.
- **Mise à jour automatique** : elle exige un hébergement public et une clé de signature. Le dépôt est privé.
- **Modules à code propre à Ferrox** : un second système d'extensions, sans l'isolation de celui de Chromium.
