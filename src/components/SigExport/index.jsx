import { useCallback, useEffect, useRef, useState } from "react";
import { open } from "@tauri-apps/api/dialog";
import { AlertTriangle, CheckCircle2, FolderOpen, RefreshCw } from "lucide-react";
import { useExportJobs } from "../../exportJobs";
import {
  closeDatabaseWorkspace,
  openDatabaseWorkspace,
  operationsListDatabases,
  sigExportDescribe,
  sigExportOpenFolder,
  sigExportPreview,
  sigExportRun,
} from "../../hooks/useTauri";
import {
  availableEntities,
  correctableFields,
  DEFAULT_OPTIONS,
  defaultVatTarget,
  FIELD_LABELS,
  formatCell,
  periodError,
  setCorrection,
  toggleExcluded,
  totals,
} from "./exportModel";

const STEPS = ["Base Sage", "Données", "Contrôle", "Résultat"];
const EDITIONS = { sage100: "Sage 100", sage1000: "Sage 1000" };
const DOCUMENTS = ["proformas", "factures", "factures_fournisseurs"];
const LEVELS = { info: "Information", warning: "Avertissement", error: "Erreur" };
const number = (value) => Number(value ?? 0).toLocaleString("fr-FR");

function CountsTable({ counts, selected, onSelect }) {
  const sum = totals(counts);
  return (
    <table className="sig-table">
      <thead>
        <tr><th>Données</th><th>Détectés</th><th>Exportables</th><th>Exclus</th><th>À vérifier</th></tr>
      </thead>
      <tbody>
        {counts.map((item) => (
          <tr key={item.entity} className={selected === item.entity ? "active" : ""}>
            <td>
              {onSelect
                ? <button type="button" className="sig-link" onClick={() => onSelect(item.entity)}>{item.label}</button>
                : item.label}
            </td>
            <td>{number(item.detected)}</td>
            <td>{number(item.exportable)}</td>
            <td>{number(item.excluded)}</td>
            <td>{number(item.warnings)}</td>
          </tr>
        ))}
      </tbody>
      <tfoot>
        <tr><td>Total</td><td>{number(sum.detected)}</td><td>{number(sum.exportable)}</td><td>{number(sum.excluded)}</td><td>{number(sum.warnings)}</td></tr>
      </tfoot>
    </table>
  );
}

function RecordIssues({ entity, record, options, onChange }) {
  const corrections = options.corrections[entity]?.[record.key] ?? {};
  const fields = [...new Set([...correctableFields(record), ...Object.keys(corrections)])];
  const leftOut = (options.excluded[entity] ?? []).includes(record.key);
  return (
    <li className={`sig-record ${record.excluded ? "excluded" : ""}`}>
      <div className="sig-record-head">
        <strong>{record.label}</strong>
        <span>{record.excluded ? "Non exporté" : "Exporté"}</span>
      </div>
      {record.excluded && !record.issues.some((issue) => issue.message === record.excluded) ? <p>{record.excluded}</p> : null}
      {record.issues.map((issue, index) => (
        <p key={index} className={`sig-issue ${issue.level}`}><b>{LEVELS[issue.level]}</b> {issue.message}</p>
      ))}
      <div className="sig-record-actions">
        {fields.map((field) => (
          <label key={field}>
            {FIELD_LABELS[field]}
            <input
              value={corrections[field] ?? ""}
              placeholder="Valeur corrigée"
              onChange={(event) => onChange(setCorrection(options, entity, record.key, field, event.target.value || null))}
            />
          </label>
        ))}
        {entity !== "tva" && (leftOut || !record.excluded) ? (
          <label className="sig-check">
            <input type="checkbox" checked={leftOut} onChange={() => onChange(toggleExcluded(options, entity, record.key))} />
            Ne pas exporter
          </label>
        ) : null}
      </div>
    </li>
  );
}

