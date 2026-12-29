<?php

/**
 * Imports the files of Sage Data Bridge through the real screens of SIG Facturation (upload,
 * preview, confirmation) and compares what SIG stored with what was exported.
 * SIG itself is not modified: its code is loaded from SIG_DIR, its database is SQLite in memory
 * and its storage a temporary folder. Run by interop/run.sh.
 */

namespace Interop;

use Illuminate\Http\UploadedFile;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\File;
use Tests\Feature\Security\SecurityTestCase;

final class SigImportTest extends SecurityTestCase
{
    /** File title => column of SIG, per type. Totals are only compared by SIG, never stored. */
    private const FICHES = [
        'tva' => ['tvas', 'code', ['Code' => 'code', 'Intitulé' => 'intitule', 'Compte comptable' => 'compte_tva', 'Taux (%)' => 'taux']],
        'services' => ['services', 'code', ['Code' => 'code', 'Libellé' => 'libelle', 'Description' => 'description']],
        'clients' => ['contribuables', 'assujeti', self::TIERS + ['E-mail' => 'email']],
        'fournisseurs' => ['fournisseurs', 'assujeti', self::TIERS],
        'produits' => ['produits', 'code', ['Code article' => 'code', 'Désignation' => 'designation', 'Prix unitaire HT' => 'prix_unitaire', 'Unité' => 'unite',
            'Stock de départ' => 'qte', 'Description' => 'description', 'Nature fiscale (bien, service…)' => 'famille_produit']],
    ];
    private const TIERS = ['Nom / Raison sociale' => 'assujeti', 'Adresse' => 'adresse', 'Localisation' => 'adresse_localisation', 'Téléphone' => 'telephone',
        'N° IFU' => 'ifu', 'N° RCCM' => 'rccm', 'Compte de tiers' => 'compte_tiers'];

    /** type => [table, lines, link, number, third party table, its key] */
    private const DOCUMENTS = [
        'proformas' => ['facture_proformas', 'element_facture_proformas', 'facture_proforma_id', 'reference', 'contribuables', 'contribuables_id'],
        'factures' => ['factures', 'element_factures', 'facture_id', 'code', 'contribuables', 'contribuable_id'],
        'factures_fournisseurs' => ['facture_fournisseurs', 'element_facture_fournisseurs', 'facture_fournisseurs_id', 'code', 'fournisseurs', 'fournisseurs_id'],
    ];

    public function createApplication()
    {
        $app = parent::createApplication();
        $base = $app['config']->get('database.connections.' . $app['config']->get('database.default'));
        if ($base['driver'] !== 'sqlite' || $base['database'] !== ':memory:') {
            throw new \RuntimeException('Refused: this test only runs on an SQLite database in memory.');
        }
        return $app;
    }

    protected function setUp(): void
    {
        parent::setUp();
        $dossier = sys_get_temp_dir() . DIRECTORY_SEPARATOR . 'sdb-sig-' . bin2hex(random_bytes(6));
        $this->app->useStoragePath($dossier);
        foreach (['framework/views', 'logs', 'app'] as $d) {
            File::ensureDirectoryExists("{$dossier}/{$d}");
        }
        config(['view.compiled' => "{$dossier}/framework/views"]);
        $this->beforeApplicationDestroyed(fn () => File::deleteDirectory($dossier));
        // The records every new SIG has
        foreach (['CategorieSeeder', 'TvaSeeder', 'ServiceSeeder', 'TypefactureSeeder', 'ModePaieSeeder', 'BicSeeder'] as $seeder) {
            $this->seed("Database\\Seeders\\{$seeder}");
        }
        $this->actingAs($this->user('Administrateur'));
    }

    public static function dossiers(): array
    {
        $cas = [];
        foreach (array_filter(explode(',', (string) getenv('SDB_CAS'))) as $nom) {
            $cas[$nom] = [$nom];
        }
        return $cas;
    }

