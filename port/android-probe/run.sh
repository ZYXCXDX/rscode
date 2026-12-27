#!/bin/sh
# Runs the headless extension host probe and says LULUS (pass) or GAGAL (fail).
cd "$(dirname "$0")" || exit 1
chmod +x exthost-probe
./exthost-probe --runtime node --entry out-exthost/bootstrap-exthost.js --extensions extensions > report.json 2> error.log
code=$?
node -e '
const fs = require("fs");
let r;
try { r = JSON.parse(fs.readFileSync("report.json", "utf8")); } catch { process.exit(1); }
const ok = r.mainToHostRoundTrip && r.hostToMainRoundTrip && r.codeExtensions > 0 && r.activations.every(a => !a.activationError && !String(a.result).startsWith("error"));
console.log(`handshake ${r.handshakeMs} ms, ekstensi diaktifkan: ${r.codeExtensions}`);
process.exit(ok ? 0 : 1);
'
result=$?
if [ "$code" = 0 ] && [ "$result" = 0 ]; then echo "LULUS"; else echo "GAGAL (kirim isi error.log dan report.json)"; tail -n 30 error.log; exit 1; fi