export default function SigExport({ connections, initialConnectionId, initialDatabase }) {
  const { jobs, cancel } = useExportJobs();
  const [step, setStep] = useState(0);
  const [connectionId, setConnectionId] = useState(initialConnectionId || connections[0]?.id || "");
  const [databases, setDatabases] = useState([]);
  const [database, setDatabase] = useState(initialDatabase || "");
  const [description, setDescription] = useState(null);
  const [selected, setSelected] = useState([]);
  const [options, setOptions] = useState(DEFAULT_OPTIONS);
  const [preview, setPreview] = useState(null);
  const [stale, setStale] = useState(false);
  const [shown, setShown] = useState(null);
  const [showOnly, setShowOnly] = useState("problems");
  const [format, setFormat] = useState("xlsx");
  const [zip, setZip] = useState(true);
  const [result, setResult] = useState(null);
  const [jobId, setJobId] = useState(null);
  const [busy, setBusy] = useState("");
  const [error, setError] = useState("");
  const workspaceRef = useRef(null);

  const job = jobs.find((item) => item.id === jobId);
  const running = busy === "export";

  const closeWorkspace = useCallback(() => {
    const id = workspaceRef.current;
    workspaceRef.current = null;
    if (id) closeDatabaseWorkspace(id).catch(() => {});
  }, []);
  useEffect(() => closeWorkspace, [closeWorkspace]);

  useEffect(() => {
    if (!connectionId) return undefined;
    let active = true;
    setDatabases([]);
    setError("");
    operationsListDatabases(connectionId)
      .then((names) => active && setDatabases(names))
      .catch((reason) => active && setError(`Connexion impossible : ${reason}`));
    return () => { active = false; };
  }, [connectionId]);

  const attempt = async (label, action) => {
    setBusy(label);
    setError("");
    try {
      await action();
    } catch (reason) {
      setError(String(reason?.message ?? reason));
    } finally {
      setBusy("");
    }
  };

  const openSource = () => attempt("source", async () => {
    closeWorkspace();
    const workspace = await openDatabaseWorkspace(connectionId, database);
    workspaceRef.current = workspace.id;
    const next = await sigExportDescribe(workspace.id);
    if (!next.edition) throw new Error("Cette base n’est pas une base Sage 100 ou Sage 1000 reconnue.");
    setDescription(next);
    setSelected([]);
    setOptions(DEFAULT_OPTIONS);
    setPreview(null);
    setResult(null);
    setStep(1);
  });

  const check = (entities = selected, nextOptions = options) => attempt("preview", async () => {
    const next = await sigExportPreview(workspaceRef.current, entities, nextOptions);
    setPreview(next);
    setStale(false);
    setShown((current) => (next.datasets.some((d) => d.entity === current) ? current : next.datasets[0]?.entity));
    setStep(2);
  });

  const exportAll = () => {
    const all = availableEntities(description);
    setSelected(all);
    check(all);
  };

  const run = async () => {
    const folder = await open({ directory: true, multiple: false, title: "Dossier où créer l’export" });
    if (!folder) return;
    const id = crypto.randomUUID();
    setJobId(id);
    attempt("export", async () => {
      setResult(await sigExportRun({
        jobId: id, connectionId: workspaceRef.current, entities: selected, options, format, folder, zip,
      }));
      setStep(3);
    });
  };

  const changeOptions = (next) => {
    setOptions(next);
    setStale(true);
  };
  const toggle = (entity) => {
    setSelected((current) => (current.includes(entity) ? current.filter((item) => item !== entity) : [...current, entity]));
    setStale(true);
  };

  const dateError = periodError(options);
  const dataset = preview?.datasets.find((item) => item.entity === shown);
  const isProblem = (record) => record.issues.some((issue) => issue.level !== "info");
  const records = (dataset?.records ?? []).filter((record) => showOnly === "all" || isProblem(record));
  const exportable = totals(preview?.datasets).exportable;
  const reachable = [true, !!description, !!preview, !!result];

  return (
    <div className="operations-workspace sig-export">
      <header className="operations-header">
        <div>
          <h2>Exportation vers SIG Facturation</h2>
          <p>Prépare les données Sage dans des fichiers que SIG Facturation importe tels quels. La base Sage est seulement lue.</p>
        </div>
        {description ? <span className="sig-source">{EDITIONS[description.edition]} · {database}</span> : null}
      </header>

      <nav className="operations-tabs" aria-label="Étapes de l’exportation">
        {STEPS.map((label, index) => (
          <button key={label} type="button" className={step === index ? "active" : ""} disabled={!reachable[index] || !!busy} onClick={() => setStep(index)}>
            {index + 1}. {label}
          </button>
        ))}
      </nav>

      {error ? <div className="operations-error" role="alert">{error}</div> : null}

      {step === 0 ? (
        <section className="operations-card">
          <div className="operations-form-grid">
            <label>
              Connexion Sage
              <select value={connectionId} disabled={!!busy} onChange={(event) => { setConnectionId(event.target.value); setDatabase(""); }}>
                {!connections.length ? <option value="">Aucune connexion enregistrée</option> : null}
                {connections.map((item) => <option key={item.id} value={item.id}>{item.name || item.host}</option>)}
              </select>
            </label>
            <label>
              Société / base de données
              <select value={database} disabled={!!busy || !databases.length} onChange={(event) => setDatabase(event.target.value)}>
                <option value="">{databases.length ? "Choisir une base" : "Lecture des bases…"}</option>
                {databases.map((name) => <option key={name} value={name}>{name}</option>)}
              </select>
            </label>
          </div>
          {!connections.length ? <p className="operations-empty">Créez d’abord une connexion avec le bouton « + » du menu.</p> : null}
          <div className="sig-actions">
            <button type="button" className="btn btn-accent" disabled={!connectionId || !databases.includes(database) || !!busy} onClick={openSource}>
              {busy === "source" ? "Ouverture…" : "Continuer"}
            </button>
          </div>
        </section>
      ) : null}

      {step === 1 && description ? (
        <>
          <section className="operations-card">
            <h3>Données à exporter</h3>
            <div className="sig-entities">
              {description.entities.map((item) => (
                <label key={item.entity} className={`sig-entity ${item.unavailable ? "disabled" : ""}`}>
                  <input type="checkbox" disabled={!!item.unavailable || !!busy} checked={selected.includes(item.entity)} onChange={() => toggle(item.entity)} />
                  <span>
                    <strong>{item.label}</strong>
                    <small>{item.unavailable ?? `${number(item.detected)} dans Sage${item.module ? ` · module ${item.module} de SIG requis` : ""}`}</small>
                  </span>
                </label>
              ))}
            </div>
          </section>

          <section className="operations-card">
            <h3>Options</h3>
            <div className="operations-form-grid">
              <label>
                Champ Sage contenant l’IFU
                <select value={options.ifuField} onChange={(event) => changeOptions({ ...options, ifuField: event.target.value })}>
                  <option value="identifiant">N° d’identifiant (TVA)</option>
                  <option value="siret">N° Siret</option>
                  <option value="none">Aucun</option>
                </select>
              </label>
              <label>
                Champ Sage contenant le RCCM
                <select value={options.rccmField} onChange={(event) => changeOptions({ ...options, rccmField: event.target.value })}>
                  <option value="siret">N° Siret</option>
                  <option value="identifiant">N° d’identifiant (TVA)</option>
                  <option value="none">Aucun</option>
                </select>
              </label>
              {selected.some((entity) => DOCUMENTS.includes(entity)) ? (
                <>
                  <label>Documents du<input type="date" value={options.dateFrom} onChange={(event) => changeOptions({ ...options, dateFrom: event.target.value })} /></label>
                  <label>au<input type="date" value={options.dateTo} onChange={(event) => changeOptions({ ...options, dateTo: event.target.value })} /></label>
                </>
              ) : null}
            </div>
            <label className="sig-check"><input type="checkbox" checked={options.includeInactive} onChange={(event) => changeOptions({ ...options, includeInactive: event.target.checked })} />Inclure les fiches en sommeil</label>
            <label className="sig-check"><input type="checkbox" checked={options.untrackedAreServices} onChange={(event) => changeOptions({ ...options, untrackedAreServices: event.target.checked })} />Traiter les articles non suivis en stock comme des services</label>
            <label className="sig-check"><input type="checkbox" checked={options.includeStock} onChange={(event) => changeOptions({ ...options, includeStock: event.target.checked })} />Reprendre le stock (somme des dépôts)</label>
            {dateError ? <div className="operations-error">{dateError}</div> : null}
            <div className="sig-actions">
              <button type="button" className="btn" disabled={!!busy || !!dateError || !availableEntities(description).length} onClick={exportAll}>Tout exporter</button>
              <button type="button" className="btn btn-accent" disabled={!!busy || !!dateError || !selected.length} onClick={() => check()}>
                {busy === "preview" ? "Contrôle en cours…" : "Contrôler les données"}
              </button>
            </div>
          </section>

          <details className="operations-card">
            <summary>Ce que SIG Facturation ne sait pas importer</summary>
            <ul className="sig-limits">{description.not_importable.map(([what, why]) => <li key={what}><strong>{what}</strong> : {why}</li>)}</ul>
          </details>
        </>
      ) : null}

      {step === 2 && preview ? (
        <>
          <section className="operations-card">
            <CountsTable counts={preview.datasets} selected={shown} onSelect={setShown} />
            {preview.taxes.length ? (
              <details>
                <summary>Correspondance des taux de TVA</summary>
                <div className="sig-vat">
                  {preview.taxes.map((tax) => {
                    const automatic = defaultVatTarget(tax.rate);
                    return (
                      <label key={tax.code}>
                        <span>{tax.code} · {tax.name} ({formatCell(tax.rate)} %)</span>
                        <select value={options.vatMap[tax.code] ?? automatic} onChange={(event) => changeOptions({ ...options, vatMap: { ...options.vatMap, [tax.code]: event.target.value } })}>
                          <option value="own">Créer ce taux dans SIG</option>
                          {preview.vat_groups.map(([group, rate]) => <option key={group} value={group}>Groupe {group} ({formatCell(rate)} %)</option>)}
                        </select>
                      </label>
                    );
                  })}
                </div>
              </details>
            ) : null}
          </section>

          {dataset ? (
            <section className="operations-card">
              <h3>{dataset.label} : aperçu</h3>
              {dataset.rows.length ? (
                <div className="sig-preview">
                  <table className="sig-table">
                    <thead><tr>{dataset.headers.map((title) => <th key={title}>{title}</th>)}</tr></thead>
                    <tbody>{dataset.rows.map((row, index) => <tr key={index}>{row.map((cell, column) => <td key={column} className={typeof cell === "number" ? "number" : ""}>{dataset.headers[column] === "Compte comptable" ? cell : formatCell(cell)}</td>)}</tr>)}</tbody>
                  </table>
                </div>
              ) : <p className="operations-empty">Aucune ligne à exporter pour ce type.</p>}

              <div className="sig-issues-head">
                <h3>Anomalies et exclusions</h3>
                <select aria-label="Remarques affichées" value={showOnly} onChange={(event) => setShowOnly(event.target.value)}>
                  <option value="problems">Avertissements et erreurs</option>
                  <option value="all">Toutes les remarques et exclusions</option>
                </select>
              </div>
              {records.length ? (
                <ul className="sig-records">
                  {records.map((record) => <RecordIssues key={record.key} entity={dataset.entity} record={record} options={options} onChange={changeOptions} />)}
                </ul>
              ) : <p className="operations-empty">Rien à signaler.</p>}
              {dataset.records_total > dataset.records.length ? (
                <p className="operations-empty">{number(dataset.records.length)} fiches affichées sur {number(dataset.records_total)}. La liste complète sera dans rapport-anomalies.csv.</p>
              ) : null}
            </section>
          ) : null}

          <section className="operations-card sig-footer">
            {running ? (
              <div className="sig-progress" role="status">
                <span>{job?.phase ?? "Préparation"} · {job?.percent ?? 0} %</span>
                <div className="export-job-track"><span style={{ width: `${job?.percent ?? 0}%` }} /></div>
                <button type="button" className="btn" onClick={() => cancel(jobId)}>Annuler</button>
              </div>
            ) : (
              <>
                <label>Format<select value={format} onChange={(event) => setFormat(event.target.value)}><option value="xlsx">Excel (.xlsx)</option><option value="csv">CSV</option></select></label>
                <label className="sig-check"><input type="checkbox" checked={zip} onChange={(event) => setZip(event.target.checked)} />Ajouter une archive ZIP pour le transport</label>
                <div className="sig-actions">
                  {stale ? (
                    <button type="button" className="btn btn-accent" disabled={!!busy || !!dateError || !selected.length} onClick={() => check()}><RefreshCw size={12} />{busy === "preview" ? "Contrôle en cours…" : "Appliquer et recontrôler"}</button>
                  ) : (
                    <button type="button" className="btn btn-accent" disabled={!!busy || !exportable} onClick={run}>Exporter {number(exportable)} enregistrement(s)</button>
                  )}
                </div>
              </>
            )}
          </section>
        </>
      ) : null}

      {step === 3 && result ? (
        <section className="operations-card">
          <h3 className="sig-done"><CheckCircle2 size={16} /> Export terminé</h3>
          <CountsTable counts={result.counts} />
          {totals(result.counts).excluded || totals(result.counts).warnings ? (
            <p className="operations-warning"><AlertTriangle size={12} /> Le détail des exclusions et avertissements est dans rapport-anomalies.csv.</p>
          ) : null}
          <h3>Fichiers, dans l’ordre d’import dans SIG</h3>
          <ol className="sig-files">
            {result.files.map((file) => (
              <li key={file.name}><strong>{file.name}</strong> : {number(file.records)} enregistrement(s), type « {result.counts.find((item) => item.entity === file.entity)?.label} »</li>
            ))}
          </ol>
          <p className="operations-empty">Dans SIG : Paramètres → Import de données. SIG ne lit pas les ZIP : importer les fichiers un par un. Voir LISEZ-MOI.txt.</p>
          <p className="operations-warning"><AlertTriangle size={12} /> Dates de création : elles sont dans les fichiers, mais SIG 0.8.9 note la date d’import à la place. Pour les conserver, importer dans une version de SIG qui propose le champ « Date de création ».</p>
          <p className="sig-folder">{result.folder}</p>
          <div className="sig-actions">
            <button type="button" className="btn" onClick={() => { setResult(null); setStep(1); }}>Nouvel export</button>
            <button type="button" className="btn btn-accent" onClick={() => sigExportOpenFolder(result.folder).catch((reason) => setError(String(reason)))}><FolderOpen size={12} />Ouvrir le dossier</button>
          </div>
        </section>
      ) : null}
    </div>
  );
}