    /** @dataProvider dossiers */
    public function test_exported_files_are_imported_as_they_are(string $cas): void
    {
        $dossier = rtrim((string) getenv('SDB_IT_OUT'), '/\\') . "/{$cas}";
        $attendus = json_decode(file_get_contents("{$dossier}/attendu.json"), true, 512, JSON_THROW_ON_ERROR);
        $this->assertNotEmpty($attendus);
        $rapport = [];
        foreach ($attendus as $attendu) {
            $rapport[$attendu['type']] = ['comptes' => ['creer' => 0, 'maj' => 0, 'ignorer' => 0, 'erreur' => 0], 'remarques' => []];
            foreach ($attendu['files'] as $fichier) {
                $etat = $this->importer($attendu['type'], $fichier, file_get_contents("{$dossier}/{$fichier}"));
                foreach ($etat['comptes'] as $statut => $n) {
                    $rapport[$attendu['type']]['comptes'][$statut] += $n;
                }
                foreach ($etat['remarques'] as $r) {
                    $rapport[$attendu['type']]['remarques'][] = $r['titre'] . ' : ' . implode(' / ', $r['messages']);
                }
            }
        }
        $ecarts = [];
        $stockAchats = [];
        foreach ($attendus as $a) {
            $lignes = array_map(fn ($r) => array_combine($a['headers'], $r), $a['rows']);
            array_push($ecarts, ...(isset(self::FICHES[$a['type']]) ? [] : $this->comparerDocuments($a['type'], $lignes, $stockAchats)));
            $attendusN = isset(self::FICHES[$a['type']]) ? count($lignes) : count(array_unique(array_column($lignes, $a['headers'][0])));
            $rapport[$a['type']]['attendus'] = $attendusN;
        }
        foreach ($attendus as $a) {
            if (isset(self::FICHES[$a['type']])) {
                $lignes = array_map(fn ($r) => array_combine($a['headers'], $r), $a['rows']);
                array_push($ecarts, ...$this->comparerFiches($a['type'], $lignes, $stockAchats));
            }
        }
        $suffixe = $this->connaitCreation('clients') ? '-sig-corrige' : '';
        file_put_contents("{$dossier}/resultat{$suffixe}.json", json_encode(['ecarts' => $ecarts] + $rapport + ['base' => $this->contenu()], JSON_UNESCAPED_UNICODE | JSON_PRETTY_PRINT));
        foreach ($rapport as $type => $r) {
            $this->assertSame(['creer' => $r['attendus'], 'maj' => 0, 'ignorer' => 0, 'erreur' => 0], $r['comptes'], "{$cas} / {$type} : " . implode("\n", $r['remarques']));
        }
        $this->assertSame([], $ecarts);
    }

    private function connaitCreation(string $type): bool
    {
        return isset(\App\Import\Catalogue::type($type)['champs']['created_at']);
    }

    /** The patch only: importing again repairs a record dated from its import, and never makes it younger. */
    public function test_importing_again_keeps_the_oldest_creation_date(): void
    {
        if (!$this->connaitCreation('clients')) {
            $this->markTestSkipped('SIG without the « Date de création » field.');
        }
        $fichier = fn (string $date) => "Nom / Raison sociale;Date de création\r\nAlpha;{$date}\r\n";
        $lue = fn () => substr((string) DB::table('contribuables')->where('assujeti', 'Alpha')->value('created_at'), 0, 10);
        foreach (['' => date('Y-m-d'), '15/03/2019' => '2019-03-15', '01/01/2022' => '2019-03-15', '31/12/2099' => '2019-03-15'] as $date => $attendue) {
            $this->importer('clients', 'c.csv', $fichier($date));
            $this->assertSame($attendue, $lue(), "après « {$date} »");
        }
        $this->assertSame(1, DB::table('contribuables')->count());
    }

    private function importer(string $type, string $nom, string $contenu): array
    {
        $reponse = $this->post("/parametres/import/{$type}", ['fichier' => UploadedFile::fake()->createWithContent($nom, $contenu)]);
        $reponse->assertSessionHasNoErrors()->assertRedirect();
        $page = $reponse->headers->get('Location');
        $this->get($page)->assertOk();
        $this->post("{$page}/valider")->assertSessionHasNoErrors();
        $this->get($page)->assertOk()->assertSee('Import terminé');
        return json_decode(file_get_contents(storage_path('app/imports/' . basename($page) . '/etat.json')), true)['fait'];
    }

    private function comparerFiches(string $type, array $lignes, array $stockAchats): array
    {
        [$table, $cle, $colonnes] = self::FICHES[$type];
        $titreCle = array_search($cle, $colonnes, true);
        $ecarts = [];
        $fiches = DB::table($table)->get()->groupBy($cle);
        foreach ($lignes as $ligne) {
            $trouvees = $fiches[$ligne[$titreCle]] ?? collect();
            // Same name with different IFU: two legitimate records
            $fiche = $trouvees->count() > 1 ? $trouvees->firstWhere('ifu', $ligne['N° IFU'] ?? null) : $trouvees->first();
            if (!$fiche) {
                $ecarts[] = "{$type} « {$ligne[$titreCle]} » absent de SIG";
                continue;
            }
            foreach ($colonnes as $titre => $colonne) {
                $attendu = $ligne[$titre];
                if ($type === 'produits' && $colonne === 'qte') {
                    $attendu = (float) $attendu + ($stockAchats[$ligne['Code article']] ?? 0.0);
                }
                if ($type === 'produits' && $colonne === 'prix_unitaire' && $attendu === null) {
                    $taux = (float) DB::table('tvas')->where('id', $fiche->tva_id)->value('taux');
                    $attendu = round($ligne['Prix unitaire TTC (converti en HT)'] / (1 + $taux / 100), 2);
                }
                $this->comparer($ecarts, "{$type} « {$ligne[$titreCle]} » {$titre}", $attendu, $fiche->$colonne);
            }
            // Without the field, SIG dates every record from its import.
            $creation = $this->connaitCreation($type) ? $ligne['Date de création'] ?? null : null;
            if (array_key_exists('Date de création', $ligne)) {
                $lue = $fiche->created_at === null ? null : date('d/m/Y', strtotime($fiche->created_at));
                $table === 'services' && $creation === null || $this->comparer($ecarts, "{$type} « {$ligne[$titreCle]} » Date de création", $creation ?? date('d/m/Y'), $lue);
            }
            if ($type === 'produits') {
                $this->comparer($ecarts, "produits « {$ligne['Code article']} » TVA", $ligne['TVA (groupe ou taux)'], DB::table('tvas')->where('id', $fiche->tva_id)->value('code'));
            }
            if (isset($ligne['Catégorie'])) {
                $this->comparer($ecarts, "{$type} « {$ligne[$titreCle]} » Catégorie", $ligne['Catégorie'], DB::table('categories')->where('id', $fiche->categories_id)->value('code'));
            }
        }
        return $ecarts;
    }

