# Export Sage vers SIG Facturation : correspondances

Référence : importateur de SIG Facturation 0.8.9 (`app/Import/Catalogue.php`, `Importeur.php`, `References.php`, `Valeur.php`).
Code : `src-tauri/src/sig_export/` (`catalogue`, `extract`, `source`, `transform`, `writer`, `mod`).

## Matrice des données

| Données SIG (ordre d’import) | Sage 100 | Sage 1000 | XLSX | CSV | Module SIG requis |
|---|---|---|---|---|---|
| Taux de TVA | oui | taux des articles du Bridge | oui | oui | |
| Dépôts | oui | non | oui | oui | |
| Clients | oui | oui (1) | oui | oui | |
| Fournisseurs | oui | oui (1) | oui | oui | Achats |
| Produits et services | oui | articles créés dans Sage Data Bridge (2) | oui | oui | |
| Proformas / devis | oui | non | oui | oui | Devis |
| Factures clients (historique) | oui | non | oui | oui | |
| Factures fournisseurs (achats) | oui | non | oui | oui | Achats |

1. Requêtes testées sur un échantillon construit à partir du dictionnaire d’une base Sage 1000 réelle, **pas sur une vraie base Sage 1000**.
2. Aucune table d’articles dans le dictionnaire Sage 1000 disponible : source `SDB_ARTICLE`.

SIG sait aussi importer les catégories de clients et les taux PSVB. Ils ne sont pas proposés : Sage n’a pas d’équivalent (SIG crée lui-même CC, PM, PP, PC et les taux PSVB).

Une archive ZIP peut être ajoutée pour le transport. SIG ne la lit pas : il faut en extraire les fichiers.

## Clients et fournisseurs

| Colonne SIG | Sage 100 (`F_COMPTET`, `CT_Type` 0 ou 1) | Sage 1000 |
|---|---|---|
| Nom / Raison sociale | `CT_Intitule` | `TTIERS.raisonSociale`, sinon `Caption`, sinon nom et prénom |
| Adresse | `CT_Adresse`, `CT_Complement` | `TADRESSE` du site privilégié |
| Localisation | `CT_CodePostal`, `CT_Ville`, `CT_Pays` | code postal, ville |
| Téléphone | `CT_Telephone` | `telephone1` |
| N° IFU | `CT_Identifiant` (option : `CT_Siret`, aucun) | `numeroTVACEE` (option : `codeSIRET`) |
| N° RCCM | `CT_Siret` (option : `CT_Identifiant`, aucun) | `codeSIRET`, sinon `immatriculationRegistre` |
| Compte de tiers | `CT_Num` | `TTIERS.code` |
| E-mail (clients) | `CT_EMail` | `TTIERS.eMail`, sinon adresse |
| Catégorie | PM si IFU ou fournisseur, sinon CC (règle de SIG) | idem |
| Date de création | voir plus bas | `TTIERS.dateCreation`, `TROLETIERS.dateCreation` (la plus ancienne) |

Rôle Sage 1000 : compte privilégié en 41 = client, en 40 = fournisseur.

- **Même nom sans IFU** : SIG fusionnerait les fiches. La deuxième est exportée sous « Nom (CODE) ».
- **Même IFU** : SIG n’accepte qu’une fiche. La deuxième est exclue et ses documents suivent la première.

## Produits et services

| Colonne SIG | Sage 100 |
|---|---|
| Code article | `AR_Ref` |
| Désignation | `AR_Design` |
| Prix unitaire HT, ou TTC | `AR_PrixVen` selon `AR_PrixTTC` |
| Unité | `P_UNITE.U_Intitule` (`AR_UniteVen`) |
| Stock de départ | somme de `F_ARTSTOCK.AS_QteSto` |
| Description | date de création, famille, code-barres |
| Nature fiscale | `LOCSER` si non suivi en stock (option), sinon `LOCBIE`. L’import (IMPBIE, IMPSER) n’est pas connu de Sage |
| TVA | première TVA de la catégorie comptable de vente n° 1 : article (`F_ARTCOMPTA`), sinon famille (`F_FAMCOMPTA`) |

