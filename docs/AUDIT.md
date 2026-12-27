# Ferrox 0.6 : audit, plan et études

Point de départ : la version 0.5.0, relue fichier par fichier. Chaque affirmation ci-dessous vient du code ou d'un essai ;
ce qui n'a pas pu être essayé est signalé.

## Architecture

| Partie | Rôle | État |
|---|---|---|
| `src/app.rs`, `src/app/` | État unique, file d'événements sur le fil d'interface de CEF | Sain ; `app.rs` fait 3 000 lignes, à découper au prochain grand ajout |
| `src/handlers.rs` | Rappels CEF, sans état : ils émettent des événements | Sain |
| `src/view.rs`, `settings.rs`, `widgets.rs` | Rendu HTML ; tout texte du Web est échappé, un test le vérifie | Sain |
| `src/scheme.rs` | Protocole `ferrox://`, jeton de session, CSP à nonce | Sain |
| `src/store.rs`, `archive.rs` | JSON, écriture atomique, copies du jour, sauvegarde ZIP | Sain |
| `src/shield.rs` | Traqueurs, règles par site, effacement à la fermeture | Sain |
| `src/profiles.rs` | Un dossier, un coffre et un processus par profil | Sain |
| `src/vault.rs` | Coffre XChaCha20-Poly1305, clé gardée par le système | Sain ; pas de mot de passe maître |
| `src/langue.rs`, `assets/en.txt` | Anglais, une ligne par texte | Sain |

Aucune dépendance n'a été ajoutée depuis la 0.5.

## Plan

Importance, difficulté et risque de 1 (faible) à 3 (fort).

### A. Sécurité, stabilité, sauvegarde

| Amélioration | Imp. | Diff. | Risque | Performances | État |
|---|---|---|---|---|---|
| Persistance fiable, y compris à la fermeture | 3 | 2 | 2 | nul | Fait, testé |
| Copies automatiques, sept jours | 3 | 1 | 1 | une copie par jour | Fait, testé |
| Âge du moteur annoncé, comparaison avec Chrome | 3 | 1 | 1 | nul | Fait, testé |
| Somme SHA-256 du moteur inscrite dans le dépôt | 3 | 1 | 1 | nul | Fait |
| Règles par site, autorisation d'une fois, données par site | 3 | 2 | 2 | nul | Fait, testé |
| Effacement à la fermeture | 2 | 2 | 2 | fermeture un peu plus longue | Fait, testé |

### B. Améliorer l'existant

| Amélioration | Imp. | Diff. | Risque | Performances | État |
|---|---|---|---|---|---|
| Pages d'accueil multiples, avec fond, couleurs et horaires | 3 | 2 | 1 | nul | Fait, testé |
| Fonds : moments de la journée, hasard, retour, fondu, limite 4K | 2 | 2 | 1 | moins de mémoire pour les images géantes | Fait, testé |
| Sept widgets de plus (calendrier, batterie, flux, système, temps passé…) | 2 | 2 | 1 | rien n'est mesuré si le widget est absent | Fait, testé |
| Séances liées à une tâche, objectifs, statistiques | 2 | 1 | 1 | nul | Fait, testé |
| Onglets temporaires, inactifs, en double, fermés, sessions gardées | 3 | 2 | 2 | la mise en veille libère la mémoire | Fait, testé |
| Téléchargements : catégories, recherche, dossier par site | 2 | 2 | 1 | nul | Fait, testé |
| Extensions : bouton, fenêtre dans le panneau, permissions | 2 | 3 | 3 | nul | Fait, avec les limites ci-dessous |
| Import de Firefox | 2 | 1 | 1 | nul | Fait, testé sur un profil fabriqué |

### C. Nouveautés

| Amélioration | Imp. | Diff. | Risque | Performances | État |
|---|---|---|---|---|---|
| Palette de commandes (Ctrl+K) | 3 | 1 | 1 | nul | Fait, testé |
| Profils indépendants | 3 | 3 | 3 | un moteur complet par profil ouvert | Fait, testé |
| Panneau latéral : notes et sites épinglés | 2 | 2 | 2 | un site épinglé pèse un onglet | Fait, testé |
| Tableau de bord : mémoire, processeur, processus, cache | 2 | 2 | 1 | mesure seulement quand il est affiché | Fait, testé |
| Lecteurs ouverts, capture et retouche | 2 | 2 | 1 | nul | Fait, testé |
| Interface en anglais | 2 | 2 | 1 | 55 Ko lus par page, en anglais seulement | Fait, testé |
| Plusieurs fenêtres dans un même profil | 2 | 3 | 3 | — | Étudié, non fait |

## Études

### Extensions : Manifest V3 et CEF

Ce qui marche, mesuré : chargement décompressé, scripts de contenu, service worker, stockage, filtrage réseau déclaratif,
fenêtre ouverte dans le panneau latéral.

Ce qui ne marche pas :
- **Les onglets sont invisibles pour les extensions.** `chrome.tabs.query({})` rend une liste vide : Ferrox dessine ses onglets
  lui-même, Chromium ne les connaît pas. Une fenêtre qui agit sur « l'onglet actif » n'en trouve aucun.
