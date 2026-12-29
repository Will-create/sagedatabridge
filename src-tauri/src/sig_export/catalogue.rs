//! What SIG Facturation really imports (app/Import/Catalogue.php, checked against 0.8.9), in the
//! order in which the files must be imported. Column titles are the exact labels of SIG.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Entity {
    Tva,
    Depots,
    Clients,
    Fournisseurs,
    Produits,
    Proformas,
    Factures,
    FacturesFournisseurs,
}

const THIRD_PARTY: [&str; 7] = [
    "Nom / Raison sociale",
    "Adresse",
    "Localisation",
    "Téléphone",
    "N° IFU",
    "N° RCCM",
    "Compte de tiers",
];

/// SIG 0.8.9 has no such field and leaves the column aside; see interop/sig-date-creation.patch.
pub const CREATED: &str = "Date de création";

const LINES: [&str; 8] = [
    "Article (code)",
    "Désignation",
    "Quantité",
    "Prix unitaire HT",
    "Montant HT de la ligne",
    "TVA de la ligne (%)",
    "Total HT du document",
    "Total TTC du document",
];

impl Entity {
    /// Import order: a file only refers to records of the files before it.
    pub const ALL: [Entity; 8] = [
        Entity::Tva,
        Entity::Depots,
        Entity::Clients,
        Entity::Fournisseurs,
        Entity::Produits,
        Entity::Proformas,
        Entity::Factures,
        Entity::FacturesFournisseurs,
    ];

    /// Name of the type in the import screen of SIG.
    pub fn label(self) -> &'static str {
        match self {
            Entity::Tva => "Taux de TVA",
            Entity::Depots => "Dépôts",
            Entity::Clients => "Clients",
            Entity::Fournisseurs => "Fournisseurs",
            Entity::Produits => "Produits et services",
            Entity::Proformas => "Proformas / devis",
            Entity::Factures => "Factures clients (historique)",
            Entity::FacturesFournisseurs => "Factures fournisseurs (achats)",
        }
    }

    /// Last part of the SIG import address: /parametres/import/{type}.
    pub fn sig_type(self) -> &'static str {
        match self {
            Entity::Tva => "tva",
            Entity::Depots => "services",
            Entity::Clients => "clients",
            Entity::Fournisseurs => "fournisseurs",
            Entity::Produits => "produits",
            Entity::Proformas => "proformas",
            Entity::Factures => "factures",
            Entity::FacturesFournisseurs => "factures_fournisseurs",
        }
    }

    /// Optional module that must be active in SIG.
    pub fn sig_module(self) -> Option<&'static str> {
        match self {
            Entity::Fournisseurs | Entity::FacturesFournisseurs => Some("Achats"),
            Entity::Proformas => Some("Devis"),
            _ => None,
        }
    }

    pub fn file_stem(self) -> String {
        let rank = Entity::ALL.iter().position(|e| *e == self).unwrap_or(0) + 1;
        let name = match self {
            Entity::Depots => "depots",
            Entity::Factures => "factures-clients",
            Entity::FacturesFournisseurs => "factures-fournisseurs",
            other => other.sig_type(),
        };
        format!("{rank:02}-{name}")
    }

    pub fn headers(self) -> Vec<&'static str> {
        let mut headers: Vec<&'static str> = match self {
            Entity::Tva => vec!["Code", "Intitulé", "Compte comptable", "Taux (%)"],
            Entity::Depots => vec!["Code", "Libellé", "Description", CREATED],
            Entity::Clients => {
                let mut h = THIRD_PARTY.to_vec();
                h.extend(["E-mail", "Catégorie", CREATED]);
                h
            }
            Entity::Fournisseurs => {
                let mut h = THIRD_PARTY.to_vec();
                h.extend(["Catégorie", CREATED]);
                h
            }
            Entity::Produits => vec![
                "Code article",
                "Désignation",
                "Prix unitaire HT",
                "Prix unitaire TTC (converti en HT)",
                "Unité",
                "Stock de départ",
                "Description",
                "Nature fiscale (bien, service…)",
                "TVA (groupe ou taux)",
                CREATED,
            ],
            Entity::Proformas => vec![
                "N° ou référence du document",
                "Date",
                "Client",
                "N° IFU du client",
                "Objet",
                "Remise globale (montant)",
                "Dépôt",
            ],
            Entity::Factures => vec![
                "N° de facture",
                "Date",
                "Client",
                "N° IFU du client",
                "Référence",
                "Remise globale (montant)",
                "Dépôt",
            ],
            Entity::FacturesFournisseurs => vec![
                "N° de facture du fournisseur",
                "Date",
                "Fournisseur",
                "N° IFU du fournisseur",
                "Référence (commande, BL…)",
                "Objet",
                "Dépôt",
            ],
        };
        if self.is_document() {
            headers.extend(LINES);
        }
        headers
    }

    pub fn is_document(self) -> bool {
        matches!(
            self,
            Entity::Proformas | Entity::Factures | Entity::FacturesFournisseurs
        )
    }
}

/// VAT groups created by SIG itself (database/seeders/TvaSeeder.php).
pub const SIG_VAT_GROUPS: [(&str, f64); 16] = [
    ("A", 0.0),
    ("B", 18.0),
    ("C", 10.0),
    ("D", 0.0),
    ("E", 0.0),
    ("F", 18.0),
    ("G", 10.0),
    ("H", 0.0),
    ("I", 0.0),
    ("J", 0.0),
    ("K", 0.0),
    ("L", 10.0),
    ("M", 10.0),
    ("N", 0.0),
    ("O", 0.0),
    ("P", 0.0),
];

/// Data of Sage that SIG cannot import, shown to the user and in the documentation.
pub const NOT_IMPORTABLE: [(&str, &str); 8] = [
    ("Date de création des fiches", "Elle est dans les fichiers, mais SIG 0.8.9 l’ignore et note la date d’import. Il faut une version de SIG avec le champ « Date de création ». Pour les articles et les dépôts, elle est aussi reprise dans la description."),
    ("Informations de l’entreprise", "SIG n’a pas d’import pour la fiche société : à saisir dans Paramètres → Entreprise."),
    ("Familles d’articles", "SIG n’a pas de familles. La famille Sage est reprise dans la description de l’article."),
    ("Tarifs multiples", "SIG n’a qu’un prix de vente par article : le prix de vente principal est repris."),
    ("Stock par dépôt", "SIG n’importe qu’un stock global par article : la somme des dépôts est reprise."),
    ("Avoirs et retours", "SIG refuse les quantités négatives à l’import : ces pièces sont exclues et listées."),
    ("Règlements", "SIG n’importe pas les règlements : le solde des factures est à reprendre dans SIG."),
    ("Salariés et autres tiers", "SIG ne connaît que les clients et les fournisseurs."),
];
