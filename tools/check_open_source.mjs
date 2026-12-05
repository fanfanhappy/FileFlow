// SPDX-License-Identifier: GPL-3.0-only
import {test} from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import {spawnSync} from 'node:child_process';
import {createHash} from 'node:crypto';
const root=path.resolve(import.meta.dirname,'..');
test('canonical GPL, package declarations and every collected notice match recorded hashes',()=>{
 assert.equal(createHash('sha256').update(fs.readFileSync(path.join(root,'LICENSE'))).digest('hex'),'fb981668c18a279e285fc4d83fba1e836cc84dd4daa73c9697d3cfd2d8aca6e0');
 assert.equal(JSON.parse(fs.readFileSync(path.join(root,'package.json'))).license,'GPL-3.0-only');
 for(const manifest of ['src-tauri/Cargo.toml','native/fileflow-shell/Cargo.toml'])assert.match(fs.readFileSync(path.join(root,manifest),'utf8'),/license = "GPL-3.0-only"/);
 const inventory=JSON.parse(fs.readFileSync(path.join(root,'licenses/inventory.json')));
 for(const [file,expected] of Object.entries(inventory.locks)){const value=fs.readFileSync(path.join(root,file),'utf8');for(const text of [value.replace(/\r\n/g,'\n'),value.replace(/\r?\n/g,'\r\n')])assert.equal(createHash('sha256').update(text.replace(/\r\n/g,'\n')).digest('hex'),expected);}
 for(const p of inventory.packages){assert.ok(p.license);assert.ok(p.texts.length);for(const t of p.texts){assert.ok(t.file.startsWith('licenses/texts/'));assert.equal(createHash('sha256').update(fs.readFileSync(path.join(root,t.file))).digest('hex'),t.sha256);}}
 for(const f of ['NOTICE','PRIVACY.md','CONTRIBUTING.md','DCO.txt','SECURITY.md','ASSETS.md','TRADEMARKS.md'])assert.ok(fs.statSync(path.join(root,f)).size>200);
});
test('DCO checker accepts a real trailer, rejects prose-only text and checks every commit',()=>{
 fs.mkdirSync(path.join(root,'work'),{recursive:true});
 const cwd=fs.mkdtempSync(path.join(root,'work/dco-fixture-'));
 const env={...process.env,GIT_AUTHOR_NAME:'DCO Test Fixture',GIT_AUTHOR_EMAIL:'fixture@example.invalid',GIT_COMMITTER_NAME:'DCO Test Fixture',GIT_COMMITTER_EMAIL:'fixture@example.invalid'};
 const git=(args,input)=>{const r=spawnSync('git',args,{cwd,env,encoding:'utf8',input});assert.equal(r.status,0,r.stderr);return r.stdout.trim();};
 git(['init','--quiet']);git(['commit','--allow-empty','--quiet','-m','fixture base']);const base=git(['rev-parse','HEAD']);
 git(['commit','--allow-empty','--quiet','-F','-'],'Fixture valid\n\nSigned-off-by: DCO Test Fixture <fixture@example.invalid>\n');let head=git(['rev-parse','HEAD']);
 const check=(b,h)=>spawnSync(process.execPath,[path.join(root,'tools/check_dco.mjs'),b,h],{cwd,encoding:'utf8'});
 assert.equal(check(base,head).status,0);
 git(['commit','--allow-empty','--quiet','-F','-'],'Fixture invalid\n\nSigned-off-by: DCO Test Fixture <fixture@example.invalid>\n\nThis paragraph is after the supposed trailer.\n');head=git(['rev-parse','HEAD']);assert.equal(check(base,head).status,1);
 git(['commit','--allow-empty','--quiet','-F','-'],'Another valid\n\nSigned-off-by: DCO Test Fixture <fixture@example.invalid>\n');head=git(['rev-parse','HEAD']);assert.equal(check(base,head).status,1);
 assert.notEqual(check('not-a-sha',head).status,0);
 // The isolated fixture stays under ignored work/; no production Git identity is changed.
});
