import fs from 'node:fs';
import assert from 'node:assert/strict';
import Ajv from 'ajv/dist/2020.js';
import {parse as parseLossless,isLosslessNumber} from 'lossless-json';
const read=p=>JSON.parse(fs.readFileSync(p,'utf8'));
const schemaRaw=fs.readFileSync('docs/auth-security-v2.schema.json','utf8');
const schema=JSON.parse(schemaRaw),f=read('tests/fixtures/auth-security-v2.json');
const exactSchema=parseLossless(schemaRaw);
const numericSchemas=[exactSchema.$defs.Device.properties.expires_at.anyOf[0],exactSchema.$defs.RevokeOthers.properties.revoked,exactSchema.$defs.Removed.properties.removed];
for(const field of numericSchemas){assert.equal(field.maximum.value,'9223372036854775807');assert.equal(field.minimum.value,'0');}

const ajv=new Ajv({strict:false,allErrors:true});ajv.addFormat('int64',true);ajv.addSchema(schema);
const valid=(name,v)=>ajv.getSchema(schema.$id+'#/$defs/'+name)(v);
const token='a'.repeat(64),browser='b'.repeat(64);
const all=(h,k)=>h.filter(([n])=>n.toLowerCase()===k).map(([,v])=>v);
function credential(h){
 const auth=all(h,'authorization'),cookies=all(h,'cookie').flatMap(v=>v.split(';')).map(v=>v.trim()).filter(v=>/^groovedl_session(?:\s*=|$)/.test(v));
 if(auth.length>1||cookies.length>1||auth.length&&cookies.length)return null;
 if(auth.length){const m=/^Bearer ([0-9a-f]{64})$/i.exec(auth[0]);return m&&m[1]===token?'app':null;}
 if(cookies.length!==1||cookies[0]!=='groovedl_session='+browser)return null;
 const web=all(h,'x-groovedl-web'),site=all(h,'sec-fetch-site');
 return web.length===1&&web[0]==='1'&&(site.length===0||site.length===1&&site[0]==='same-origin')?'browser':null;
}
for(const c of f.header_cases){assert.equal(credential(c.headers),c.kind,c.name);assert.equal(credential(c.headers)?200:401,c.status,c.name);}
function duplicateTop(raw){
 let i=0,depth=0,expect=false;const seen=new Set();
 while(i<raw.length){const c=raw[i++];if(c==='"'){const start=i-1;while(i<raw.length){const x=raw[i++];if(x==='\\'){i++;continue;}if(x==='"')break;}if(depth===1&&expect){const k=JSON.parse(raw.slice(start,i));if(seen.has(k))return true;seen.add(k);expect=false;}}
 else if(c==='{'||c==='['){depth++;if(depth===1&&c==='{')expect=true;}else if(c==='}'||c===']')depth--;else if(c===','&&depth===1)expect=true;
 }return false;
}
const bytes=s=>Buffer.byteLength(s,'utf8');
const nonblank=s=>!/^[\u0009-\u000d\u0020\u0085\u00a0\u1680\u2000-\u200a\u2028\u2029\u202f\u205f\u3000]*$/u.test(s);
function request(c){
 const h=c.headers||[];
 if(all(h,'authorization').length||all(h,'cookie').some(v=>v.split(';').some(x=>/^groovedl_session(?:\s*=|$)/.test(x.trim()))))return 401;
 if(typeof c.content_type!=='string'||c.content_type.split(';')[0].trim().toLowerCase()!=='application/json')return 415;
 if((c.repeat||bytes(c.raw))>2097152)return 413;
 let v;try{v=JSON.parse(c.raw);if(duplicateTop(c.raw))return 422;}catch{return 422;}
 const keys=c.endpoint==='register'?['username','password','device','invitation']:['username','password','device'];
 if(!v||Array.isArray(v)||typeof v!=='object'||Object.keys(v).length!==keys.length||keys.some(k=>!Object.hasOwn(v,k)||typeof v[k]!=='string'))return 422;
 if(!valid(c.endpoint==='register'?'Register':'Login',v)||bytes(v.password)<12||bytes(v.password)>256||bytes(v.device)>128||!nonblank(v.device))return 400;
 if(c.throttled)return 429;
 if(c.endpoint==='register'&&v.invitation!=='synthetic')return 403;
 if(c.collision)return 409;
 return 200;
}
for(const c of f.requests)assert.equal(request(c),c.status,c.name);
for(const e of f.endpoints){
 const cases=f.responses.filter(c=>c.path===e.path&&c.method===e.method);assert.deepEqual(cases.map(c=>c.status).sort(),[200,...e.errors].sort());
 for(const c of cases){assert(validResponseRaw(c.status===200?e.success:'Error'+c.status,JSON.stringify(c.body)),e.path+' '+c.status);assert.equal(c.headers['Cache-Control'],'no-store');assert.equal(c.headers['Content-Type'],'application/json');if(c.status===429)assert.equal(c.headers['Retry-After'],'300');else assert(!Object.hasOwn(c.headers,'Retry-After'));}
}