- SIG ignore espaces, points, tirets et casse dans les codes : `CH-1` écraserait `CH1`. Le second devient `CH-1_2`, y compris dans les documents.
- Les factures fournisseurs **ajoutent du stock** dans SIG. Exportées avec les articles, leurs quantités sont retirées du stock de départ, pour retrouver le stock Sage après import des deux fichiers.

## TVA

0 % → groupe A, 10 % → C, 18 % → B (groupes créés par SIG). Tout autre taux est exporté avec son code Sage. Le choix est modifiable dans l’écran de contrôle. Seules les taxes en pourcentage, inférieures à 100 %, de type TVA et collectées sont reprises.

## Documents

Devis `DO_Type` 0 ; factures clients 6 et 7 ; factures fournisseurs 16 et 17.

| Colonne SIG | Sage 100 |
|---|---|
| Numéro | `DO_Piece`. Achats : `DO_Ref` (numéro du fournisseur) s’il est rempli et unique, la pièce Sage va alors en référence |
| Date | `DO_Date` |
| Client / fournisseur, IFU | fiche de `DO_Tiers`, avec le nom exporté |
| Dépôt | `DE_No`, si les dépôts sont exportés |
| Quantité, prix HT | `DL_Qte`, `DL_MontantHT / DL_Qte` (prix net de remise) |
| Remise globale | escompte `DO_TxEscompte` et réductions de pied |
| Totaux (contrôle) | `DO_TotalHTNet`, `DO_TotalTTC` |

- Frais de port : ligne supplémentaire. À l’achat, SIG n’a pas de remise globale : pied réparti sur les prix.
- SIG applique la TVA **de l’article**, pas celle de la ligne. Si elle diffère, une variante de l’article est créée (`CODE_TVA0`).
- Prix unitaire trop fin pour deux décimales (perte de plus de 0,50 sur la ligne) : quantité 1 et montant global.
- Exclus avec motif : avoirs, retours, lignes négatives, date ou tiers manquant.

## Date de création des fiches

| | Source |
|---|---|
| Clients, fournisseurs | la plus ancienne entre `cbCreation`, la première pièce (`F_DOCENTETE`) et la première écriture (`F_ECRITUREC`) |
| Articles | la plus ancienne entre `cbCreation` et la première pièce |
| Dépôts | `cbCreation` |

`cbCreation` seule ne suffit pas : après une conversion ou un rechargement de base, toutes les fiches portent la même date. `CT_SvDateCreate` n’est pas utilisée : c’est la date de création de la société cliente. Une date retenue d’après une pièce est signalée ; elle peut être corrigée dans l’écran quand une remarque s’affiche.

**Limite de SIG 0.8.9** : ses fiches affichent une date de création, mais l’import n’a pas de champ pour la recevoir et y met la date du jour. La colonne « Date de création » du fichier est ignorée sans erreur. `interop/sig-date-creation.patch` ajoute ce champ aux clients, fournisseurs, produits et dépôts :

- la date du fichier devient la date de création de la fiche ;
- réimporter le même fichier répare des fiches déjà importées ;
- une date plus récente que celle de SIG, ou future, ne remplace rien.

Le correctif est appliqué au code source de SIG depuis le 29/12/2026. Il prendra effet chez les utilisateurs avec la prochaine version de SIG. Pour l’appliquer à une autre copie, depuis le dossier du dépôt SIG : `git apply --directory=SIG-FACTURATION CHEMIN/interop/sig-date-creation.patch`

## Non importable dans SIG 0.8.9

| Données | Modification à prévoir dans SIG |
|---|---|
| Date de création des fiches | correctif fourni |
| Informations de l’entreprise | type d’import « entreprise » |
| Familles d’articles, tarifs multiples | nouvelles tables |
| Stock par dépôt | colonne Dépôt dans l’import des articles |
| Avoirs et retours | import vers les avoirs |
| Règlements | type d’import « règlements » |
| TVA différente par ligne | taux enregistré sur la ligne |

## Règles des fichiers

- 9 999 lignes de données au plus par fichier (SIG refuse au-delà de 10 000 avec les titres), un document n’est jamais coupé.
- CSV : UTF-8 avec BOM, point-virgule, virgule décimale (SIG lit « 1.500 » comme 1500).
- XLSX : codes et numéros en texte, pour garder les zéros de tête.
- Dates : jj/mm/aaaa. Textes : 255 caractères au plus.
