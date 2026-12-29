# Sage Data Bridge

A fast, lightweight data extraction and visualization tool specialized for Sage Accounting (SQL Server).

## Prerequisites

- [Node.js](https://nodejs.org/) 18+
- [Rust](https://rustup.rs/) 1.70+
- [Tauri CLI](https://tauri.app/v1/guides/getting-started/prerequisites)

## Setup

```bash
# Install Node dependencies
npm install

# Run in development mode
npm run tauri dev

# Build for production
npm run tauri build
```

## Export vers SIG Facturation

Menu **Exportation** : choisir la connexion et la base Sage, les données, contrôler, puis exporter. Les fichiers s'importent dans SIG par *Paramètres → Import de données*, dans l'ordre de leurs numéros.

- Correspondances et limites : [docs/export-sig/MAPPING.md](docs/export-sig/MAPPING.md)
- Résultats des essais avec SIG : [docs/export-sig/RAPPORT-INTEROPERABILITE.md](docs/export-sig/RAPPORT-INTEROPERABILITE.md)
- Exemples de fichiers : `docs/export-sig/exemples/`
- Rejouer les essais (Git Bash) : `interop/run.sh DOSSIER [BASE_SAGE...]`

## Release, updater, and upload workflow

The app uses the Tauri v1 updater against `https://release.sigfac.safreco.tech` (the SIG Facturation release server), product `sage-data-bridge`.

### Bump versions

Use the release version script so all version files stay aligned:

```bash
npm run release:version -- patch
npm run release:version -- minor
npm run release:version -- major
```

Or set an exact version:

```bash
npm run release:version -- 6.0.1
```

This updates:

- `package.json`
- `package-lock.json`
- `src-tauri/Cargo.toml`
- `src-tauri/tauri.conf.json`

The app version starts at `6.0.0`.

### Build, upload and publish

```powershell
.\build-release.bat
npm run release:upload -- --dry-run
npm run release:upload -- --notes="..."
```

The upload creates a draft; publish it in the dashboard. Keys, tokens and details: [deploy/RELEASE_UPLOAD.md](deploy/RELEASE_UPLOAD.md).

## Stack

- **Backend**: Rust + Tiberius (SQL Server driver)
- **Desktop**: Tauri v1
- **Frontend**: React + Vite

## Features

- Connect to multiple SQL Server databases
- Browse tables and schemas
- Filter data with column-based conditions
- Paginated data preview
- CSV / Excel / SQL export
- App password protection
- Offline capable
