// Pure helpers of the « Exportation » screen.

export const DEFAULT_OPTIONS = {
  includeInactive: false,
  ifuField: "identifiant",
  rccmField: "siret",
  untrackedAreServices: true,
  includeStock: true,
  dateFrom: "",
  dateTo: "",
  vatMap: {},
  corrections: {},
  excluded: {},
};

export const FIELD_LABELS = {
  nom: "Nom / Raison sociale",
  ifu: "N° IFU",
  email: "E-mail",
  telephone: "Téléphone",
  code: "Code article",
  designation: "Désignation",
  prix: "Prix de vente",
  creation: "Date de création (jj/mm/aaaa)",
};

const STANDARD_GROUPS = [["A", 0], ["B", 18], ["C", 10]];

export function availableEntities(description) {
  return (description?.entities ?? []).filter((item) => !item.unavailable).map((item) => item.entity);
}

/** Group chosen when the user has not decided, as the export engine does it. */
export function defaultVatTarget(rate) {
  return STANDARD_GROUPS.find(([, value]) => Math.abs(value - rate) < 0.001)?.[0] ?? "own";
}

export function setCorrection(options, entity, key, field, value) {
  const byEntity = { ...(options.corrections[entity] ?? {}) };
  const fields = { ...(byEntity[key] ?? {}) };
  if (value === null) delete fields[field];
  else fields[field] = value;
  if (Object.keys(fields).length) byEntity[key] = fields;
  else delete byEntity[key];
  return { ...options, corrections: { ...options.corrections, [entity]: byEntity } };
}

export function toggleExcluded(options, entity, key) {
  const current = options.excluded[entity] ?? [];
  const next = current.includes(key) ? current.filter((item) => item !== key) : [...current, key];
  return { ...options, excluded: { ...options.excluded, [entity]: next } };
}

export function totals(counts) {
  return (counts ?? []).reduce(
    (sum, item) => ({
      detected: sum.detected + item.detected,
      exportable: sum.exportable + item.exportable,
      excluded: sum.excluded + item.excluded,
      warnings: sum.warnings + item.warnings,
    }),
    { detected: 0, exportable: 0, excluded: 0, warnings: 0 },
  );
}

/** Fields of a record that can be corrected here, each once. */
export function correctableFields(record) {
  return [...new Set((record.issues ?? []).map((issue) => issue.field).filter(Boolean))];
}

export function periodError({ dateFrom, dateTo }) {
  return dateFrom && dateTo && dateFrom > dateTo ? "La date de début est après la date de fin." : "";
}

export function formatCell(value) {
  if (value === null || value === undefined) return "";
  return typeof value === "number"
    ? new Intl.NumberFormat("fr-FR", { maximumFractionDigits: 4 }).format(value)
    : value;
}