- Pas de Chrome Web Store, donc pas de mise à jour automatique : il faudrait écrire un client de mise à jour, vérifier les
  signatures CRX et redemander les permissions qui changent.
- Ni raccourcis clavier des extensions, ni compteur sur leur bouton : Ferrox ne les reprend pas.

### Codecs et DRM

Les binaires publics de CEF sont compilés sans codecs brevetés.

| Format | Sites | Fond d'écran | Pourquoi |
|---|---|---|---|
| VP8, VP9, AV1, Opus, Vorbis, MP3, FLAC, WebM | Oui | Oui | Libres de droits, ou brevets expirés |
| H.264 | Non | Oui, converti en VP9 par OpenH264 | Brevets Via LA |
| AAC | Non | Sans objet | Brevets Via LA |
| HEVC | Non | Non, message clair | Plusieurs groupements de brevets |
| DRM Widevine | Non | Sans objet | Accord avec Google et signature du navigateur requis |

Pour lire H.264 et AAC, il faut compiler Chromium avec `proprietary_codecs=true ffmpeg_branding="Chrome"` : environ 100 Go de
disque, plusieurs heures par plateforme et par version, et une licence Via LA à vérifier avant de distribuer. C'est une décision
de l'éditeur, pas un réglage. Rien ici ne contourne un DRM.

### Moteur Chromium

- **Windows** : CEF 158.0.7, dernière version stable publiée au 27 décembre 2026. Chrome en est à la version 160 : CEF suit
  avec quelques semaines.
- **macOS 12** : Chromium 151 et suivants exigent macOS 13. Le paquet macOS reste en 150.0.21, dernière compilation macOS de
  cette branche (23 septembre 2026). **Des failles connues y restent ouvertes** ; Ferrox l'affiche dans un bandeau et dans
  « À propos ».
- **Conseil** : publier un second DMG, macOS 13 et suivants, en Chromium 158. Seuls les Mac bloqués sous Monterey
  garderaient l'ancien moteur. Il faut un Mac pour l'essayer, ce qui n'a pas été possible ici.
- **Rythme** : à chaque version stable de CEF, changer la version et la somme dans `packaging/fetch-cef.sh`, la version de `cef`
  dans `Cargo.toml`, puis relancer les tests.
- **Reproductible** : `Cargo.lock`, `packaging/macos.lock` et les sommes SHA-256 fixent les entrées. L'égalité bit à bit de deux
  constructions n'a pas été vérifiée.

### Signature et notarisation

- **macOS** : compte Apple Developer (payant, annuel), certificat « Developer ID Application », puis `notarytool`.
  `packaging/macos.sh` accepte déjà `SIGN_ID` ; la notarisation reste à ajouter quand un certificat existera.
- **Windows** : certificat de signature de code, ou Azure Trusted Signing. Sans lui, SmartScreen avertit à la première ouverture.
- **Mise à jour automatique** : elle suppose ces signatures et un hébergement public. Sans signature, elle ouvrirait une porte
  à quiconque prend le serveur.

### Plusieurs fenêtres

`App` possède une seule fenêtre, une seule barre et un seul onglet actif, utilisés presque partout dans `app.rs`. Il faudrait
regrouper cet état dans une structure par fenêtre, puis déplacer un navigateur CEF d'une fenêtre à l'autre sans le recharger.
Risque fort pour un gain partiel : les espaces de travail séparent déjà les contextes, et chaque profil a sa propre fenêtre.
À faire seul, sans autre changement en même temps.

### Coffre

La clé est gardée par le Trousseau ou DPAPI : un programme lancé sous le même compte peut l'obtenir, comme dans Chrome.
Un mot de passe maître (Argon2id) protégerait aussi ce cas, au prix d'une saisie à chaque ouverture et d'une dépendance.

### Prism

Application MIT en Rust et Tauri. Elle ouvre un serveur HTTP local décrit dans `ipc.json` avec un jeton : `/v1/message`
(protocole de son extension) et `/v1/control` (à autoriser dans Prism). Ferrox parle ce protocole et reprend la main si Prism
refuse ou ne répond pas.

## Écarté, et pourquoi

- **Synchronisation Google** : aucune API ne donne favoris, historique ou mots de passe de Chrome à un autre navigateur.
- **Modules à code propre à Ferrox** : un second système d'extensions, sans l'isolation de celui de Chromium.
- **Liste EasyList incluse** : sa licence et son format demandent un vrai moteur de filtrage ; uBlock Origin Lite le fait mieux.
  Une liste de domaines au choix peut être ajoutée.

## Tests

66 tests unitaires et 45 contrôles de bout en bout, exécutés sous Linux avec Chromium 158 et un affichage virtuel.
**Windows et macOS n'ont pas été essayés** : seuls les paquets y sont construits. Aucun gain de performances n'est annoncé,
faute de comparaison mesurée avec la 0.5.
