# Publier Sage Data Bridge

Les mises à jour passent par le serveur de SIG Facturation, `release.sigfac.safreco.tech`, sous le produit `sage-data-bridge`. Le dépôt crée un **brouillon** ; la publication se fait dans https://admin.sigfac.safreco.tech/ (Versions).

## Secrets, hors du dépôt

| Fichier (`%USERPROFILE%\.tauri`) | Rôle |
|---|---|
| `sage-data-bridge.key`, `sage-data-bridge.key.password` | Signe les mises à jour. Sans eux, plus aucune mise à jour automatique : gardez-en une copie hors de ce PC |
| `safreco-upload-token-sage-data-bridge` | Dépose des brouillons (tableau de bord : Jetons de dépôt) |

Pour GitHub Actions : `TAURI_PRIVATE_KEY` (contenu de la clé), `TAURI_KEY_PASSWORD`, `SAFRECO_SDB_UPLOAD_TOKEN`.

## Étapes

1. `npm run release:version -- X.Y.Z`, puis `CHANGELOG.md`.
2. `build-release.bat`
3. `npm run release:upload -- --dry-run`, puis `npm run release:upload -- --notes="Texte pour les clients"`
4. Dans le tableau de bord, lisez les contrôles, essayez l'installateur, puis **Publier**.

Deux fichiers sont envoyés : le `.exe` (installation à la main) et le `.nsis.zip` signé, que l'application installe elle-même.

## Passage à la version 6.2.1

Les versions jusqu'à 6.2.0 cherchent leurs mises à jour sur `release.zapwize.com`, qui n'existe plus, et ne connaissent pas la nouvelle clé (créée le 29 décembre 2026). Il faut installer la 6.2.1 une fois à la main ; les suivantes seront automatiques.

`totaljs-release-controller.js` est l'ancien serveur ; il ne sert plus.
