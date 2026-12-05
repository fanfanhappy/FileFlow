// SPDX-License-Identifier: GPL-3.0-only
import {spawnSync} from 'node:child_process';
const [base,head]=process.argv.slice(2);
if(!/^[a-f0-9]{40}$/i.test(base||'')||!/^[a-f0-9]{40}$/i.test(head||''))throw Error('Provide exact base and head commit SHAs.');
function git(args,input){const r=spawnSync('git',args,{encoding:'utf8',input,maxBuffer:8*1024*1024});if(r.status!==0)throw Error(r.stderr);return r.stdout;}
const commits=git(['rev-list','--no-merges',`${base}..${head}`]).trim().split('\n').filter(Boolean),missing=[];
for(const id of commits){const body=git(['show','-s','--format=%B',id]),trailers=git(['interpret-trailers','--parse'],body);if(!/^Signed-off-by:\s+[^<>\r\n]+\s+<[^<>\s@]+@[^<>\s@]+>\s*$/im.test(trailers))missing.push(id);}
if(missing.length){console.error('DCO Signed-off-by trailer missing: '+missing.join(', '));process.exit(1);}
console.log(`DCO trailer format verified for ${commits.length} non-merge commits. This does not verify identity or copyright ownership.`);
