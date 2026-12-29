// Uploads a signed Windows build to release.sigfac.safreco.tech as a DRAFT release.
// Publication is a human decision, made in the dashboard (https://admin.sigfac.safreco.tech/).
//
//   node scripts/upload-tauri-release.mjs [--dry-run] [--version=X.Y.Z] [--channel=stable|beta|internal] [--notes="..."]
//
// Two files are sent: the .exe installer (manual download) and the .nsis.zip that Tauri v1 installs.
//
// Token: SAFRECO_SDB_UPLOAD_TOKEN, or the file ~/.tauri/safreco-upload-token-sage-data-bridge.
// It can only create drafts for Sage Data Bridge; the token of SIG Facturation is refused. Never commit it.
import { existsSync, readFileSync, statSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import process from "node:process";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const NSIS_DIR = path.join(ROOT, "src-tauri", "target", "release", "bundle", "nsis");
const SERVER = (process.env.SAFRECO_RELEASE_URL || "https://release.sigfac.safreco.tech").replace(/\/$/, "");
const TOKEN_FILE = path.join(os.homedir(), ".tauri", "safreco-upload-token-sage-data-bridge");
const PRODUCT = "sage-data-bridge";

const arg = (name, fallback = "") => {
  const hit = process.argv.find((a) => a.startsWith(`--${name}=`));
  return hit ? hit.slice(name.length + 3) : fallback;
};

function token() {
  if (process.env.SAFRECO_SDB_UPLOAD_TOKEN) return process.env.SAFRECO_SDB_UPLOAD_TOKEN.trim();
  if (existsSync(TOKEN_FILE)) return readFileSync(TOKEN_FILE, "utf8").trim();
  throw new Error(`Missing SAFRECO_SDB_UPLOAD_TOKEN (or ${TOKEN_FILE}). Create one in the dashboard: Jetons de dépôt.`);
}

async function send(file, fields) {
  const form = new FormData();
  for (const [name, value] of Object.entries({ productid: PRODUCT, platform: "windows-x86_64", ...fields })) form.append(name, value);
  form.append("file", new Blob([readFileSync(file)]), path.basename(file));
  const res = await fetch(`${SERVER}/upload/`, { method: "POST", headers: { "x-api-key": token() }, body: form });
  const text = await res.text();
  let body;
  try { body = JSON.parse(text); } catch { body = null; }
  if (!res.ok || !body?.success) {
    const message = Array.isArray(body) ? body.map((e) => e.error).join("; ") : text.slice(0, 300);
    throw new Error(`Upload of ${path.basename(file)} failed: HTTP ${res.status} ${message}`);
  }
  console.log(`Sent ${body.value.file.filename}  sha256 ${body.value.file.sha256}`);
  return body.value;
}

async function main() {
  const version = arg("version", process.env.RELEASE_VERSION || JSON.parse(readFileSync(path.join(ROOT, "package.json"), "utf8")).version);
  const channelid = arg("channel", "stable");
  const notes = arg("notes", process.env.RELEASE_NOTES || `Sage Data Bridge ${version}`);

  const installer = path.join(NSIS_DIR, `Sage Data Bridge_${version}_x64-setup.exe`);
  const updater = path.join(NSIS_DIR, `Sage Data Bridge_${version}_x64-setup.nsis.zip`);
  const sigFile = `${updater}.sig`;
  for (const file of [installer, updater, sigFile]) if (!existsSync(file)) throw new Error(`Missing ${file} (build with build-release.bat)`);
  if (statSync(updater).mtimeMs < statSync(installer).mtimeMs - 1000) throw new Error("The updater archive is older than the installer. Rebuild with the signing key.");

  if (process.argv.includes("--dry-run")) {
    console.log(`Would upload to ${SERVER}, channel ${channelid}:`);
    for (const file of [installer, updater]) console.log(`  ${file} (${(statSync(file).size / 1048576).toFixed(1)} MB)`);
    return;
  }

  const release = { version, channelid, notes };
  await send(installer, { ...release, kind: "installer", isupdater: "false" });
  const v = await send(updater, { ...release, kind: "updater", isupdater: "true", signature: readFileSync(sigFile, "utf8").trim() });

  console.log(`Draft ${v.version}, signature ${v.file.sigstatus} (${v.file.sigdetail || ""})`);
  for (const c of v.checks) console.log(`  ${c.ok ? "✓" : "✕"} ${c.name}`);
  console.log(v.ready ? `Ready. Publish it in ${v.url}` : "Not publishable yet: see the failed checks above.");
  if (!v.ready) process.exitCode = 2;
}

main().catch((error) => {
  console.error(error instanceof Error ? error.message : error);
  process.exit(1);
});
