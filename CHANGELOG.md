# Changelog

## 6.2.1

### Modifié
- Les mises à jour automatiques passent par le serveur de SIG Facturation (`release.sigfac.safreco.tech`), avec une nouvelle clé de signature. Les versions jusqu’à 6.2.0 ne peuvent pas les recevoir : installez la 6.2.1 une fois à la main.
- SIG Facturation 0.8.10 conserve la date de création des fiches importées.

### Sécurité
- Le jeton d’envoi et le mot de passe de l’ancienne clé ne sont plus écrits dans le code.

## 6.2.0

### Ajouté
- Écran **Exportation** : prépare les données Sage dans des fichiers Excel ou CSV que SIG Facturation importe sans retouche (TVA, dépôts, clients, fournisseurs, articles, devis, factures clients et fournisseurs).
- Contrôle avant export : aperçu, anomalies, fiches exclues et motifs, corrections, correspondance des taux de TVA, « Tout exporter ».
- Date de création des fiches Sage dans les fichiers. SIG 0.8.9 l’ignore encore : voir `interop/sig-date-creation.patch`.
- Banc d’essai avec le véritable importateur de SIG (`interop/run.sh`).

### Supprimé
- Gestion de budget (« Compte d’exploitation ») : écran, commandes, réglages et exports. Les budgets déjà enregistrés sont copiés dans `budget-archive.json`, à côté de la configuration, au premier lancement.

### Corrigé
- La fenêtre « Update available » ne s’affiche plus quand la recherche de mise à jour échoue (poste hors ligne, serveur indisponible).
- Test des chemins d’export Excel qui échouait sous Windows.
