// SPDX-License-Identifier: GPL-3.0-only
// Generate from locked metadata and the installed package license files; never infer missing terms.
import fs from 'node:fs';
import path from 'node:path';
import {spawnSync} from 'node:child_process';
import {createHash} from 'node:crypto';
const root=path.resolve(import.meta.dirname,'..'),check=process.argv.includes('--check');
const hash=b=>createHash('sha256').update(b).digest('hex');
const read=p=>fs.readFileSync(path.join(root,p));
const json=p=>JSON.parse(read(p).toString('utf8').replace(/^\uFEFF/,''));
const overrides=json('tools/license_overrides.json'),texts=new Map(),packages=new Map();
function files(folder){return fs.readdirSync(folder,{withFileTypes:true}).filter(f=>f.isFile()&&/^(licen[cs]e|copying|notice|copyright|unlicense)([-_. ].*)?$/i.test(f.name)).map(f=>path.join(folder,f.name));}
function licenses(folder,key){let candidates=files(folder),references=[];for(const file of candidates){const bytes=fs.readFileSync(file);if(!bytes.length)continue;const id=hash(bytes);texts.set(`licenses/texts/${id}.txt`,bytes);references.push({name:path.basename(file),file:`licenses/texts/${id}.txt`,sha256:id});}
 if(overrides[key]){const o=overrides[key],bytes=read(o.file);if(hash(bytes)!==o.sha256)throw Error('Override checksum mismatch: '+key);const id=hash(bytes);texts.set(`licenses/texts/${id}.txt`,bytes);references.push({name:'upstream license',file:`licenses/texts/${id}.txt`,sha256:id,url:o.url,revision:o.revision||null,kind:o.kind||'upstream'});}
 if(!references.length)throw Error('No license text for '+key);return references.sort((a,b)=>a.name.localeCompare(b.name,'en'));
}
for(const manifest of ['src-tauri/Cargo.toml','native/fileflow-shell/Cargo.toml']){
 const run=spawnSync('cargo',['metadata','--manifest-path',manifest,'--locked','--format-version','1','--filter-platform','x86_64-pc-windows-msvc'],{cwd:root,encoding:'utf8',maxBuffer:32*1024*1024});if(run.status!==0)throw Error(run.stderr);
 const data=JSON.parse(run.stdout),nodes=new Map(data.resolve.nodes.map(n=>[n.id,n])),roles=new Map();
 function visit(id,role){const current=roles.get(id)||new Set();if(current.has(role))return;current.add(role);roles.set(id,current);for(const dep of nodes.get(id)?.deps||[]){for(const kind of dep.dep_kinds){visit(dep.pkg,role==='runtime'?(kind.kind==='build'?'build':kind.kind==='dev'?'test':'runtime'):role);}}}
 for(const id of data.workspace_members)visit(id,'runtime');
 for(const p of data.packages){if(p.name==='fileflow'||p.name==='fileflow-shell'||!roles.has(p.id))continue;if(!p.license)throw Error('No SPDX declaration: '+p.name);const key=`cargo:${p.name}@${p.version}`,prior=packages.get(key);packages.set(key,{ecosystem:'cargo',name:p.name,version:p.version,license:p.license,repository:p.repository,source:p.source,scopes:[...new Set([...(prior?.scopes||[]),...roles.get(p.id)])].sort(),texts:licenses(path.dirname(p.manifest_path),`${p.name}@${p.version}`)});}
}
const lock=json('package-lock.json'),notInstalled=[];
for(const [location,p] of Object.entries(lock.packages)){if(!location)continue;const folder=path.join(root,location);if(!fs.existsSync(path.join(folder,'package.json'))){if(!p.optional)throw Error('Run npm ci; missing '+location);notInstalled.push({name:location,version:p.version,license:p.license||null,reason:'optional package not installed on this Windows build host'});continue;}
 const manifest=JSON.parse(fs.readFileSync(path.join(folder,'package.json'),'utf8')),name=manifest.name,license=manifest.license||p.license;if(manifest.version!==p.version)throw Error('Installed version does not match lockfile: '+location);if(typeof license!=='string')throw Error('No license declaration: '+name);packages.set(`npm:${name}@${p.version}`,{ecosystem:'npm',name,version:p.version,license,repository:typeof manifest.repository==='object'?manifest.repository.url:manifest.repository||null,source:p.resolved||null,scopes:[p.dev?'build/test':'runtime'],texts:licenses(folder,`${name}@${p.version}`)});
}
const rows=[...packages.values()].sort((a,b)=>(a.ecosystem+':'+a.name+'@'+a.version).localeCompare(b.ecosystem+':'+b.name+'@'+b.version,'en'));
const report={schemaVersion:1,lockHashLineEndings:'LF',platform:'x86_64-pc-windows-msvc',locks:Object.fromEntries(['package-lock.json','src-tauri/Cargo.lock','native/fileflow-shell/Cargo.lock'].map(p=>[p,hash(Buffer.from(read(p).toString('utf8').replace(/\r\n/g,'\n')))])),packages:rows,optionalNotInstalled:notInstalled};
const notice='# 第三方许可清单\n\n由 `node tools/generate_third_party.mjs` 根据锁文件、Windows依赖图及本机已安装包生成；`--check` 校验一致性。包含运行、构建与测试依赖，不代表每项都进入可执行文件。元数据不是完整的法律兼容性结论。\n\n原始许可表达式保留，斜杠形式为上游历史声明；OR不表示必须同时选用，AND义务须合并考虑。随附实际包内许可／NOTICE文本，补取的上游来源记录在 `licenses/inventory.json`。FileFlow的GPL不改变第三方权利。\n\n微软WebView2运行时／引导程序、NSIS和SQLite内嵌C源码另见 [NOTICE](NOTICE)；未安装的其他平台可选npm包列在JSON中，不作为本Windows构建已收集文本的组件。\n\n| 生态 | 包／版本 | 上游许可声明 | 用途 | 原文 |\n| --- | --- | --- | --- | --- |\n'+rows.map(p=>`| ${p.ecosystem} | ${p.name} ${p.version} | ${p.license.replaceAll('|','\\|')} | ${p.scopes.join(', ')} | ${p.texts.map((t,i)=>`[${i+1}](${t.file})`).join(' ')} |`).join('\n')+'\n';
const outputs=new Map([...texts,['licenses/inventory.json',Buffer.from(JSON.stringify(report,null,2)+'\n')],['THIRD_PARTY_NOTICES.md',Buffer.from(notice)]]);
for(const [file,bytes] of outputs){const destination=path.join(root,file);if(check){if(!fs.existsSync(destination)||!fs.readFileSync(destination).equals(bytes))throw Error('License inventory is stale or missing: '+file);}else{fs.mkdirSync(path.dirname(destination),{recursive:true});fs.writeFileSync(destination,bytes);}}
console.log(`${check?'Verified':'Generated'} ${rows.length} dependency records, ${texts.size} distinct license texts; ${notInstalled.length} optional packages not installed.`);
