// Prints the SQL that builds a small Sage 1000 sample in tempdb, with the column names and types of
// the real dictionary exported in sql-results-*.csv. Usage:
//   node interop/sage1000-tempdb.mjs > s1000.sql && sqlcmd -E -S localhost -d tempdb -f 65001 -i s1000.sql
// then: interop/run.sh OUTPUT_FOLDER tempdb. tempdb is emptied when SQL Server restarts.
import { readFileSync, readdirSync } from "node:fs";

const file = readdirSync(".").find((name) => /^sql-results-.*\.csv$/.test(name));
const tables = {};
for (const line of readFileSync(file, "utf8").replaceAll("\r", "").split("\n").slice(1)) {
  const [, table, , , column, type, length] = line.split(",");
  (tables[table] ??= []).push([column, type, Number(length)]);
}
const sqlType = (type, length) => {
  if (type === "TOID") return "varchar(32)";
  if (type === "nvarchar") return length < 0 ? "nvarchar(max)" : `nvarchar(${Math.max(length / 2, 1)})`;
  if (type === "char" || type === "varchar") return `${type}(${length})`;
  if (type === "decimal") return "decimal(18,6)";
  return type;
};
const wanted = ["TTIERS", "TROLETIERS", "TCOMPTEGENERAL", "TSITE", "TADRESSE", "SDB_ARTICLE"];
const out = ["SET NOCOUNT ON;"];
for (const table of wanted) {
  if (!tables[table]) throw new Error(`${table} is not in the dictionary`);
  out.push(`IF OBJECT_ID('dbo.${table}') IS NOT NULL DROP TABLE dbo.${table};`);
  out.push(`CREATE TABLE dbo.${table} (${tables[table].map(([c, t, l]) => `[${c}] ${sqlType(t, l)} NULL`).join(", ")});`);
}
const insert = (table, row) => out.push(
  `INSERT INTO dbo.${table} (${Object.keys(row).map((c) => `[${c}]`).join(", ")}) VALUES (${Object.values(row).map((v) => typeof v === "number" ? v : `N'${v.replaceAll("'", "''")}'`).join(", ")});`,
);
insert("TCOMPTEGENERAL", { oid: "G41", codeCompte: "411100" });
insert("TCOMPTEGENERAL", { oid: "G40", codeCompte: "401100" });
insert("TCOMPTEGENERAL", { oid: "G42", codeCompte: "421000" });
insert("TADRESSE", { oid: "A1", nomRueVoie: "Avenue de l'Indépendance", codePostal: "01 BP 12", ville: "Ouagadougou", telephone1: "25300000", eMail: "site@exemple.bf" });
insert("TSITE", { oid: "S1", oidAdresse: "A1" });
const tiers = [
  ["T1", "CLI001", "Société Élan", "00011111A", "G41", "S1", 1],
  ["T1", "CLI001", "Société Élan", "00011111A", "G41", "", 1], // two roles of the same kind
  ["T1", "CLI001", "Société Élan", "00011111A", "G40", "", 1], // also a supplier
  ["T2", "FOU001", "Négoce du Centre", "", "G40", "", 1],
  ["T3", "CLI002", "Client arrêté", "", "G41", "", 0],
  ["T4", "SAL001", "Salarié", "", "G42", "", 1],
];
const seen = new Set();
tiers.forEach(([oid, code, raisonSociale, numeroTVACEE, account, site, enActivite], i) => {
  if (!seen.has(oid)) insert("TTIERS", { oid, code, raisonSociale, numeroTVACEE, dateCreation: `201${i}-06-15T00:00:00` });
  seen.add(oid);
  insert("TROLETIERS", { oid: `R${i}`, oidTiers: oid, oidcomptePrivilegie: account, enActivite, ...(site ? { oidsitePrivilegie: site } : {}) });
});
insert("SDB_ARTICLE", { id: "1", code: "PRE1", libelle: "Prestation d'étude", prix_ht: 1500.5, taux_tva: 18, unite: "Jour", en_activite: 1, created_at: "2021-09-30T08:00:00Z" });
insert("SDB_ARTICLE", { id: "2", code: "PRE2", libelle: "Formation", prix_ht: 100, taux_tva: 0.055, unite: "Heure", en_activite: 1, created_at: "2021-09-30T08:00:00Z" });
console.log(out.join("\n"));
