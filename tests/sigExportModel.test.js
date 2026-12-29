import test from "node:test";
import assert from "node:assert/strict";
import {
  availableEntities, correctableFields, DEFAULT_OPTIONS, defaultVatTarget, periodError, setCorrection, toggleExcluded, totals,
} from "../src/components/SigExport/exportModel.js";

test("only the entities the database can provide are part of a full export", () => {
  assert.deepEqual(availableEntities({ entities: [{ entity: "clients" }, { entity: "depots", unavailable: "absent" }] }), ["clients"]);
  assert.deepEqual(availableEntities(null), []);
});

test("the VAT group shown by default is the one the engine uses", () => {
  assert.deepEqual([0, 18, 10, 20].map(defaultVatTarget), ["A", "B", "C", "own"]);
});

test("corrections and exclusions are added, removed, and never mutate the options", () => {
  const corrected = setCorrection(DEFAULT_OPTIONS, "clients", "C1", "nom", "Alpha");
  assert.deepEqual(corrected.corrections, { clients: { C1: { nom: "Alpha" } } });
  assert.deepEqual(setCorrection(corrected, "clients", "C1", "nom", null).corrections, { clients: {} });
  const excluded = toggleExcluded(DEFAULT_OPTIONS, "clients", "C1");
  assert.deepEqual(excluded.excluded, { clients: ["C1"] });
  assert.deepEqual(toggleExcluded(excluded, "clients", "C1").excluded, { clients: [] });
  assert.deepEqual(DEFAULT_OPTIONS.corrections, {});
});

test("totals, correctable fields and period", () => {
  const item = { detected: 3, exportable: 2, excluded: 1, warnings: 1 };
  assert.deepEqual(totals([item, item]), { detected: 6, exportable: 4, excluded: 2, warnings: 2 });
  assert.deepEqual(correctableFields({ issues: [{ field: "nom" }, { field: null }, { field: "nom" }] }), ["nom"]);
  assert.equal(periodError({ dateFrom: "2025-02-01", dateTo: "2025-01-01" }) !== "", true);
  assert.equal(periodError({ dateFrom: "", dateTo: "2025-01-01" }), "");
});
