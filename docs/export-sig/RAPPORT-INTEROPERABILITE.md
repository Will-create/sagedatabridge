# Essais Sage → Sage Data Bridge → SIG Facturation

29/12/2026. Sage Data Bridge 6.2.0, SIG Facturation 0.8.9 (commit `e298872`, non modifié).

## Méthode

`interop/run.sh DOSSIER [BASE_SAGE...]` :

1. le code de production lit la source et écrit les fichiers ;
2. chaque fichier passe par le véritable import de SIG (envoi, aperçu, validation), sans retouche ni réglage de colonnes ;
3. la base SIG obtenue (SQLite en mémoire) est comparée aux données attendues : valeurs, totaux, liens entre documents, tiers, articles et dépôts, stock final, date de création.

Chaque cas passe deux fois : avec SIG tel quel, puis avec une copie temporaire de SIG munie de `interop/sig-date-creation.patch`.

## Résultats : 14 essais sur 14 réussis, aucun écart

Lignes créées dans SIG / attendues, identiques avec et sans correctif :

| Données | BIJOU (Sage 100), XLSX et CSV | Cas limites, XLSX et CSV | Échantillon Sage 1000, XLSX et CSV | Volume, XLSX |
|---|---|---|---|---|
| Taux de TVA | 3/3 | 1/1 | 1/1 | |
| Dépôts | 2/2 | 2/2 | | |
| Clients | 22/22 | 6/6 | 1/1 | |
| Fournisseurs | 25/25 | 2/2 | 2/2 | |
| Produits et services | 73/73 | 9/9 | 2/2 | 12 000/12 000 |
| Proformas | 1/1 | 1/1 | | |
| Factures clients | 8/8 | 4/4 | | |
| Factures fournisseurs | 4/4 | 2/2 | | |

BIJOU compte 70 articles : les 3 autres sont créés par l'export (frais annexes, articles vendus à une autre TVA que la leur).

## Contrôle indépendant sur BIJOU

Requêtes SQL directes, sans le code de l'export :

| | Sage | Fichiers |
|---|---|---|
| Factures clients HT / TTC | 71 668,84 / 80 702,61 | 71 668,84 / 80 702,61 |
| Factures fournisseurs HT | 33 617,57 | 33 617,57 |
| Stock total | 2 340,25 | 2 340,25 (relevé dans SIG après import des achats) |
| Dates de création des tiers | 47 | 47 identiques |
| Dates de création des articles | 70 | 70 identiques |

## Date de création

| | SIG 0.8.9 | SIG avec le correctif |
|---|---|---|
| Fichier accepté | oui, colonne ignorée | oui |
| Date de la fiche dans SIG | **date de l'import** | **date venue de Sage** |
| Nouvel import du même fichier | sans effet sur la date | répare la date, ne la rajeunit jamais |

Le correctif a ensuite été appliqué au code source de SIG : le cycle d'import repasse sans écart (7 cas sur 7).

## Cas limites couverts

Accents, apostrophes et ligatures ; texte commençant par « = » ; texte « NULL » ; zéros de tête ; homonymes ; IFU en double ; codes confondus par SIG ; nom, désignation ou e-mail absents ou incorrects ; prix TTC ; taux 5,5 % ; TVA de ligne différente ; remises et frais de pied ; prix unitaire inférieur au centime ; lignes négatives ; stock alimenté par les achats.

## Défauts trouvés et corrigés dans l'exportateur

- Le texte « NULL » est lu comme vide par SIG : traité comme une valeur manquante.
- « Crédit de TVA à reporter » (100 %) était exporté comme un taux : exclu.
- 10 000 × 0,0045 devenait 0 dans SIG : la ligne est reprise en un montant global.

## Limites de ces essais

- **Sage 1000** : essayé sur quelques lignes construites d'après le dictionnaire d'une vraie base, pas sur une vraie base.
- **Volume** : 12 000 articles. Un très grand nombre de factures n'a pas été mesuré.
- L'import a été exécuté par le code de SIG dans son environnement de test, pas à la souris dans l'application installée.