function exactInt64(v,nullable=false){
 if(v===null)return nullable;
 return isLosslessNumber(v)&&/^(0|[1-9][0-9]*)$/.test(v.value)&&BigInt(v.value)<=9223372036854775807n;
}
function validResponseRaw(name,raw){
 try{
  const exact=parseLossless(raw),ordinary=JSON.parse(raw);
  if(!valid(name,ordinary))return false;
  if(name==='Device')return exactInt64(exact.expires_at,true);
  if(name==='Devices')return exact.every(d=>exactInt64(d.expires_at,true));
  if(name==='RevokeOthers')return exactInt64(exact.revoked);
  if(name==='Removed')return exactInt64(exact.removed);
  return true;
 }catch{return false;}
}
for(const c of f.int64_responses)assert.equal(validResponseRaw(c.schema,c.raw),c.valid,c.schema+' '+c.raw);
console.log('Lossless response boundaries: '+f.int64_responses.length+' cases passed');

function origin(s){
 if(typeof s!=='string'||s.trim()!==s||/[\u0000-\u0020\u007f\\?#]/.test(s))return null;
 const m=/^https:\/\/([^/]+)\/?$/i.exec(s);if(!m||m[1].includes('@')||m[1].includes('%'))return null;
 try{const u=new URL(s);if(u.username||u.password||u.hostname.endsWith('.'))return null;
 const host=m[1].startsWith('[')?m[1].slice(0,m[1].indexOf(']')+1):m[1].split(':')[0];
 if(/^\d+\.\d+\.\d+\.\d+$/.test(u.hostname)&&host!==u.hostname)return null;
 return u.origin;}catch{return null;}
}
for(const c of f.origins)assert.equal(origin(c.input),c.expected,c.input);
function delay(raw){
 const max=9223372036854775807n;
 if(typeof raw!=='string'||!/^[0-9]+$/.test(raw))return 300n;
 const n=BigInt(raw);return n>max?max:n<300n?300n:n;
}
for(const c of f.retry)assert.equal(delay(c.input).toString(),c.seconds);
console.log('Auth proposal 2.1: '+f.endpoints.length+' endpoint matrices, '+f.requests.length+' raw requests, '+f.header_cases.length+' credential cases, '+f.responses.length+' schema responses, '+f.origins.length+' origins, '+f.retry.length+' retry cases passed');

// Reference client transition model: no credentials in fixtures or durable logout queues.
// Storage is an abstract atomic credential/disabled-marker transaction, not an Android implementation.
class Session{
 constructor(){this.epoch=0;this.active=null;this.pending=null;this.durable=null;this.frozen=true;this.revoke=[];this.installation='installation-A';this.storageBlocked=false;}
 begin(origin,deployment){if(this.storageBlocked)throw Error('storage blocked');this.frozen=true;this.pending={epoch:++this.epoch,origin,deployment,old:this.active};return this.pending;}
 current(c){return c===this.pending&&c.epoch===this.epoch;}
 bind(c,issued,me,actualDeployment,stored=true){
  if(!this.current(c))return false;
  if(actualDeployment!==c.deployment||issued.user_id!==me.id||issued.device_id!==me.device_id){this.pending=null;return false;}
  if(!stored){this.epoch++;this.pending=null;this.active=null;this.storageBlocked=true;return false;}
  const next={origin:c.origin,deployment:c.deployment,user:me.id,device:me.device_id,epoch:c.epoch};
  this.durable={active:next};this.active=next;this.pending=null;this.frozen=false;
  if(c.old&&c.old.origin===next.origin&&c.old.deployment===next.deployment&&c.old.user===next.user&&c.old.device!==next.device)this.revoke.push({using:next.device,target:c.old.device});
  return true;
 }
 logout(stored=true){const old=this.active;this.epoch++;this.frozen=true;this.pending=null;this.active=null;if(!stored){this.storageBlocked=true;return {old,complete:false};}this.durable={disabled:true};this.storageBlocked=false;return {old,complete:true};}
 recoverStorage(stored=true){if(!this.storageBlocked)return false;return this.logout(stored).complete;}
 unauthorized(c,stored=true){if(!c||c!==this.active||c.epoch!==this.epoch)return false;return this.logout(stored).complete;}
 restart(){this.epoch++;this.active=null;this.pending=null;this.frozen=true;return this.durable?.disabled===true?'signed_out':'verification_required';}
}
const issuance=(user,device)=>({user_id:user,device_id:device}),me=(user,device)=>({id:user,device_id:device});
const s=new Session(),O='https://example.com',D='dataset-A';
let a=s.begin(O,D),b=s.begin(O,D);assert(!s.bind(a,issuance('A','1'),me('A','1'),D));assert(s.bind(b,issuance('B','2'),me('B','2'),D));
const old=s.active;a=s.begin(O,D);assert(s.bind(a,issuance('B','3'),me('B','3'),D));assert.deepEqual(s.revoke,[{using:'3',target:'2'}]);assert(!s.unauthorized(old));assert.equal(s.active.device,'3');
a=s.begin(O,D);assert(s.logout().complete);assert(!s.bind(a,issuance('B','4'),me('B','4'),D));assert.equal(s.restart(),'signed_out');
a=s.begin(O,D);assert(!s.bind(a,issuance('A','1'),me('B','1'),D));assert(s.frozen);
a=s.begin(O,D);assert(!s.bind(a,issuance('A','1'),me('A','2'),D));assert(s.frozen);
a=s.begin(O,D);assert(!s.bind(a,issuance('A','1'),me('A','1'),'dataset-B'));assert(s.frozen);
a=s.begin(O,D);assert(s.bind(a,issuance('A','1'),me('A','1'),D));a=s.begin(O,D);assert(!s.bind(a,issuance('A','2'),me('A','2'),D,false));assert(s.frozen);assert.equal(s.revoke.length,1);assert.throws(()=>s.begin(O,D),/storage blocked/);
const t=new Session();a=t.begin(O,D);assert(t.bind(a,issuance('A','1'),me('A','1'),D));assert(!t.logout(false).complete);assert(t.frozen);assert(t.storageBlocked);assert.equal(t.restart(),'verification_required');assert.equal(t.active,null);
const u=new Session();a=u.begin(O,D);assert(u.bind(a,issuance('A','1'),me('A','1'),D));a=u.begin(O,'dataset-B');assert(u.bind(a,issuance('A','2'),me('A','2'),'dataset-B'));assert.equal(u.revoke.length,0);assert.equal(u.installation,'installation-A');
console.log('Reference auth attempt, identity, storage, stale 401, logout and deployment fences passed');

 // Successful local disable releases the block, not the session. No remote
 // request or usable credential is retained by the recovery operation.
 for(const model of [s,t]){
  assert(model.storageBlocked);const before=model.epoch,revocations=model.revoke.length;
  assert(!model.recoverStorage(false));assert(model.storageBlocked);assert(model.frozen);
  assert.throws(()=>model.begin(O,D),/storage blocked/);
  assert(model.recoverStorage(true));assert(!model.storageBlocked);assert(model.frozen);
  assert.equal(model.active,null);assert.equal(model.pending,null);assert(model.epoch>before);
  assert.deepEqual(model.durable,{disabled:true});assert.equal(model.revoke.length,revocations);
  assert.equal(model.restart(),'signed_out');assert(!model.storageBlocked);assert(model.frozen);
  const fresh=model.begin(O,D);assert(model.bind(fresh,issuance('B','fresh'),me('B','fresh'),D));
  assert(!model.frozen);assert.equal(model.active.device,'fresh');
 }
 const v=new Session();const first=v.begin(O,D);assert(v.bind(first,issuance('A','old'),me('A','old'),D));
 const stale=v.active,failed=v.begin(O,D);assert(!v.bind(failed,issuance('A','failed'),me('A','failed'),D,false));
 assert(v.recoverStorage());assert(!v.bind(failed,issuance('A','failed'),me('A','failed'),D));
 assert(!v.unauthorized(stale));assert(v.frozen);assert.equal(v.active,null);
 const fresh=v.begin(O,D);assert(v.bind(fresh,issuance('B','new'),me('B','new'),D));
 assert(!v.unauthorized(stale));assert(!v.recoverStorage());assert.equal(v.active.device,'new');
 assert.equal(v.revoke.length,0);
 console.log('Failed activation/logout, durable-disable recovery, restart and stale completion checks passed');

for(const c of f.legacy_issuance)assert.equal(valid(c.schema,c.body),c.valid,c.schema);
console.log('Legacy login identity and newly generated registration identity schema cases passed');