    private function comparerDocuments(string $type, array $lignes, array &$stockAchats): array
    {
        [$table, $tableLignes, $lien, $numero, $tiers, $cleTiers] = self::DOCUMENTS[$type];
        $ecarts = [];
        $parNumero = [];
        foreach ($lignes as $l) {
            $parNumero[reset($l)][] = $l;
        }
        foreach ($parNumero as $n => $groupe) {
            $ou = "{$type} « {$n} »";
            $document = DB::table($table)->where($numero, (string) $n)->first();
            if (!$document) {
                $ecarts[] = "{$ou} absent de SIG";
                continue;
            }
            $l = $groupe[0];
            $fiche = DB::table($tiers)->find($document->$cleTiers);
            $this->comparer($ecarts, "{$ou} date", $l['Date'], date('d/m/Y', strtotime($document->date)));
            $this->comparer($ecarts, "{$ou} tiers", $l['Client'] ?? $l['Fournisseur'], $fiche->assujeti);
            $this->comparer($ecarts, "{$ou} IFU du tiers", $l['N° IFU du client'] ?? $l['N° IFU du fournisseur'] ?? null, $fiche->ifu);
            $this->comparer($ecarts, "{$ou} dépôt", $l['Dépôt'], DB::table('services')->where('id', $document->service_id)->value('code'));
            $ecrites = DB::table($tableLignes)->where($lien, $document->id)->orderBy('id')->get();
            $this->comparer($ecarts, "{$ou} nombre de lignes", count($groupe), $ecrites->count());
            foreach ($groupe as $i => $attendue) {
                $ecrite = $ecrites[$i] ?? null;
                if (!$ecrite) {
                    continue;
                }
                $code = DB::table('produits')->where('id', $ecrite->produits_id)->value('code');
                $attendue['Article (code)'] === null || $this->comparer($ecarts, "{$ou} ligne {$i} article", $attendue['Article (code)'], $code);
                $this->comparer($ecarts, "{$ou} ligne {$i} désignation", $attendue['Désignation'], $ecrite->designation);
                $this->comparer($ecarts, "{$ou} ligne {$i} quantité", $attendue['Quantité'], $ecrite->quantite);
                $this->comparer($ecarts, "{$ou} ligne {$i} prix", $attendue['Prix unitaire HT'], $ecrite->prix_unitaire);
                if ($type === 'factures_fournisseurs') {
                    $stockAchats[$code] = ($stockAchats[$code] ?? 0.0) + (float) $ecrite->quantite;
                }
            }
            if ($type === 'factures') {
                // Totals as SIG computes and prints them
                $v = \App\Models\Facture::find($document->id)->ventilation();
                abs($v['net_commercial'] - $l['Total HT du document']) <= 2 || $ecarts[] = "{$ou} total HT {$l['Total HT du document']} ≠ {$v['net_commercial']}";
                $l['Total TTC du document'] === null || abs($v['total'] - $l['Total TTC du document']) <= 2 || $ecarts[] = "{$ou} total TTC {$l['Total TTC du document']} ≠ {$v['total']}";
            }
        }
        return $ecarts;
    }

    private function comparer(array &$ecarts, string $ou, mixed $attendu, mixed $lu): void
    {
        $egal = is_int($attendu) || is_float($attendu) ? abs((float) $lu - $attendu) < 0.0005 : (string) $attendu === (string) $lu;
        $egal || $ecarts[] = "{$ou} : attendu « {$attendu} », dans SIG « {$lu} »";
    }

    private function contenu(): array
    {
        $tables = ['tvas', 'services', 'contribuables', 'fournisseurs', 'produits', 'facture_proformas', 'factures', 'facture_fournisseurs'];
        return array_combine($tables, array_map(fn ($t) => DB::table($t)->count(), $tables))
            + ['stock' => round((float) DB::table('produits')->sum('qte'), 3)];
    }
}
